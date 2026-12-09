use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
/// Logical or physical rectangular bounds of a display or work area.
pub struct DisplayRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(rename_all = "camelCase")]
/// Connected host monitor geometry and DPI scaling descriptor.
pub struct DisplayMonitorInfo {
    pub index: u32,
    pub id: String,
    pub name: String,
    pub is_primary: bool,
    pub scale_factor: f64,
    pub bounds: DisplayRect,
    pub work_area: DisplayRect,
    pub physical_bounds: DisplayRect,
    pub physical_work_area: DisplayRect,
}

#[derive(Debug, Clone)]
struct RawMonitorInput {
    id: String,
    name: String,
    is_primary: bool,
    scale_factor: f64,
    physical_bounds: DisplayRect,
    physical_work_area: DisplayRect,
}

fn scale_coord(value: i32, scale: f64) -> i32 {
    if scale <= 0.0 || (scale - 1.0).abs() < 0.001 {
        return value;
    }
    ((value as f64) / scale).round() as i32
}

fn scale_size(value: u32, scale: f64) -> u32 {
    if scale <= 0.0 || (scale - 1.0).abs() < 0.001 {
        return value.max(1);
    }
    ((f64::from(value)) / scale).round().max(1.0) as u32
}

fn to_logical_rect(rect: &DisplayRect, scale: f64) -> DisplayRect {
    DisplayRect {
        x: scale_coord(rect.x, scale),
        y: scale_coord(rect.y, scale),
        width: scale_size(rect.width, scale),
        height: scale_size(rect.height, scale),
    }
}

/// Normalizes, sorts (primary first, then left-to-right, top-to-bottom), and indexes monitors.
fn finalize_monitors(mut items: Vec<RawMonitorInput>) -> Vec<DisplayMonitorInfo> {
    items.sort_by(|a, b| {
        b.is_primary
            .cmp(&a.is_primary)
            .then_with(|| a.physical_bounds.x.cmp(&b.physical_bounds.x))
            .then_with(|| a.physical_bounds.y.cmp(&b.physical_bounds.y))
            .then_with(|| a.id.cmp(&b.id))
    });

    items
        .into_iter()
        .enumerate()
        .map(|(idx, item)| {
            let scale = if item.scale_factor.is_finite() && item.scale_factor > 0.1 {
                (item.scale_factor * 100.0).round() / 100.0
            } else {
                1.0
            };
            DisplayMonitorInfo {
                index: idx as u32,
                id: item.id,
                name: item.name,
                is_primary: item.is_primary,
                scale_factor: scale,
                bounds: to_logical_rect(&item.physical_bounds, scale),
                work_area: to_logical_rect(&item.physical_work_area, scale),
                physical_bounds: item.physical_bounds,
                physical_work_area: item.physical_work_area,
            }
        })
        .collect()
}

/// Lists connected physical monitors on the current host machine.
pub fn collect_connected_monitors() -> Vec<DisplayMonitorInfo> {
    let raw = collect_os_monitors();
    finalize_monitors(raw)
}

#[cfg(target_os = "windows")]
fn collect_os_monitors() -> Vec<RawMonitorInput> {
    // Run on a short-lived worker thread so temporary Per-Monitor DPI v2 context never alters daemon thread state.
    std::thread::spawn(windows_impl::enumerate_monitors)
        .join()
        .unwrap_or_default()
}

#[cfg(target_os = "windows")]
mod windows_impl {
    use super::{DisplayRect, RawMonitorInput};
    use std::ffi::{c_char, c_void};
    use std::mem::size_of;
    use std::ptr;

    type HMonitor = *mut c_void;
    type Hdc = *mut c_void;
    type Lprc = *const Rect;
    type HModule = *mut c_void;
    type FarProc = *const c_void;

    const MONITORINFOF_PRIMARY: u32 = 1;
    const MDT_EFFECTIVE_DPI: u32 = 0;
    const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: isize = -4;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    #[repr(C)]
    struct MonitorInfoExW {
        cb_size: u32,
        rc_monitor: Rect,
        rc_work: Rect,
        dw_flags: u32,
        sz_device: [u16; 32],
    }

