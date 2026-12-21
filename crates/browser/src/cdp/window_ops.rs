use serde_json::Value;
use std::time::Duration;

use super::connection::CdpConnection;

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

impl CdpConnection {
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

/// Restores and brings a running Chromium session window to the front on the host screen.
pub async fn focus_browser_window(
    ws_url: Option<&str>,
    pid: Option<u32>,
) -> Result<Option<String>, String> {
    let mut active_target_id = None;
    if let Some(ws) = ws_url
        && !ws.trim().is_empty()
        && !ws.starts_with("zero-port")
    {
        let conn = CdpConnection::connect(ws).await?;
        let (target_id, window_id) = conn.resolve_window_id_for_target().await?;
        conn.ensure_normal_window_state(window_id).await;
        if let Some(ref tid) = target_id {
            let _ = conn
                .send_command(
                    "Target.activateTarget",
                    serde_json::json!({ "targetId": tid }),
                )
                .await;
        }
        active_target_id = target_id;
        conn.close();
    }

    #[cfg(target_os = "windows")]
    let os_focused = pid
        .filter(|&p| p > 0)
        .is_some_and(win_frame::bring_pid_window_to_front);
    #[cfg(not(target_os = "windows"))]
    let os_focused = false;

    if active_target_id.is_none() && !os_focused && pid.is_none() {
        return Err("No live window handle or CDP target available to focus".to_string());
    }

    Ok(active_target_id)
}

/// Minimizes a running Chromium session window via CDP.
pub async fn minimize_browser_window(ws_url: &str) -> Result<(), String> {
    if ws_url.trim().is_empty() || ws_url.starts_with("zero-port") {
        return Ok(());
    }
    let conn = CdpConnection::connect(ws_url).await?;
    let (_, window_id) = conn.resolve_window_id_for_target().await?;
    let res = conn
        .send_command(
            "Browser.setWindowBounds",
            serde_json::json!({
                "windowId": window_id,
                "bounds": { "windowState": "minimized" }
            }),
        )
        .await;
    conn.close();
    res.map(|_| ())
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
pub(crate) mod win_frame {
    use std::ffi::c_void;
    use std::mem::size_of;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow,
        SetThreadDpiAwarenessContext,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, EnumWindows, GetSystemMetrics, GetWindowRect, GetWindowThreadProcessId,
        IsIconic, IsWindowVisible, SM_CXPADDEDBORDER, SM_CXSIZEFRAME, SW_RESTORE,
        SetForegroundWindow, ShowWindow,
    };
    use windows_sys::core::BOOL;

    struct DpiScope(DPI_AWARENESS_CONTEXT);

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
        include_minimized: bool,
        best_hwnd: HWND,
        best_area: i64,
        best_rect: RECT,
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, l_param: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(l_param as *mut FindWindowCtx) };
        if unsafe { IsWindowVisible(hwnd) == 0 } {
            return 1;
        }
        if !ctx.include_minimized && unsafe { IsIconic(hwnd) != 0 } {
            return 1;
        }
        let mut wpid: u32 = 0;
        unsafe { GetWindowThreadProcessId(hwnd, &mut wpid) };
        if wpid != ctx.pid {
            return 1;
        }
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
            return 1;
        }
        let is_iconic = unsafe { IsIconic(hwnd) != 0 };
        let w = i64::from(rect.right - rect.left);
        let h = i64::from(rect.bottom - rect.top);
        if is_iconic && ctx.include_minimized && ctx.best_hwnd.is_null() {
            ctx.best_hwnd = hwnd;
            ctx.best_rect = rect;
        } else if w > 100 && h > 100 {
            let area = w.saturating_mul(h);
            if area > ctx.best_area {
                ctx.best_area = area;
                ctx.best_hwnd = hwnd;
                ctx.best_rect = rect;
            }
        }
        1
    }

    fn find_best_window(pid: u32, include_minimized: bool) -> Option<(HWND, RECT)> {
        let mut ctx = FindWindowCtx {
            pid,
            include_minimized,
            best_hwnd: std::ptr::null_mut(),
            best_area: 0,
            best_rect: RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
        };
        unsafe {
            EnumWindows(Some(enum_cb), &mut ctx as *mut FindWindowCtx as LPARAM);
        }
        (!ctx.best_hwnd.is_null()).then_some((ctx.best_hwnd, ctx.best_rect))
    }

    pub fn bring_pid_window_to_front(pid: u32) -> bool {
        let Some((hwnd, _)) = find_best_window(pid, true) else {
            return false;
        };
        unsafe {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            BringWindowToTop(hwnd);
            SetForegroundWindow(hwnd);
        }
        true
    }

    pub fn query_frame_insets_and_scale(pid: Option<u32>) -> ((i32, i32, i32, i32), f64) {
        let prev_ctx =
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let _guard = DpiScope(prev_ctx);

        let fallback_border = unsafe {
            (GetSystemMetrics(SM_CXSIZEFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER)).clamp(0, 16)
        };
        let fallback_insets = (fallback_border, 0, fallback_border, fallback_border);

        let Some(target_pid) = pid.filter(|&p| p > 0) else {
            return (fallback_insets, 1.0);
        };

        let Some((best_hwnd, best_rect)) = find_best_window(target_pid, false) else {
            return (fallback_insets, 1.0);
        };

        let dpi = unsafe { GetDpiForWindow(best_hwnd) };
        let os_scale = if dpi >= 72 {
            f64::from(dpi) / 96.0
        } else {
            1.0
        };

        let mut ext = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        let hr = unsafe {
            DwmGetWindowAttribute(
                best_hwnd,
                DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                &mut ext as *mut RECT as *mut c_void,
                size_of::<RECT>() as u32,
            )
        };
        let dwm_insets = if hr == 0 {
            let l = (ext.left - best_rect.left).clamp(0, 32);
            let t = (ext.top - best_rect.top).clamp(0, 32);
            let r = (best_rect.right - ext.right).clamp(0, 32);
            let b = (best_rect.bottom - ext.bottom).clamp(0, 32);
            (l > 0 || t > 0 || r > 0 || b > 0).then_some((l, t, r, b))
        } else {
            None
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
}
