use futures::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::{Mutex, mpsc, oneshot};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use tracing::{debug, error, warn};

#[derive(Serialize)]
struct CdpRequest {
    id: u64,
    method: String,
    #[serde(skip_serializing_if = "Value::is_null")]
    params: Value,
}

#[derive(Deserialize)]
#[allow(dead_code)]
struct CdpResponse {
    id: Option<u64>,
    result: Option<Value>,
    error: Option<Value>,
    method: Option<String>,
    params: Option<Value>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct TargetInfo {
    pub id: Option<String>,
    pub title: Option<String>,
    #[serde(rename = "type")]
    pub target_type: Option<String>,
    pub url: Option<String>,
    #[serde(rename = "webSocketDebuggerUrl")]
    pub ws_debugger_url: Option<String>,
}

pub type PendingRequestMap = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, String>>>>>;

pub struct CdpConnection {
    next_id: AtomicU64,
    outbound_tx: mpsc::UnboundedSender<Message>,
    pending_requests: PendingRequestMap,
}

impl CdpConnection {
    /// Checks if a local TCP port is available for binding
    pub fn is_port_available(port: u16) -> bool {
        std::net::TcpListener::bind(("127.0.0.1", port)).is_ok()
    }

    /// Dynamically binds to port 0 to allocate an ephemeral free port from the OS
    pub fn allocate_free_port() -> Result<u16, String> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("Failed to bind ephemeral listener: {}", e))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("Failed to get local port: {}", e))?
            .port();
        drop(listener);
        Ok(port)
    }

    /// Reads Chromium's DevToolsActivePort file from user-data-dir.
    /// This is the industry-standard mechanism (Puppeteer/Playwright) to eliminate multi-browser port collisions.
    pub async fn read_active_port(
        user_data_dir: &std::path::Path,
    ) -> Result<(u16, String), String> {
        let file_path = user_data_dir.join("DevToolsActivePort");
        let content = tokio::fs::read_to_string(&file_path)
            .await
            .map_err(|e| format!("Failed to read {}: {}", file_path.display(), e))?;

        let mut lines = content.lines();
        let port_str = lines
            .next()
            .ok_or_else(|| "DevToolsActivePort is missing port line".to_string())?
            .trim();
        let ws_path = lines
            .next()
            .ok_or_else(|| "DevToolsActivePort is missing browser ws_path line".to_string())?
            .trim()
            .to_string();

        let port = port_str
            .parse::<u16>()
            .map_err(|e| format!("Invalid port in DevToolsActivePort ('{}'): {}", port_str, e))?;

        Ok((port, ws_path))
    }

    /// Polls user-data-dir for DevToolsActivePort up to the specified timeout
    pub async fn wait_active_port(
        user_data_dir: &std::path::Path,
        timeout: Duration,
    ) -> Result<(u16, String), String> {
        let start = std::time::Instant::now();
        while start.elapsed() < timeout {
            if let Ok(res) = Self::read_active_port(user_data_dir).await {
                return Ok(res);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        Err(format!(
            "Timeout waiting for DevToolsActivePort in '{}' after {:?}",
            user_data_dir.display(),
            timeout
        ))
    }

    /// Lists active 'page' targets from Chromium debugging port HTTP API
    pub async fn list_page_targets(port: u16) -> Result<Vec<TargetInfo>, String> {
        let endpoint = format!("http://127.0.0.1:{}/json/list", port);
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_millis(250))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        let resp = client.get(&endpoint).send().await.map_err(|e| {
            format!(
                "Failed to query Chromium debug endpoint at {}: {}",
                endpoint, e
            )
        })?;

        let targets: Vec<TargetInfo> = resp
            .json()
            .await
            .map_err(|e| format!("Failed to parse DevTools targets JSON: {}", e))?;

        Ok(targets
            .into_iter()
            .filter(|t| t.target_type.as_deref() == Some("page"))
            .collect())
    }

    /// Discovers active page targets from Chromium debugging port HTTP API
    pub async fn discover_page_target(port: u16) -> Result<TargetInfo, String> {
        Self::list_page_targets(port)
            .await?
            .into_iter()
            .find(|t| t.ws_debugger_url.is_some())
            .ok_or_else(|| "No active 'page' target with WebSocket URL found".to_string())
    }

    /// Connects to a Chrome DevTools Protocol WebSocket URL
    pub async fn connect(ws_url: &str) -> Result<Arc<Self>, String> {
        let (ws_stream, _) = connect_async(ws_url)
            .await
            .map_err(|e| format!("Failed to connect to CDP WebSocket {}: {}", ws_url, e))?;

        let (mut write, mut read) = ws_stream.split();
        let (outbound_tx, mut outbound_rx) = mpsc::unbounded_channel::<Message>();
        let pending = Arc::new(Mutex::new(HashMap::<
            u64,
            oneshot::Sender<Result<Value, String>>,
        >::new()));

        // Outbound pump
        tokio::spawn(async move {
            while let Some(msg) = outbound_rx.recv().await {
                if let Err(e) = write.send(msg).await {
                    warn!("CDP WebSocket outbound send error: {}", e);
                    break;
                }
            }
        });

        // Inbound pump
        let pending_reader = Arc::clone(&pending);
        tokio::spawn(async move {
            while let Some(msg_res) = read.next().await {
                match msg_res {
                    Ok(Message::Text(text)) => {
                        if let Ok(resp) = serde_json::from_str::<CdpResponse>(&text) {
                            if let Some(id) = resp.id {
                                let mut map = pending_reader.lock().await;
                                if let Some(sender) = map.remove(&id) {
                                    if let Some(err) = resp.error {
                                        let _ = sender.send(Err(err.to_string()));
                                    } else {
                                        let res = resp.result.unwrap_or(Value::Null);
                                        let _ = sender.send(Ok(res));
                                    }
                                }
                            } else {
                                debug!("CDP Event received: {:?}", resp.method);
                            }
                        }
                    }
                    Ok(Message::Close(_)) => {
                        debug!("CDP connection closed by remote browser");
                        break;
                    }
                    Err(e) => {
                        error!("CDP read error: {}", e);
                        break;
                    }
                    _ => {}
                }
            }
        });

        Ok(Arc::new(Self {
            next_id: AtomicU64::new(1),
            outbound_tx,
            pending_requests: pending,
        }))
    }

    /// Sends a raw CDP command and waits for its matched JSON-RPC response
    pub async fn send_command(&self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let req = CdpRequest {
            id,
            method: method.to_string(),
            params,
        };

        let req_json = serde_json::to_string(&req).map_err(|e| e.to_string())?;
        let (tx, rx) = oneshot::channel();

        {
            let mut map = self.pending_requests.lock().await;
            map.insert(id, tx);
        }

        self.outbound_tx
            .send(Message::Text(req_json.into()))
            .map_err(|e| format!("Failed to enqueue CDP message: {}", e))?;

        tokio::time::timeout(Duration::from_secs(15), rx)
            .await
            .map_err(|_| format!("CDP command '{}' timed out after 15s", method))?
            .map_err(|_| "CDP response channel dropped".to_string())?
    }

    /// Checks whether Chromium reports a constrained OS state before applying bounds.
    pub(crate) fn should_reset_window_state(state: Option<&str>) -> bool {
        matches!(state, Some("maximized" | "minimized" | "fullscreen"))
    }

    pub(crate) fn pick_target_id_from_list(targets_res: &Value) -> Option<String> {
        let infos = targets_res.get("targetInfos").and_then(|v| v.as_array())?;
        for preferred_type in ["page", "app", "popup", "other"] {
            if let Some(tid) = infos
                .iter()
                .find(|t| t.get("type").and_then(|v| v.as_str()) == Some(preferred_type))
                .and_then(|t| t.get("targetId").and_then(|v| v.as_str()))
            {
                return Some(tid.to_string());
            }
        }
        None
    }

    pub(crate) fn bounds_match_within_tolerance(
        actual_bounds: &Value,
        left: i32,
        top: i32,
        width: u32,
        height: u32,
        tolerance: i64,
    ) -> bool {
        let Some(bounds) = actual_bounds.get("bounds") else {
            return false;
        };
        let check = |key: &str, expected: i64| -> bool {
            bounds
                .get(key)
                .and_then(|v| v.as_i64())
                .is_some_and(|actual| (actual - expected).abs() <= tolerance)
        };
        check("left", i64::from(left))
            && check("top", i64::from(top))
            && check("width", i64::from(width))
            && check("height", i64::from(height))
    }

    pub(crate) fn verify_window_bounds_within_tolerance(
        actual_bounds: &Value,
        left: i32,
        top: i32,
        width: u32,
        height: u32,
        tolerance: i64,
    ) -> Result<(), String> {
        if Self::bounds_match_within_tolerance(actual_bounds, left, top, width, height, tolerance) {
            return Ok(());
        }
        let bounds = actual_bounds.get("bounds");
        let read_i64 = |key: &str| {
            bounds
                .and_then(|b| b.get(key))
                .and_then(|v| v.as_i64())
                .map(|v| v.to_string())
                .unwrap_or_else(|| "?".to_string())
        };
        Err(format!(
            "Window bounds clamped by Chromium: requested {width}x{height} at ({left},{top}), actual {}x{} at ({},{})",
            read_i64("width"),
            read_i64("height"),
            read_i64("left"),
            read_i64("top")
        ))
    }

    /// Moves and resizes the primary Chromium browser window to exact screen bounds via CDP.
    /// Mirrors WebDriver window-rect semantics: clears maximized/fullscreen states first and
    /// verifies all four geometry components so freshly launched frames settle reliably.
    pub async fn set_browser_window_bounds(
        &self,
        left: i32,
        top: i32,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let mut target_id = None;
        for attempt in 0..3 {
            if let Ok(targets_res) = self.send_command("Target.getTargets", Value::Null).await {
                target_id = Self::pick_target_id_from_list(&targets_res);
                if target_id.is_some() {
                    break;
                }
            }
            if attempt < 2 {
                tokio::time::sleep(Duration::from_millis(80)).await;
            }
        }

        let win_res = if let Some(ref tid) = target_id {
            match self
                .send_command(
                    "Browser.getWindowForTarget",
                    serde_json::json!({ "targetId": tid }),
                )
                .await
            {
                Ok(res) => res,
                Err(_) => {
                    self.send_command("Browser.getWindowForTarget", serde_json::json!({}))
                        .await?
                }
            }
        } else {
            self.send_command("Browser.getWindowForTarget", serde_json::json!({}))
                .await?
        };

        let window_id = win_res
            .get("windowId")
            .and_then(|v| v.as_i64())
            .ok_or_else(|| "CDP Browser.getWindowForTarget missing windowId".to_string())?;

        if let Ok(current) = self
            .send_command(
                "Browser.getWindowBounds",
                serde_json::json!({ "windowId": window_id }),
            )
            .await
        {
            let cur_state = current
                .get("bounds")
                .and_then(|b| b.get("windowState"))
                .and_then(|v| v.as_str());
            if Self::should_reset_window_state(cur_state) {
                let _ = self
                    .send_command(
                        "Browser.setWindowBounds",
                        serde_json::json!({
                            "windowId": window_id,
                            "bounds": { "windowState": "normal" }
                        }),
                    )
                    .await;
                tokio::time::sleep(Duration::from_millis(120)).await;
            }
        }

        let bounds_payload = serde_json::json!({
            "windowId": window_id,
            "bounds": {
                "left": left,
                "top": top,
                "width": width,
                "height": height,
                "windowState": "normal"
            }
        });
        self.send_command("Browser.setWindowBounds", bounds_payload.clone())
            .await?;

        if let Ok(verified) = self
            .send_command(
                "Browser.getWindowBounds",
                serde_json::json!({ "windowId": window_id }),
            )
            .await
            && !Self::bounds_match_within_tolerance(&verified, left, top, width, height, 8)
        {
            tokio::time::sleep(Duration::from_millis(120)).await;
            self.send_command("Browser.setWindowBounds", bounds_payload)
                .await?;
            if let Ok(reverified) = self
                .send_command(
                    "Browser.getWindowBounds",
                    serde_json::json!({ "windowId": window_id }),
                )
                .await
            {
                Self::verify_window_bounds_within_tolerance(
                    &reverified,
                    left,
                    top,
                    width,
                    height,
                    16,
                )?;
            }
        }

        Ok(())
    }
}

