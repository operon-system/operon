use crate::cdp::connection::CdpConnection;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::{RwLock, broadcast};
use tracing::{debug, warn};

use super::{
    ActiveSyncSession, FollowerHandle, ISOLATED_WORLD_NAME, InputSyncOptions,
    InputSyncStateSnapshot, LEADER_HOOK_SCRIPT, SYNC_BINDING_NAME,
};

const SYNC_FOLLOWER_QUEUE_CAPACITY: usize = 64;
const SYNC_FOLLOWER_CMD_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(750);

#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(super) enum SyncCaptureEvent {
    Mouse {
        phase: String,
        rx: f64,
        ry: f64,
        button: String,
    },
    Wheel {
        rx: f64,
        ry: f64,
        #[serde(rename = "deltaX")]
        delta_x: f64,
        #[serde(rename = "deltaY")]
        delta_y: f64,
    },
    Key {
        key: String,
        #[serde(default)]
        code: String,
        text: Option<String>,
        #[serde(rename = "ctrlKey", default)]
        ctrl_key: bool,
        #[serde(rename = "altKey", default)]
        alt_key: bool,
        #[serde(rename = "shiftKey", default)]
        shift_key: bool,
        #[serde(rename = "metaKey", default)]
        meta_key: bool,
    },
}

enum FollowerWork {
    Input {
        event: SyncCaptureEvent,
        options: InputSyncOptions,
    },
    Navigate {
        url: String,
    },
}

async fn send_follower_cmd(conn: &CdpConnection, method: &str, params: Value) {
    let _ =
        tokio::time::timeout(SYNC_FOLLOWER_CMD_TIMEOUT, conn.send_command(method, params)).await;
}

pub(super) async fn attach_leader_hooks(
    leader_conn: &CdpConnection,
) -> Result<Option<String>, String> {
    leader_conn.send_command("Page.enable", json!({})).await?;
    leader_conn
        .send_command("Runtime.enable", json!({}))
        .await?;

    let main_frame_id = leader_conn
        .send_command("Page.getFrameTree", json!({}))
        .await?
        .pointer("/frameTree/frame/id")
        .and_then(|v| v.as_str())
        .map(ToString::to_string);

    leader_conn
        .send_command(
            "Runtime.addBinding",
            json!({
                "name": SYNC_BINDING_NAME,
                "executionContextName": ISOLATED_WORLD_NAME,
            }),
        )
        .await?;

    let new_doc_script_id = match leader_conn
        .send_command(
            "Page.addScriptToEvaluateOnNewDocument",
            json!({
                "source": LEADER_HOOK_SCRIPT,
                "worldName": ISOLATED_WORLD_NAME,
            }),
        )
        .await
    {
        Ok(val) => val
            .get("identifier")
            .and_then(|v| v.as_str())
            .map(ToString::to_string),
        Err(err) => {
            cleanup_leader_hooks(leader_conn, None).await;
            return Err(err);
        }
    };

    if let Some(frame_id) = main_frame_id {
        let world = match leader_conn
            .send_command(
                "Page.createIsolatedWorld",
                json!({
                    "frameId": frame_id,
                    "worldName": ISOLATED_WORLD_NAME,
                    "grantUniveralAccess": true,
                }),
            )
            .await
        {
            Ok(w) => w,
            Err(err) => {
                cleanup_leader_hooks(leader_conn, new_doc_script_id.as_deref()).await;
                return Err(err);
            }
        };
        if let Some(ctx_id) = world.get("executionContextId").and_then(|v| v.as_u64()) {
            let _ = leader_conn
                .send_command(
                    "Runtime.evaluate",
                    json!({
                        "expression": LEADER_HOOK_SCRIPT,
                        "contextId": ctx_id,
                    }),
                )
                .await;
        }
    }

    Ok(new_doc_script_id)
}

pub(super) async fn cleanup_leader_hooks(conn: &CdpConnection, script_id: Option<&str>) {
    let cleanup = async {
        if let Some(id) = script_id {
            let _ = conn
                .send_command(
                    "Page.removeScriptToEvaluateOnNewDocument",
                    json!({ "identifier": id }),
                )
                .await;
        }
        let _ = conn
            .send_command(
                "Runtime.removeBinding",
                json!({ "name": SYNC_BINDING_NAME }),
            )
            .await;
    };
    let _ = tokio::time::timeout(std::time::Duration::from_millis(400), cleanup).await;
}