    type MonitorEnumProc = unsafe extern "system" fn(HMonitor, Hdc, Lprc, isize) -> i32;
    type GetDpiForMonitorFn = unsafe extern "system" fn(HMonitor, u32, *mut u32, *mut u32) -> i32;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumDisplayMonitors(
            hdc: Hdc,
            lprc_clip: *const Rect,
            lpfn_enum: MonitorEnumProc,
            dw_data: isize,
        ) -> i32;
        fn GetMonitorInfoW(hmonitor: HMonitor, lpmi: *mut MonitorInfoExW) -> i32;
        fn SetThreadDpiAwarenessContext(dpi_context: *mut c_void) -> *mut c_void;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryA(lp_lib_file_name: *const c_char) -> HModule;
        fn GetProcAddress(h_module: HModule, lp_proc_name: *const c_char) -> FarProc;
    }

    struct EnumContext {
        items: Vec<RawMonitorInput>,
        get_dpi_for_monitor: Option<GetDpiForMonitorFn>,
    }

    fn resolve_get_dpi_fn() -> Option<GetDpiForMonitorFn> {
        // SAFETY: Null-terminated ASCII module/symbol names passed to Windows loader APIs.
        unsafe {
            let module = LoadLibraryA(c"shcore.dll".as_ptr());
            if module.is_null() {
                return None;
            }
            let proc_addr = GetProcAddress(module, c"GetDpiForMonitor".as_ptr());
            if proc_addr.is_null() {
                None
            } else {
                Some(std::mem::transmute::<FarProc, GetDpiForMonitorFn>(
                    proc_addr,
                ))
            }
        }
    }

    fn decode_device_name(buf: &[u16; 32]) -> String {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let raw = String::from_utf16_lossy(&buf[..len]).trim().to_string();
        if raw.is_empty() {
            "DISPLAY".to_string()
        } else {
            raw
        }
    }

    fn friendly_display_label(id: &str) -> String {
        id.strip_prefix(r"\\.\").unwrap_or(id).to_string()
    }

    fn rect_to_display(rect: Rect) -> DisplayRect {
        let width = rect.right.saturating_sub(rect.left).max(1) as u32;
        let height = rect.bottom.saturating_sub(rect.top).max(1) as u32;
        DisplayRect {
            x: rect.left,
            y: rect.top,
            width,
            height,
        }
    }

    unsafe extern "system" fn enum_callback(
        hmonitor: HMonitor,
        _hdc: Hdc,
        _lprc: Lprc,
        dw_data: isize,
    ) -> i32 {
        // SAFETY: `dw_data` is passed synchronously from `enumerate_monitors` for the lifetime of `EnumDisplayMonitors`.
        let ctx = unsafe { &mut *(dw_data as *mut EnumContext) };
        let mut info = MonitorInfoExW {
            cb_size: size_of::<MonitorInfoExW>() as u32,
            rc_monitor: Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            rc_work: Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            dw_flags: 0,
            sz_device: [0; 32],
        };

        // SAFETY: `info` has `cb_size` initialized to `size_of::<MonitorInfoExW>()`.
        if unsafe { GetMonitorInfoW(hmonitor, &mut info) } == 0 {
            return 1;
        }

        let mut scale_factor = 1.0_f64;
        if let Some(get_dpi) = ctx.get_dpi_for_monitor {
            let mut dpi_x = 96_u32;
            let mut dpi_y = 96_u32;
            // SAFETY: `hmonitor` is valid inside `EnumDisplayMonitors` callback and output pointers are valid stack variables.
            if unsafe { get_dpi(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) } == 0
                && dpi_x >= 48
            {
                scale_factor = f64::from(dpi_x) / 96.0;
            }
        }

        let id = decode_device_name(&info.sz_device);
        let name = friendly_display_label(&id);
        let is_primary = (info.dw_flags & MONITORINFOF_PRIMARY) != 0;

        ctx.items.push(RawMonitorInput {
            id,
            name,
            is_primary,
            scale_factor,
            physical_bounds: rect_to_display(info.rc_monitor),
            physical_work_area: rect_to_display(info.rc_work),
        });
        1
    }

    pub fn enumerate_monitors() -> Vec<RawMonitorInput> {
        let mut ctx = EnumContext {
            items: Vec::new(),
            get_dpi_for_monitor: resolve_get_dpi_fn(),
        };

        // SAFETY: Setting thread-scoped Per-Monitor DPI v2 awareness and calling synchronous `EnumDisplayMonitors`.
        unsafe {
            let prev = SetThreadDpiAwarenessContext(
                DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 as *mut c_void,
            );
            EnumDisplayMonitors(
                ptr::null_mut(),
                ptr::null(),
                enum_callback,
                (&mut ctx as *mut EnumContext) as isize,
            );
            if !prev.is_null() {
                SetThreadDpiAwarenessContext(prev);
            }
        }
        ctx.items
    }
}

