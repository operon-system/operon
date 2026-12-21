use futures::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::sync::{Mutex, broadcast, mpsc, oneshot};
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
struct CdpResponse {
    id: Option<u64>,
    result: Option<Value>,
    error: Option<Value>,
    method: Option<String>,
    params: Option<Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageTabInfo {
    pub id: String,
    pub title: String,
    pub url: String,
    pub ws_debugger_url: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotCapture {
    pub format: String,
    pub base64: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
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
    outbound_tx: mpsc::Sender<Message>,
    pending_requests: PendingRequestMap,
    event_tx: broadcast::Sender<(String, Value)>,
}

impl CdpConnection {
    /// Subscribes to asynchronous CDP events emitted over this WebSocket connection.
    pub fn subscribe_events(&self) -> broadcast::Receiver<(String, Value)> {
        self.event_tx.subscribe()
    }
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
        static CDP_HTTP_CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
        let client = CDP_HTTP_CLIENT.get_or_init(|| {
            reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_millis(250))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new())
        });
        let endpoint = format!("http://127.0.0.1:{}/json/list", port);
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

    /// Lists open Chromium page tabs in normalized form.
    pub async fn list_tabs(port: u16) -> Result<Vec<PageTabInfo>, String> {
        let targets = Self::list_page_targets(port).await?;
        Ok(targets
            .into_iter()
            .filter_map(|t| {
                let id = t.id?;
                Some(PageTabInfo {
                    id,
                    title: t.title.unwrap_or_default(),
                    url: t.url.unwrap_or_default(),
                    ws_debugger_url: t.ws_debugger_url,
                })
            })
            .collect())
    }

    /// Resolves the page WebSocket debugger URL for an explicit `target_id` or the primary page tab.
    pub async fn resolve_page_ws_url(
        port: u16,
        target_id: Option<&str>,
    ) -> Result<(String, String), String> {
        let tabs = Self::list_tabs(port).await?;
        let picked = match target_id.filter(|s| !s.trim().is_empty()) {
            Some(tid) => tabs
                .into_iter()
                .find(|t| t.id == tid)
                .ok_or_else(|| format!("Tab target '{tid}' not found"))?,
            None => tabs
                .into_iter()
                .find(|t| t.ws_debugger_url.is_some())
                .ok_or_else(|| "No active page tab found".to_string())?,
        };
        let ws = picked
            .ws_debugger_url
            .ok_or_else(|| format!("Tab '{}' has no WebSocket debugger URL", picked.id))?;
        Ok((picked.id, ws))
    }

    /// Opens a new tab in a running Chromium session via browser CDP.
    pub async fn create_tab(browser_ws_url: &str, url: &str) -> Result<String, String> {
        let conn = Self::connect(browser_ws_url).await?;
        let target = if url.trim().is_empty() {
            "about:blank"
        } else {
            url
        };
        let res = conn
            .send_command("Target.createTarget", serde_json::json!({ "url": target }))
            .await;
        conn.close();
        let val = res?;
        val.get("targetId")
            .and_then(|v| v.as_str())
            .map(ToString::to_string)
            .ok_or_else(|| "CDP Target.createTarget missing targetId".to_string())
    }

    /// Activates an open tab in a running Chromium session.
    pub async fn activate_tab(browser_ws_url: &str, target_id: &str) -> Result<(), String> {
        let conn = Self::connect(browser_ws_url).await?;
        let res = conn
            .send_command(
                "Target.activateTarget",
                serde_json::json!({ "targetId": target_id }),
            )
            .await;
        conn.close();
        res.map(|_| ())
    }

    /// Closes an open tab in a running Chromium session.
    pub async fn close_tab(browser_ws_url: &str, target_id: &str) -> Result<bool, String> {
        let conn = Self::connect(browser_ws_url).await?;
        let res = conn
            .send_command(
                "Target.closeTarget",
                serde_json::json!({ "targetId": target_id }),
            )
            .await;
        conn.close();
        let val = res?;
        Ok(val.get("success").and_then(|v| v.as_bool()).unwrap_or(true))
    }

