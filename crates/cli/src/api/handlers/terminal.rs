use crate::AppState;
use crate::api::middleware::{extract_bearer_from_headers, verify_bearer_secret};
use crate::api::routes::is_allowed_local_origin;
use axum::extract::ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use futures::{SinkExt, StreamExt};
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::mpsc;

const DEFAULT_COLS: u16 = 80;
const DEFAULT_ROWS: u16 = 24;
const AUTH_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalWsQuery {
    pub cols: Option<u16>,
    pub rows: Option<u16>,
    pub cwd: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum ClientFrame {
    Auth {
        token: String,
        cols: Option<u16>,
        rows: Option<u16>,
        cwd: Option<String>,
    },
    Input {
        data: String,
    },
    Resize {
        cols: u16,
        rows: u16,
    },
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum ServerFrame {
    Ready { shell: String, cwd: String },
    Output { data: String },
    Exit { code: Option<u32> },
    Error { message: String },
}

fn clamp_cols(cols: Option<u16>) -> u16 {
    cols.unwrap_or(DEFAULT_COLS).clamp(20, 400)
}

fn clamp_rows(rows: Option<u16>) -> u16 {
    rows.unwrap_or(DEFAULT_ROWS).clamp(5, 120)
}

fn resolve_cwd(requested: Option<&str>) -> PathBuf {
    if let Some(raw) = requested.map(str::trim).filter(|s| !s.is_empty()) {
        let candidate = PathBuf::from(raw);
        if candidate.is_dir() {
            return candidate;
        }
    }
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        let candidate = PathBuf::from(home);
        if candidate.is_dir() {
            return candidate;
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

fn resolve_default_shell() -> (String, Vec<String>) {
    #[cfg(windows)]
    {
        for candidate in ["pwsh.exe", "powershell.exe"] {
            if let Ok(path_var) = std::env::var("PATH") {
                for dir in std::env::split_paths(&path_var) {
                    let full = dir.join(candidate);
                    if full.is_file() {
                        return (
                            full.to_string_lossy().into_owned(),
                            vec!["-NoLogo".to_string()],
                        );
                    }
                }
            }
        }
        let cmd = std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".to_string());
        (cmd, Vec::new())
    }
    #[cfg(not(windows))]
    {
        if let Ok(shell) = std::env::var("SHELL")
            && !shell.trim().is_empty()
        {
            return (shell, Vec::new());
        }
        if PathBuf::from("/bin/bash").is_file() {
            return ("/bin/bash".to_string(), Vec::new());
        }
        ("/bin/sh".to_string(), Vec::new())
    }
}

fn flush_utf8_chunks(pending: &mut Vec<u8>) -> String {
    let mut out = String::new();
    loop {
        match std::str::from_utf8(pending) {
            Ok(valid) => {
                out.push_str(valid);
                pending.clear();
                break;
            }
            Err(err) => {
                let valid_up_to = err.valid_up_to();
                if valid_up_to > 0 {
                    if let Ok(prefix) = std::str::from_utf8(&pending[..valid_up_to]) {
                        out.push_str(prefix);
                    }
                    pending.drain(..valid_up_to);
                }
                match err.error_len() {
                    Some(bad_len) => {
                        out.push('\u{FFFD}');
                        pending.drain(..bad_len);
                    }
                    None => break,
                }
            }
        }
    }
    out
}

async fn send_frame(
    sender: &mut futures::stream::SplitSink<WebSocket, Message>,
    frame: &ServerFrame,
) -> bool {
    let Ok(json) = serde_json::to_string(frame) else {
        return false;
    };
    sender.send(Message::Text(json.into())).await.is_ok()
}

pub async fn reject_disallowed_ws_origin(
    headers: HeaderMap,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    if let Some(origin) = headers.get(axum::http::header::ORIGIN) {
        let Ok(origin_str) = origin.to_str() else {
            return (StatusCode::FORBIDDEN, "Invalid Origin header").into_response();
        };
        if !is_allowed_local_origin(origin_str) {
            return (StatusCode::FORBIDDEN, "Origin not allowed").into_response();
        }
    }
    next.run(req).await
}

pub async fn terminal_ws(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(query): Query<TerminalWsQuery>,
    ws: WebSocketUpgrade,
) -> Response {
    let pre_authenticated = match (&state.gateway_token, extract_bearer_from_headers(&headers)) {
        (Some(expected), Some(bearer)) => verify_bearer_secret(&state, expected, bearer).await,
        (None, _) => true,
        _ => false,
    };

    ws.on_upgrade(move |socket| handle_terminal_socket(socket, state, query, pre_authenticated))
}

async fn handle_terminal_socket(
    socket: WebSocket,
    state: AppState,
    query: TerminalWsQuery,
    pre_authenticated: bool,
) {
    let (mut ws_tx, mut ws_rx) = socket.split();

    let mut cols = clamp_cols(query.cols);
    let mut rows = clamp_rows(query.rows);
    let mut cwd_override = query.cwd;

    if !pre_authenticated {
        let expected = state.gateway_token.as_deref().unwrap_or("");
        let auth_result = tokio::time::timeout(AUTH_TIMEOUT, async {
            while let Some(msg_res) = ws_rx.next().await {
                let Ok(msg) = msg_res else { return false };
                let text = match msg {
                    Message::Text(t) => t,
                    Message::Close(_) => return false,
                    _ => continue,
                };
                if let Ok(ClientFrame::Auth {
                    token,
                    cols: auth_cols,
                    rows: auth_rows,
                    cwd: auth_cwd,
                }) = serde_json::from_str::<ClientFrame>(&text)
                {
                    if verify_bearer_secret(&state, expected, token.trim()).await {
                        if auth_cols.is_some() {
                            cols = clamp_cols(auth_cols);
                        }
                        if auth_rows.is_some() {
                            rows = clamp_rows(auth_rows);
                        }
                        if auth_cwd.is_some() {
                            cwd_override = auth_cwd;
                        }
                        return true;
                    }
                    return false;
                }
                return false;
            }
            false
        })
        .await;

        if !matches!(auth_result, Ok(true)) {
            let _ = send_frame(
                &mut ws_tx,
                &ServerFrame::Error {
                    message: "Unauthorized: valid local gateway token required".to_string(),
                },
            )
            .await;
            let _ = ws_tx
                .send(Message::Close(Some(CloseFrame {
                    code: 4401,
                    reason: "Unauthorized".into(),
                })))
                .await;
            return;
        }
    }

    let pty_system = native_pty_system();
    let pair = match pty_system.openpty(PtySize {
        rows,
        cols,
        pixel_width: 0,
        pixel_height: 0,
    }) {
        Ok(pair) => pair,
        Err(err) => {
            let _ = send_frame(
                &mut ws_tx,
                &ServerFrame::Error {
                    message: format!("Failed to allocate PTY: {err}"),
                },
            )
            .await;
            return;
        }
    };

    let (shell_bin, shell_args) = resolve_default_shell();
    let cwd = resolve_cwd(cwd_override.as_deref());

    let mut cmd = CommandBuilder::new(&shell_bin);
    for arg in &shell_args {
        cmd.arg(arg);
    }
    cmd.cwd(&cwd);
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");

    let mut child = match pair.slave.spawn_command(cmd) {
        Ok(child) => child,
        Err(err) => {
            let _ = send_frame(
                &mut ws_tx,
                &ServerFrame::Error {
                    message: format!("Failed to spawn shell `{shell_bin}`: {err}"),
                },
            )
            .await;
            return;
        }
    };
    drop(pair.slave);

    let mut killer = child.clone_killer();

    let mut reader = match pair.master.try_clone_reader() {
        Ok(r) => r,
        Err(err) => {
            let _ = child.kill();
            let _ = send_frame(
                &mut ws_tx,
                &ServerFrame::Error {
                    message: format!("Failed to clone PTY reader: {err}"),
                },
            )
            .await;
            return;
        }
    };

    let mut writer = match pair.master.take_writer() {
        Ok(w) => w,
        Err(err) => {
            let _ = child.kill();
            let _ = send_frame(
                &mut ws_tx,
                &ServerFrame::Error {
                    message: format!("Failed to open PTY writer: {err}"),
                },
            )
            .await;
            return;
        }
    };

    if !send_frame(
        &mut ws_tx,
        &ServerFrame::Ready {
            shell: shell_bin,
            cwd: cwd.to_string_lossy().into_owned(),
        },
    )
    .await
    {
        let _ = child.kill();
        return;
    }

    let (out_tx, mut out_rx) = mpsc::channel::<ServerFrame>(128);
    let read_handle = std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        let mut pending_utf8 = Vec::new();
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    pending_utf8.extend_from_slice(&buf[..n]);
                    let chunk = flush_utf8_chunks(&mut pending_utf8);
                    if !chunk.is_empty()
                        && out_tx
                            .blocking_send(ServerFrame::Output { data: chunk })
                            .is_err()
                    {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
        if !pending_utf8.is_empty() {
            let tail = String::from_utf8_lossy(&pending_utf8).into_owned();
            let _ = out_tx.blocking_send(ServerFrame::Output { data: tail });
        }
        let code = child.wait().ok().map(|status| status.exit_code());
        let _ = out_tx.blocking_send(ServerFrame::Exit { code });
    });

    let master = pair.master;
    let send_task = tokio::spawn(async move {
        while let Some(frame) = out_rx.recv().await {
            let is_exit = matches!(frame, ServerFrame::Exit { .. });
            if !send_frame(&mut ws_tx, &frame).await || is_exit {
                break;
            }
        }
    });

    while let Some(msg_res) = ws_rx.next().await {
        let Ok(msg) = msg_res else { break };
        match msg {
            Message::Text(text) => {
                if let Ok(frame) = serde_json::from_str::<ClientFrame>(&text) {
                    match frame {
                        ClientFrame::Auth { .. } => {}
                        ClientFrame::Input { data } => {
                            if writer.write_all(data.as_bytes()).is_err() || writer.flush().is_err()
                            {
                                break;
                            }
                        }
                        ClientFrame::Resize { cols, rows } => {
                            let _ = master.resize(PtySize {
                                rows: clamp_rows(Some(rows)),
                                cols: clamp_cols(Some(cols)),
                                pixel_width: 0,
                                pixel_height: 0,
                            });
                        }
                    }
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    drop(writer);
    drop(master);
    let _ = killer.kill();
    send_task.abort();
    let _ = tokio::task::spawn_blocking(move || {
        let _ = read_handle.join();
    })
    .await;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AppState;
    use crate::api::routes::create_router;
    use crate::infrastructure::db::OperonDbPool;
    use axum::http::{Request, StatusCode};
    use std::sync::Arc;
    use tokio::sync::broadcast;
    use tower::ServiceExt;

    #[test]
    fn test_utf8_chunk_flusher_preserves_split_multibyte_sequences() {
        let vietnamese = "Xin chào — Operon".as_bytes();
        let split_at = 7; // inside 'à'
        let mut pending = vietnamese[..split_at].to_vec();
        let first = flush_utf8_chunks(&mut pending);
        assert_eq!(first, "Xin ch");
        assert!(!pending.is_empty());

        pending.extend_from_slice(&vietnamese[split_at..]);
        let second = flush_utf8_chunks(&mut pending);
        assert_eq!(format!("{first}{second}"), "Xin chào — Operon");
        assert!(pending.is_empty());
    }

    #[test]
    fn test_dimension_clamping_and_shell_resolution() {
        assert_eq!(clamp_cols(None), 80);
        assert_eq!(clamp_cols(Some(5)), 20);
        assert_eq!(clamp_cols(Some(999)), 400);
        assert_eq!(clamp_rows(None), 24);
        assert_eq!(clamp_rows(Some(1)), 5);
        assert_eq!(clamp_rows(Some(300)), 120);

        let (shell, _args) = resolve_default_shell();
        assert!(!shell.is_empty());
    }

    #[tokio::test]
    async fn test_terminal_ws_rejects_disallowed_origin() {
        let (tx, _) = broadcast::channel(4);
        let db = OperonDbPool::new_in_memory().unwrap();
        let config = Arc::new(crate::config::AppConfig::load());
        let app = create_router(AppState {
            db,
            config,
            tx,
            gateway_token: Some("tok-123".to_string()),
        });

        let res = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/terminal/ws")
                    .header("Origin", "https://evil.example")
                    .header("Connection", "Upgrade")
                    .header("Upgrade", "websocket")
                    .header("Sec-WebSocket-Version", "13")
                    .header("Sec-WebSocket-Key", "dGhlIHNhbXBsZSBub25jZQ==")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::FORBIDDEN);
    }
}