#[cfg(target_os = "linux")]
fn collect_os_monitors() -> Vec<RawMonitorInput> {
    if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
        return Vec::new();
    }
    let Ok(output) = std::process::Command::new("xrandr").arg("--query").output() else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    parse_xrandr_output(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(target_os = "macos")]
fn collect_os_monitors() -> Vec<RawMonitorInput> {
    let Ok(output) = std::process::Command::new("system_profiler")
        .args(["SPDisplaysDataType", "-json"])
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    parse_macos_displays_json(&String::from_utf8_lossy(&output.stdout))
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
fn collect_os_monitors() -> Vec<RawMonitorInput> {
    Vec::new()
}

#[cfg(any(target_os = "linux", test))]
fn parse_xrandr_output(stdout: &str) -> Vec<RawMonitorInput> {
    let mut results = Vec::new();
    for line in stdout.lines() {
        if !line.contains(" connected ") {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(name) = parts.next() else {
            continue;
        };
        let is_primary = line.contains(" primary ");
        let geom_token = line
            .split_whitespace()
            .find(|tok| tok.contains('x') && tok.contains('+'));
        let Some(geom) = geom_token else {
            continue;
        };
        if let Some(rect) = parse_xrandr_geometry(geom) {
            results.push(RawMonitorInput {
                id: name.to_string(),
                name: name.to_string(),
                is_primary,
                scale_factor: 1.0,
                physical_bounds: rect.clone(),
                physical_work_area: rect,
            });
        }
    }
    results
}

#[cfg(any(target_os = "linux", test))]
fn parse_xrandr_geometry(token: &str) -> Option<DisplayRect> {
    let (dims, offsets) = token.split_once('+')?;
    let (w_str, h_str) = dims.split_once('x')?;
    let (x_str, y_str) = offsets.split_once('+')?;
    let width = w_str.parse::<u32>().ok()?;
    let height = h_str.parse::<u32>().ok()?;
    let x = x_str.parse::<i32>().ok()?;
    let y = y_str.parse::<i32>().ok()?;
    Some(DisplayRect {
        x,
        y,
        width: width.max(1),
        height: height.max(1),
    })
}

#[cfg(any(target_os = "macos", test))]
#[allow(dead_code)]
fn parse_macos_displays_json(raw: &str) -> Vec<RawMonitorInput> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(raw) else {
        return Vec::new();
    };
    let Some(gpus) = val.get("SPDisplaysDataType").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    let mut results = Vec::new();
    let mut offset_x = 0_i32;
    for gpu in gpus {
        let Some(ndrvs) = gpu.get("spdisplays_ndrvs").and_then(|v| v.as_array()) else {
            continue;
        };
        for drv in ndrvs {
            let name = drv
                .get("_name")
                .and_then(|v| v.as_str())
                .unwrap_or("Display")
                .to_string();
            let is_primary = drv
                .get("spdisplays_main")
                .and_then(|v| v.as_str())
                .is_some_and(|s| s == "spdisplays_yes");
            let res_str = drv
                .get("_spdisplays_resolution")
                .or_else(|| drv.get("spdisplays_resolution"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let nums: Vec<u32> = res_str
                .split(|c: char| !c.is_ascii_digit())
                .filter(|s| !s.is_empty())
                .filter_map(|s| s.parse::<u32>().ok())
                .collect();
            if nums.len() >= 2 {
                let phys_w = nums[0].max(1);
                let phys_h = nums[1].max(1);
                let is_retina = res_str.to_ascii_lowercase().contains("retina")
                    || drv
                        .get("spdisplays_retina")
                        .and_then(|v| v.as_str())
                        .is_some_and(|s| s == "spdisplays_yes");
                let scale = if is_retina { 2.0 } else { 1.0 };
                let rect = DisplayRect {
                    x: offset_x,
                    y: 0,
                    width: phys_w,
                    height: phys_h,
                };
                offset_x += (f64::from(phys_w) / scale).round() as i32;
                results.push(RawMonitorInput {
                    id: format!("{}-{}", name, results.len()),
                    name,
                    is_primary,
                    scale_factor: scale,
                    physical_bounds: rect.clone(),
                    physical_work_area: rect,
                });
            }
        }
    }
    results
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_finalize_monitors_places_primary_first_and_preserves_negative_left_monitor() {
        let finalized = finalize_monitors(vec![
            RawMonitorInput {
                id: r"\\.\DISPLAY2".to_string(),
                name: "DISPLAY2".to_string(),
                is_primary: false,
                scale_factor: 1.0,
                physical_bounds: DisplayRect {
                    x: -1920,
                    y: 0,
                    width: 1920,
                    height: 1080,
                },
                physical_work_area: DisplayRect {
                    x: -1920,
                    y: 0,
                    width: 1920,
                    height: 1040,
                },
            },
            RawMonitorInput {
                id: r"\\.\DISPLAY1".to_string(),
                name: "DISPLAY1".to_string(),
                is_primary: true,
                scale_factor: 1.25,
                physical_bounds: DisplayRect {
                    x: 0,
                    y: 0,
                    width: 2560,
                    height: 1440,
                },
                physical_work_area: DisplayRect {
                    x: 0,
                    y: 0,
                    width: 2560,
                    height: 1380,
                },
            },
        ]);

        assert_eq!(finalized.len(), 2);
        assert_eq!(finalized[0].index, 0);
        assert!(finalized[0].is_primary);
        assert_eq!(finalized[0].bounds.width, 2048);
        assert_eq!(finalized[0].work_area.height, 1104);

        assert_eq!(finalized[1].index, 1);
        assert_eq!(finalized[1].work_area.x, -1920);
        assert_eq!(finalized[1].work_area.height, 1040);
    }

    #[test]
    fn test_parse_xrandr_output_extracts_multiple_displays() {
        let sample = "\
Screen 0: minimum 8 x 8, current 4480 x 1440, maximum 32767 x 32767
DP-1 connected primary 1920x1080+0+180 (normal left inverted right x axis y axis) 527mm x 296mm
   1920x1080     60.00*+
HDMI-1 connected 2560x1440+1920+0 (normal left inverted right x axis y axis) 597mm x 336mm
   2560x1440     59.95*+
VGA-1 disconnected (normal left inverted right x axis y axis)
";
        let parsed = parse_xrandr_output(sample);
        assert_eq!(parsed.len(), 2);
        assert!(parsed[0].is_primary);
        assert_eq!(parsed[0].physical_bounds.y, 180);
        assert_eq!(parsed[1].id, "HDMI-1");
        assert_eq!(parsed[1].physical_bounds.x, 1920);
        assert_eq!(parsed[1].physical_bounds.width, 2560);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn test_windows_monitor_enumeration_runs_cleanly() {
        let monitors = collect_connected_monitors();
        // On headless/CI Windows runners without interactive desktop, empty or >=1 is acceptable; never panic.
        for (idx, m) in monitors.iter().enumerate() {
            assert_eq!(m.index as usize, idx);
            assert!(m.work_area.width > 0);
            assert!(m.work_area.height > 0);
        }
    }
}
