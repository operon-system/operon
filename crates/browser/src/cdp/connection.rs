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

    /// Expands target CDP `(left, top, width, height)` by physical invisible Windows DWM frame
    /// borders converted into the window's effective CDP DIP units so visible frames align seamlessly.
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
            let (phys_insets, os_scale) = win_frame::query_frame_insets_and_scale(pid);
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

/// Target window geometry & optional host PID/scale context for CDP teleportation.
#[derive(Debug, Clone)]
pub struct WindowTeleportTarget {
    pub ws_url: String,
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub pid: Option<u32>,
    pub cdp_scale_override: Option<f64>,
}

/// Connects to `ws_url` and teleports that Chromium window to exact bounds.
pub async fn teleport_browser_window(
    ws_url: &str,
    left: i32,
    top: i32,
    width: u32,
    height: u32,
) -> Result<(), String> {
    teleport_browser_window_with_pid(ws_url, left, top, width, height, None, None).await
}

/// Connects to `ws_url` and teleports that Chromium window, compensating platform DWM insets.
pub async fn teleport_browser_window_with_pid(
    ws_url: &str,
    left: i32,
    top: i32,
    width: u32,
    height: u32,
    pid: Option<u32>,
    cdp_scale_override: Option<f64>,
) -> Result<(), String> {
    if ws_url.trim().is_empty() || ws_url.starts_with("zero-port") {
        return Ok(());
    }
    let conn = CdpConnection::connect(ws_url).await?;
    conn.set_browser_window_bounds_with_pid(left, top, width, height, pid, cdp_scale_override)
        .await
}

/// Teleports multiple running Chromium sessions into assigned screen cells concurrently.
pub async fn teleport_browser_windows_batch(
    targets: Vec<(String, i32, i32, u32, u32)>,
) -> Vec<(String, Result<(), String>)> {
    let items = targets
        .into_iter()
        .map(|(ws_url, left, top, width, height)| WindowTeleportTarget {
            ws_url,
            left,
            top,
            width,
            height,
            pid: None,
            cdp_scale_override: None,
        })
        .collect();
    teleport_browser_windows_targets(items).await
}