    /// Runs a navigation action (`goto`, `reload`, `back`, `forward`) on a target page tab.
    pub async fn navigate_page_tab(
        page_ws_url: &str,
        action: &str,
        url: Option<&str>,
    ) -> Result<String, String> {
        let conn = Self::connect(page_ws_url).await?;
        let _ = conn
            .send_command("Page.enable", serde_json::json!({}))
            .await;
        let outcome = match action {
            "goto" => {
                let target_url = url
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "URL is required for navigation".to_string())?;
                conn.send_command("Page.navigate", serde_json::json!({ "url": target_url }))
                    .await
                    .map(|_| target_url.to_string())
            }
            "reload" => {
                let res = conn
                    .send_command("Page.reload", serde_json::json!({}))
                    .await
                    .map(|_| "reloaded".to_string());
                if res.is_ok() {
                    let deadline = std::time::Instant::now() + Duration::from_millis(2_000);
                    tokio::time::sleep(Duration::from_millis(120)).await;
                    while std::time::Instant::now() < deadline {
                        if let Ok(state) = conn
                            .send_command(
                                "Runtime.evaluate",
                                serde_json::json!({
                                    "expression": "document.readyState",
                                    "returnByValue": true
                                }),
                            )
                            .await
                            && state.pointer("/result/value").and_then(|v| v.as_str())
                                == Some("complete")
                        {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(80)).await;
                    }
                }
                res
            }
            "back" => conn
                .send_command(
                    "Runtime.evaluate",
                    serde_json::json!({ "expression": "window.history.back()" }),
                )
                .await
                .map(|_| "back".to_string()),
            "forward" => conn
                .send_command(
                    "Runtime.evaluate",
                    serde_json::json!({ "expression": "window.history.forward()" }),
                )
                .await
                .map(|_| "forward".to_string()),
            other => Err(format!("Unsupported navigation action '{other}'")),
        };
        conn.close();
        outcome
    }

    /// Captures a live screenshot (`jpeg` or `png`) of a target page tab over CDP.
    pub async fn capture_page_screenshot(
        page_ws_url: &str,
        format: &str,
        quality: Option<u8>,
        full_page: bool,
    ) -> Result<ScreenshotCapture, String> {
        let fmt = if format.eq_ignore_ascii_case("png") {
            "png"
        } else {
            "jpeg"
        };
        let conn = Self::connect(page_ws_url).await?;
        let _ = conn.send_command("Page.enable", Value::Null).await;
        let _ = conn.send_command("Page.bringToFront", Value::Null).await;
        let mut width = None;
        let mut height = None;

        let mut params = serde_json::json!({
            "format": fmt,
            "fromSurface": true,
            "optimizeForSpeed": false,
        });
        if fmt == "jpeg" {
            params["quality"] = serde_json::json!(quality.unwrap_or(75).clamp(10, 100));
        }
        if let Ok(metrics) = conn
            .send_command("Page.getLayoutMetrics", Value::Null)
            .await
        {
            let size = if full_page {
                metrics
                    .get("contentSize")
                    .or_else(|| metrics.get("cssContentSize"))
            } else {
                metrics
                    .get("layoutViewport")
                    .or_else(|| metrics.get("cssLayoutViewport"))
            };
            width = size
                .and_then(|s| s.get("width").or_else(|| s.get("clientWidth")))
                .and_then(|v| v.as_f64())
                .map(|v| v.round().max(1.0) as u32);
            height = size
                .and_then(|s| s.get("height").or_else(|| s.get("clientHeight")))
                .and_then(|v| v.as_f64())
                .map(|v| v.round().max(1.0) as u32);
        }
        if full_page {
            params["captureBeyondViewport"] = serde_json::json!(true);
        }

        let res = conn.send_command("Page.captureScreenshot", params).await;
        conn.close();
        let payload = res?;
        let base64 = payload
            .get("data")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "CDP Page.captureScreenshot returned empty image data".to_string())?
            .to_string();

        Ok(ScreenshotCapture {
            format: fmt.to_string(),
            base64,
            width,
            height,
        })
    }

    /// Clears origin cache and web storage (`storageTypes`) via CDP `Storage.clearDataForOrigin`.
    pub async fn clear_page_storage(
        page_ws_url: &str,
        origin_override: Option<&str>,
        storage_types: &str,
    ) -> Result<String, String> {
        let conn = Self::connect(page_ws_url).await?;
        let origin =
            if let Some(explicit) = origin_override.map(str::trim).filter(|s| !s.is_empty()) {
                explicit.to_string()
            } else {
                let eval = conn
                    .send_command(
                        "Runtime.evaluate",
                        serde_json::json!({
                            "expression": "window.location.origin",
                            "returnByValue": true
                        }),
                    )
                    .await;
                match eval {
                    Ok(v) => v
                        .pointer("/result/value")
                        .and_then(|val| val.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    Err(err) => {
                        conn.close();
                        return Err(err);
                    }
                }
            };

        if !origin.starts_with("http://") && !origin.starts_with("https://") {
            conn.close();
            return Err("Active tab does not have an HTTP(S) origin to clear".to_string());
        }

        let res = conn
            .send_command(
                "Storage.clearDataForOrigin",
                serde_json::json!({
                    "origin": origin,
                    "storageTypes": storage_types,
                }),
            )
            .await;
        conn.close();
        res.map(|_| origin)
    }

    /// Evaluates JavaScript strictly inside a CDP Isolated World with a hard timeout.
    pub async fn evaluate_page_isolated(
        page_ws_url: &str,
        script: &str,
        timeout_ms: u64,
    ) -> Result<Value, String> {
        let conn = Self::connect(page_ws_url).await?;
        let stealth = crate::cdp::stealth::StealthEngine::new(Arc::clone(&conn));
        let bounded = tokio::time::timeout(
            Duration::from_millis(timeout_ms.clamp(250, 30_000)),
            stealth.evaluate_isolated(script),
        )
        .await;
        conn.close();
        match bounded {
            Ok(inner) => inner,
            Err(_) => Err(format!("Script evaluation timed out after {timeout_ms}ms")),
        }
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
        let (outbound_tx, mut outbound_rx) = mpsc::channel::<Message>(256);
        let close_notify = Arc::new(tokio::sync::Notify::new());
        let (event_tx, _) = broadcast::channel::<(String, Value)>(256);
        let pending = Arc::new(Mutex::new(HashMap::<
            u64,
            oneshot::Sender<Result<Value, String>>,
        >::new()));

        // Outbound pump (stops promptly when inbound pump exits or channel closes)
        let close_wait = Arc::clone(&close_notify);
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = close_wait.notified() => break,
                    maybe_msg = outbound_rx.recv() => {
                        let Some(msg) = maybe_msg else { break };
                        if let Err(e) = write.send(msg).await {
                            warn!("CDP WebSocket outbound send error: {}", e);
                            break;
                        }
                    }
                }
            }
        });

        // Inbound pump
        let pending_reader = Arc::clone(&pending);
        let event_tx_reader = event_tx.clone();
        let close_signal = Arc::clone(&close_notify);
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
                            } else if let Some(method) = resp.method {
                                debug!("CDP Event received: {}", method);
                                let _ = event_tx_reader
                                    .send((method, resp.params.unwrap_or(Value::Null)));
                            }
                        }
                    }
                    Ok(Message::Close(_)) => {
                        debug!("CDP connection closed by remote browser");
                        break;
                    }
                    Err(tokio_tungstenite::tungstenite::Error::Protocol(
                        tokio_tungstenite::tungstenite::error::ProtocolError::ResetWithoutClosingHandshake,
                    ))
                    | Err(tokio_tungstenite::tungstenite::Error::AlreadyClosed)
                    | Err(tokio_tungstenite::tungstenite::Error::ConnectionClosed) => {
                        debug!("CDP WebSocket closed without handshake by remote browser");
                        break;
                    }
                    Err(e) => {
                        error!("CDP read error: {}", e);
                        break;
                    }
                    _ => {}
                }
            }
            close_signal.notify_waiters();
            pending_reader.lock().await.clear();
        });

        Ok(Arc::new(Self {
            next_id: AtomicU64::new(1),
            outbound_tx,
            pending_requests: pending,
            event_tx,
        }))
    }

    /// Sends a graceful WebSocket Close frame to the remote Chromium target.
    pub fn close(&self) {
        let _ = self.outbound_tx.try_send(Message::Close(None));
    }

    #[cfg(test)]
    pub(crate) fn dummy_for_test() -> Arc<Self> {
        let (outbound_tx, _outbound_rx) = mpsc::channel(256);
        let (event_tx, _) = broadcast::channel(8);
        Arc::new(Self {
            next_id: AtomicU64::new(1),
            outbound_tx,
            pending_requests: Arc::new(Mutex::new(HashMap::new())),
            event_tx,
        })
    }

    /// Sends a raw CDP command and waits for its matched JSON-RPC response
    pub async fn send_command(&self, method: &str, params: Value) -> Result<Value, String> {
        struct PendingCleanup<'a> {
            map: &'a PendingRequestMap,
            id: u64,
            armed: bool,
        }
        impl Drop for PendingCleanup<'_> {
            fn drop(&mut self) {
                if !self.armed {
                    return;
                }
                if let Ok(mut map) = self.map.try_lock() {
                    map.remove(&self.id);
                }
            }
        }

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
        let mut cleanup = PendingCleanup {
            map: &self.pending_requests,
            id,
            armed: true,
        };

        if let Err(e) = self.outbound_tx.send(Message::Text(req_json.into())).await {
            cleanup.armed = false;
            self.pending_requests.lock().await.remove(&id);
            return Err(format!("Failed to enqueue CDP message: {}", e));
        }

        match tokio::time::timeout(Duration::from_secs(15), rx).await {
            Ok(Ok(res)) => {
                cleanup.armed = false;
                res
            }
            Ok(Err(_)) => {
                cleanup.armed = false;
                Err("CDP response channel dropped".to_string())
            }
            Err(_) => {
                cleanup.armed = false;
                self.pending_requests.lock().await.remove(&id);
                Err(format!("CDP command '{}' timed out after 15s", method))
            }
        }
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

    /// Expands target CDP `(left, top, width, height)` by physical invisible Windows DWM frame
    /// borders converted into the window's effective CDP DIP units so visible frames align seamlessly.
    #[cfg(any(target_os = "windows", test))]
    pub(crate) fn expand_bounds_for_frame_insets(
        left: i32,
        top: i32,
        width: u32,
        height: u32,
        phys_insets: (i32, i32, i32, i32),
        cdp_scale: f64,
    ) -> (i32, i32, u32, u32) {
        let scale = if cdp_scale.is_finite() && cdp_scale > 0.1 {
            cdp_scale
        } else {
            1.0
        };
        let to_dip = |px: i32| (f64::from(px.clamp(0, 32)) / scale).round() as i32;
        let (dl, dt, dr, db) = (
            to_dip(phys_insets.0),
            to_dip(phys_insets.1),
            to_dip(phys_insets.2),
            to_dip(phys_insets.3),
        );
        (
            left - dl,
            top - dt,
            width.saturating_add((dl + dr).max(0) as u32),
            height.saturating_add((dt + db).max(0) as u32),
        )
    }

    fn compensate_platform_frame_bounds(
        left: i32,
        top: i32,
        width: u32,
        height: u32,
        pid: Option<u32>,
        cdp_scale_override: Option<f64>,
    ) -> (i32, i32, u32, u32) {
        #[cfg(target_os = "windows")]
        {
            let (phys_insets, os_scale) =
                super::window_ops::win_frame::query_frame_insets_and_scale(pid);
            let effective_scale = cdp_scale_override
                .filter(|v| v.is_finite() && *v > 0.1)
                .unwrap_or(os_scale);
            Self::expand_bounds_for_frame_insets(
                left,
                top,
                width,
                height,
                phys_insets,
                effective_scale,
            )
        }
        #[cfg(not(target_os = "windows"))]
        {
            let _ = (pid, cdp_scale_override);
            (left, top, width, height)
        }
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
        self.set_browser_window_bounds_with_pid(left, top, width, height, None, None)
            .await
    }

    pub(crate) async fn resolve_window_id_for_target(
        &self,
    ) -> Result<(Option<String>, i64), String> {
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

        Ok((target_id, window_id))
    }

    pub(crate) async fn ensure_normal_window_state(&self, window_id: i64) {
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
    }

    /// Variant of [`Self::set_browser_window_bounds`] that also compensates for platform-specific
    /// invisible resize borders (e.g. Windows DWM drop-shadow insets) using the owning `pid`.
    pub async fn set_browser_window_bounds_with_pid(
        &self,
        left: i32,
        top: i32,
        width: u32,
        height: u32,
        pid: Option<u32>,
        cdp_scale_override: Option<f64>,
    ) -> Result<(), String> {
        let (_, window_id) = self.resolve_window_id_for_target().await?;
        self.ensure_normal_window_state(window_id).await;

        let (left, top, width, height) = Self::compensate_platform_frame_bounds(
            left,
            top,
            width,
            height,
            pid,
            cdp_scale_override,
        );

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
    fn test_expand_bounds_for_frame_insets() {
        assert_eq!(
            CdpConnection::expand_bounds_for_frame_insets(0, 0, 960, 516, (7, 0, 7, 7), 1.0),
            (-7, 0, 974, 523)
        );
        assert_eq!(
            CdpConnection::expand_bounds_for_frame_insets(960, 0, 960, 516, (8, 0, 8, 8), 1.0),
            (952, 0, 976, 524)
        );
        assert_eq!(
            CdpConnection::expand_bounds_for_frame_insets(0, 413, 768, 413, (8, 0, 8, 8), 1.25),
            (-6, 413, 780, 419)
        );
        assert_eq!(
            CdpConnection::expand_bounds_for_frame_insets(0, 0, 960, 516, (0, 0, 0, 0), 1.0),
            (0, 0, 960, 516)
        );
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