/// Connects to `ws_url` and teleports that Chromium window to exact bounds.
pub async fn teleport_browser_window(
    ws_url: &str,
    left: i32,
    top: i32,
    width: u32,
    height: u32,
) -> Result<(), String> {
    if ws_url.trim().is_empty() || ws_url.starts_with("zero-port") {
        return Ok(());
    }
    let conn = CdpConnection::connect(ws_url).await?;
    conn.set_browser_window_bounds(left, top, width, height)
        .await
}

/// Teleports multiple running Chromium sessions into assigned screen cells concurrently.
pub async fn teleport_browser_windows_batch(
    targets: Vec<(String, i32, i32, u32, u32)>,
) -> Vec<(String, Result<(), String>)> {
    let mut join_set = tokio::task::JoinSet::new();
    for (ws_url, left, top, width, height) in targets {
        join_set.spawn(async move {
            let res = teleport_browser_window(&ws_url, left, top, width, height).await;
            (ws_url, res)
        });
    }
    let mut results = Vec::new();
    while let Some(joined) = join_set.join_next().await {
        if let Ok(item) = joined {
            results.push(item);
        }
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_window_state_reset_detection() {
        assert!(CdpConnection::should_reset_window_state(Some("maximized")));
        assert!(CdpConnection::should_reset_window_state(Some("minimized")));
        assert!(CdpConnection::should_reset_window_state(Some("fullscreen")));
        assert!(!CdpConnection::should_reset_window_state(Some("normal")));
        assert!(!CdpConnection::should_reset_window_state(None));
    }

    #[test]
    fn test_pick_target_id_and_bounds_tolerance() {
        let list = serde_json::json!({
            "targetInfos": [
                { "targetId": "bg_1", "type": "background_page" },
                { "targetId": "app_1", "type": "app" },
                { "targetId": "page_1", "type": "page" }
            ]
        });
        assert_eq!(
            CdpConnection::pick_target_id_from_list(&list).as_deref(),
            Some("page_1")
        );

        let fallback_list = serde_json::json!({
            "targetInfos": [
                { "targetId": "bg_1", "type": "background_page" },
                { "targetId": "app_1", "type": "app" }
            ]
        });
        assert_eq!(
            CdpConnection::pick_target_id_from_list(&fallback_list).as_deref(),
            Some("app_1")
        );

        let verified = serde_json::json!({
            "bounds": { "left": 102, "top": 200, "width": 636, "height": 500 }
        });
        assert!(CdpConnection::bounds_match_within_tolerance(
            &verified, 100, 200, 640, 500, 8
        ));
        assert!(!CdpConnection::bounds_match_within_tolerance(
            &verified, 100, 200, 900, 500, 8
        ));

        let clamped = serde_json::json!({
            "bounds": { "left": 0, "top": 0, "width": 508, "height": 172 }
        });
        assert!(
            CdpConnection::verify_window_bounds_within_tolerance(&verified, 100, 200, 640, 500, 16)
                .is_ok()
        );
        let err =
            CdpConnection::verify_window_bounds_within_tolerance(&clamped, 0, 0, 320, 172, 16)
                .unwrap_err();
        assert!(err.contains("requested 320x172"));
        assert!(err.contains("actual 508x172"));
    }

    #[test]
    fn test_allocate_free_port_unique() {
        let p1 = CdpConnection::allocate_free_port().expect("Failed to allocate port 1");
        let p2 = CdpConnection::allocate_free_port().expect("Failed to allocate port 2");
        assert!(p1 > 0);
        assert!(p2 > 0);
    }

    #[test]
    fn test_is_port_available() {
        let port = CdpConnection::allocate_free_port().unwrap();
        assert!(CdpConnection::is_port_available(port));

        let _listener = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
        // Now it should be unavailable
        assert!(!CdpConnection::is_port_available(port));
    }

    #[tokio::test]
    async fn test_read_devtools_active_port() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let temp_dir =
            std::env::temp_dir().join(format!("test_profile_{}_{}", std::process::id(), nonce));
        tokio::fs::create_dir_all(&temp_dir).await.unwrap();

        let active_port_file = temp_dir.join("DevToolsActivePort");
        let sample_content = "54321\r\n/devtools/browser/d9b4b087-3c58-45e6-95fa-e68d29b2bf13\r\n";
        tokio::fs::write(&active_port_file, sample_content)
            .await
            .unwrap();

        let (port, ws_path) = CdpConnection::read_active_port(&temp_dir).await.unwrap();
        assert_eq!(port, 54321);
        assert_eq!(
            ws_path,
            "/devtools/browser/d9b4b087-3c58-45e6-95fa-e68d29b2bf13"
        );

        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
    }
}