/// Teleports multiple running Chromium sessions using per-window PID and DPR metadata.
pub async fn teleport_browser_windows_targets(
    targets: Vec<WindowTeleportTarget>,
) -> Vec<(String, Result<(), String>)> {
    let mut join_set = tokio::task::JoinSet::new();
    for target in targets {
        join_set.spawn(async move {
            let res = teleport_browser_window_with_pid(
                &target.ws_url,
                target.left,
                target.top,
                target.width,
                target.height,
                target.pid,
                target.cdp_scale_override,
            )
            .await;
            (target.ws_url, res)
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

#[cfg(target_os = "windows")]
mod win_frame {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::os::raw::c_char;

    type Hwnd = *mut c_void;
    type HModule = *mut c_void;
    type FarProc = *const c_void;
    type EnumWindowsProc = unsafe extern "system" fn(Hwnd, isize) -> i32;
    type DwmGetWindowAttributeFn = unsafe extern "system" fn(Hwnd, u32, *mut Rect, u32) -> i32;
    type GetDpiForWindowFn = unsafe extern "system" fn(Hwnd) -> u32;

    const DWMWA_EXTENDED_FRAME_BOUNDS: u32 = 9;
    const SM_CXSIZEFRAME: i32 = 32;
    const SM_CXPADDEDBORDER: i32 = 92;
    const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(lp_enum_func: EnumWindowsProc, l_param: isize) -> i32;
        fn GetWindowThreadProcessId(hwnd: Hwnd, lpdw_process_id: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: Hwnd) -> i32;
        fn IsIconic(hwnd: Hwnd) -> i32;
        fn GetWindowRect(hwnd: Hwnd, lp_rect: *mut Rect) -> i32;
        fn GetSystemMetrics(n_index: i32) -> i32;
        fn SetThreadDpiAwarenessContext(dpi_context: *mut c_void) -> *mut c_void;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryA(lp_lib_file_name: *const c_char) -> HModule;
        fn GetProcAddress(h_module: HModule, lp_proc_name: *const c_char) -> FarProc;
    }

    struct DpiScope(*mut c_void);

    impl Drop for DpiScope {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    SetThreadDpiAwarenessContext(self.0);
                }
            }
        }
    }

    struct FindWindowCtx {
        pid: u32,
        best_hwnd: Hwnd,
        best_area: i64,
        best_rect: Rect,
    }

    unsafe extern "system" fn enum_cb(hwnd: Hwnd, l_param: isize) -> i32 {
        let ctx = unsafe { &mut *(l_param as *mut FindWindowCtx) };
        if unsafe { IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 } {
            return 1;
        }
        let mut wpid: u32 = 0;
        unsafe { GetWindowThreadProcessId(hwnd, &mut wpid) };
        if wpid != ctx.pid {
            return 1;
        }
        let mut rect = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
            return 1;
        }
        let w = i64::from(rect.right - rect.left);
        let h = i64::from(rect.bottom - rect.top);
        if w > 100 && h > 100 {
            let area = w.saturating_mul(h);
            if area > ctx.best_area {
                ctx.best_area = area;
                ctx.best_hwnd = hwnd;
                ctx.best_rect = rect;
            }
        }
        1
    }

    pub fn query_frame_insets_and_scale(pid: Option<u32>) -> ((i32, i32, i32, i32), f64) {
        let prev_ctx = unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 as *mut c_void)
        };
        let _guard = DpiScope(prev_ctx);

        let fallback_border = unsafe {
            (GetSystemMetrics(SM_CXSIZEFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER)).clamp(0, 16)
        };
        let fallback_insets = (fallback_border, 0, fallback_border, fallback_border);

        let Some(target_pid) = pid.filter(|&p| p > 0) else {
            return (fallback_insets, 1.0);
        };

        let mut ctx = FindWindowCtx {
            pid: target_pid,
            best_hwnd: std::ptr::null_mut(),
            best_area: 0,
            best_rect: Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
        };
        unsafe {
            EnumWindows(enum_cb, &mut ctx as *mut FindWindowCtx as isize);
        }
        if ctx.best_hwnd.is_null() {
            return (fallback_insets, 1.0);
        }

        let os_scale = unsafe {
            let user32 = LoadLibraryA(c"user32.dll".as_ptr());
            let proc_addr = if user32.is_null() {
                std::ptr::null()
            } else {
                GetProcAddress(user32, c"GetDpiForWindow".as_ptr())
            };
            if proc_addr.is_null() {
                1.0
            } else {
                let get_dpi = std::mem::transmute::<FarProc, GetDpiForWindowFn>(proc_addr);
                let dpi = get_dpi(ctx.best_hwnd);
                if dpi >= 72 {
                    f64::from(dpi) / 96.0
                } else {
                    1.0
                }
            }
        };

        let dwm_insets = unsafe {
            let dwmapi = LoadLibraryA(c"dwmapi.dll".as_ptr());
            let proc_addr = if dwmapi.is_null() {
                std::ptr::null()
            } else {
                GetProcAddress(dwmapi, c"DwmGetWindowAttribute".as_ptr())
            };
            if proc_addr.is_null() {
                None
            } else {
                let dwm_get = std::mem::transmute::<FarProc, DwmGetWindowAttributeFn>(proc_addr);
                let mut ext = Rect {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                let hr = dwm_get(
                    ctx.best_hwnd,
                    DWMWA_EXTENDED_FRAME_BOUNDS,
                    &mut ext,
                    size_of::<Rect>() as u32,
                );
                if hr == 0 {
                    let l = (ext.left - ctx.best_rect.left).clamp(0, 32);
                    let t = (ext.top - ctx.best_rect.top).clamp(0, 32);
                    let r = (ctx.best_rect.right - ext.right).clamp(0, 32);
                    let b = (ctx.best_rect.bottom - ext.bottom).clamp(0, 32);
                    if l > 0 || t > 0 || r > 0 || b > 0 {
                        Some((l, t, r, b))
                    } else {
                        None
                    }
                } else {
                    None
                }
            }
        };

        (dwm_insets.unwrap_or(fallback_insets), os_scale)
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
