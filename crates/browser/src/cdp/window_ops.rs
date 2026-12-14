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