pub(crate) fn normalized_to_pixel(ratio: f64, span: f64) -> f64 {
    let clamped = if ratio.is_finite() {
        ratio.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let safe_span = if span.is_finite() && span > 1.0 {
        span
    } else {
        1.0
    };
    (clamped * safe_span).round()
}

pub(super) async fn fetch_viewport_dimensions(conn: &CdpConnection) -> (f64, f64) {
    if let Ok(res) = conn
        .send_command(
            "Runtime.evaluate",
            json!({
                "expression": "[window.innerWidth || 1280, window.innerHeight || 800]",
                "returnByValue": true,
            }),
        )
        .await
        && let Some(arr) = res.pointer("/result/value").and_then(|v| v.as_array())
        && arr.len() >= 2
    {
        let w = arr[0].as_f64().unwrap_or(1280.0).max(1.0);
        let h = arr[1].as_f64().unwrap_or(800.0).max(1.0);
        return (w, h);
    }
    (1280.0, 800.0)
}

struct FollowerWorkerGuard {
    handles: Vec<tokio::task::AbortHandle>,
}

impl Drop for FollowerWorkerGuard {
    fn drop(&mut self) {
        for handle in &self.handles {
            handle.abort();
        }
    }
}

fn spawn_follower_worker(
    follower: FollowerHandle,
) -> (
    tokio::sync::mpsc::Sender<FollowerWork>,
    tokio::task::AbortHandle,
) {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<FollowerWork>(SYNC_FOLLOWER_QUEUE_CAPACITY);
    let handle = tokio::spawn(async move {
        while let Some(work) = rx.recv().await {
            match work {
                FollowerWork::Input { event, options } => {
                    dispatch_to_follower(&follower, &event, &options).await;
                }
                FollowerWork::Navigate { url } => {
                    send_follower_cmd(&follower.conn, "Page.navigate", json!({ "url": url })).await;
                    if let Ok(next_vp) = tokio::time::timeout(
                        SYNC_FOLLOWER_CMD_TIMEOUT,
                        fetch_viewport_dimensions(&follower.conn),
                    )
                    .await
                    {
                        *follower.viewport.write().await = next_vp;
                    }
                }
            }
        }
    });
    (tx, handle.abort_handle())
}

pub(super) async fn run_sync_loop(
    group_id: String,
    mut events_rx: broadcast::Receiver<(String, Value)>,
    options: InputSyncOptions,
    followers: Vec<FollowerHandle>,
    state_ref: Arc<RwLock<HashMap<String, ActiveSyncSession>>>,
) {
    let mut follower_queues = Vec::with_capacity(followers.len());
    let mut follower_aborts = Vec::with_capacity(followers.len());
    for follower in followers {
        let (tx, abort) = spawn_follower_worker(follower);
        follower_queues.push(tx);
        follower_aborts.push(abort);
    }
    let _worker_guard = FollowerWorkerGuard {
        handles: follower_aborts,
    };

    loop {
        match events_rx.recv().await {
            Ok((method, params)) => {
                if method == "Runtime.bindingCalled"
                    && params.get("name").and_then(|v| v.as_str()) == Some(SYNC_BINDING_NAME)
                    && let Some(raw_payload) = params.get("payload").and_then(|v| v.as_str())
                    && let Ok(event) = serde_json::from_str::<SyncCaptureEvent>(raw_payload)
                {
                    for tx in &follower_queues {
                        let _ = tx.try_send(FollowerWork::Input {
                            event: event.clone(),
                            options: options.clone(),
                        });
                    }
                } else if method == "Page.frameNavigated"
                    && options.mirror_navigation
                    && params.pointer("/frame/parentId").is_none()
                    && let Some(url) = params.pointer("/frame/url").and_then(|v| v.as_str())
                    && (url.starts_with("http://") || url.starts_with("https://"))
                {
                    let target_url = url.to_string();
                    for tx in &follower_queues {
                        let _ = tx.try_send(FollowerWork::Navigate {
                            url: target_url.clone(),
                        });
                    }
                }
            }
            Err(broadcast::error::RecvError::Lagged(skipped)) => {
                debug!("Input sync receiver lagged, skipped {} event(s)", skipped);
            }
            Err(broadcast::error::RecvError::Closed) => {
                warn!("Leader CDP session closed; stopping input sync");
                break;
            }
        }
    }

    drop(follower_queues);

    let removed = {
        let mut guard = state_ref.write().await;
        guard.remove(&group_id)
    };
    if let Some(sess) = removed {
        for f in sess.followers {
            f.conn.close();
        }
        if let Some(cb) = sess.on_unexpected_stop {
            cb(InputSyncStateSnapshot::default());
        }
    }
}

async fn dispatch_to_follower(
    follower: &FollowerHandle,
    event: &SyncCaptureEvent,
    options: &InputSyncOptions,
) {
    match event {
        SyncCaptureEvent::Mouse {
            phase,
            rx,
            ry,
            button,
        } if options.mirror_mouse => {
            let event_type = if phase == "up" {
                "mouseReleased"
            } else {
                "mousePressed"
            };
            let (w, h) = *follower.viewport.read().await;
            send_follower_cmd(
                &follower.conn,
                "Input.dispatchMouseEvent",
                json!({
                    "type": event_type,
                    "x": normalized_to_pixel(*rx, w),
                    "y": normalized_to_pixel(*ry, h),
                    "button": button,
                    "clickCount": 1,
                }),
            )
            .await;
        }
        SyncCaptureEvent::Wheel {
            rx,
            ry,
            delta_x,
            delta_y,
        } if options.mirror_scroll => {
            let (w, h) = *follower.viewport.read().await;
            send_follower_cmd(
                &follower.conn,
                "Input.dispatchMouseEvent",
                json!({
                    "type": "mouseWheel",
                    "x": normalized_to_pixel(*rx, w),
                    "y": normalized_to_pixel(*ry, h),
                    "deltaX": delta_x,
                    "deltaY": delta_y,
                }),
            )
            .await;
        }
        SyncCaptureEvent::Key {
            key,
            code,
            text,
            ctrl_key,
            alt_key,
            shift_key,
            meta_key,
        } if options.mirror_keyboard => {
            let modifiers = (i32::from(*alt_key))
                | (i32::from(*ctrl_key) << 1)
                | (i32::from(*meta_key) << 2)
                | (i32::from(*shift_key) << 3);
            if let Some(txt) = text
                && modifiers & 0b0111 == 0
            {
                send_follower_cmd(&follower.conn, "Input.insertText", json!({ "text": txt })).await;
            } else {
                send_follower_cmd(
                    &follower.conn,
                    "Input.dispatchKeyEvent",
                    json!({
                        "type": "keyDown",
                        "key": key,
                        "code": code,
                        "modifiers": modifiers,
                    }),
                )
                .await;
                send_follower_cmd(
                    &follower.conn,
                    "Input.dispatchKeyEvent",
                    json!({
                        "type": "keyUp",
                        "key": key,
                        "code": code,
                        "modifiers": modifiers,
                    }),
                )
                .await;
            }
        }
        _ => {}
    }
}
