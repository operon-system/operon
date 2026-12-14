use crate::core::models::settings::GridSettings;
use crate::core::system::monitors::{DisplayMonitorInfo, DisplayRect};
use browser::{browser_registry, connected_browsers};
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use tokio::sync::Mutex;

#[derive(Default)]
pub struct GridSlotAllocator {
    slots: HashMap<String, u32>,
}

impl GridSlotAllocator {
    pub fn allocate_for_live_ids(
        &mut self,
        browser_id: &str,
        grid: &GridSettings,
        live_ids: &HashSet<String>,
    ) -> u32 {
        self.slots
            .retain(|id, _| live_ids.contains(id) || id == browser_id);
        if let Some(&existing) = self.slots.get(browser_id) {
            return existing;
        }
        let used: HashSet<u32> = self.slots.values().copied().collect();
        let slot = if grid.behavior.auto_recycle_slots {
            (0u32..)
                .find(|candidate| !used.contains(candidate))
                .unwrap_or(0)
        } else {
            used.iter()
                .copied()
                .max()
                .map_or(0, |m| m.saturating_add(1))
        };
        self.slots.insert(browser_id.to_string(), slot);
        slot
    }

    pub fn release(&mut self, browser_id: &str) {
        self.slots.remove(browser_id);
    }

    /// Computes non-overlapping CDP teleport targets for all ordered live session IDs.
    pub fn build_live_teleport_plan(
        &mut self,
        grid: &GridSettings,
        live_sessions: &[(String, String)],
    ) -> Vec<(String, String, i32, i32, u32, u32)> {
        let live_set: HashSet<String> = live_sessions.iter().map(|(id, _)| id.clone()).collect();
        self.slots.retain(|id, _| live_set.contains(id));

        let total = live_sessions.len().max(1);
        let mut plan = Vec::with_capacity(live_sessions.len());
        let mut ordered = live_sessions.to_vec();
        ordered.sort_by_key(|(id, _)| self.slots.get(id).copied().unwrap_or(u32::MAX));

        for (dense_idx, (id, ws_url)) in ordered.into_iter().enumerate() {
            let slot_idx = dense_idx as u32;
            self.slots.insert(id.clone(), slot_idx);
            let (left, top, width, height) = grid.calculate_slot_bounds_for_count(slot_idx, total);
            plan.push((id, ws_url, left, top, width, height));
        }
        plan
    }
}

fn global_grid_slots() -> &'static Mutex<GridSlotAllocator> {
    static SLOTS: OnceLock<Mutex<GridSlotAllocator>> = OnceLock::new();
    SLOTS.get_or_init(|| Mutex::new(GridSlotAllocator::default()))
}

pub struct GridSlotGuard {
    browser_id: String,
    armed: bool,
}

impl GridSlotGuard {
    pub fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for GridSlotGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        if let Ok(mut guard) = global_grid_slots().try_lock() {
            guard.release(&self.browser_id);
        }
    }
}

pub async fn reserve_grid_slot(
    browser_id: &str,
    grid: &GridSettings,
) -> (GridSlotGuard, u32, usize) {
    let mut live_ids: HashSet<String> = browser_registry().read().await.keys().cloned().collect();
    for id in connected_browsers().read().await.iter() {
        live_ids.insert(id.clone());
    }
    let active_after = if live_ids.contains(browser_id) {
        live_ids.len().max(1)
    } else {
        live_ids.len() + 1
    };
    let slot = {
        let mut allocator = global_grid_slots().lock().await;
        allocator.allocate_for_live_ids(browser_id, grid, &live_ids)
    };
    (
        GridSlotGuard {
            browser_id: browser_id.to_string(),
            armed: true,
        },
        slot,
        active_after,
    )
}

pub async fn release_grid_slot(browser_id: &str) {
    let mut allocator = global_grid_slots().lock().await;
    allocator.release(browser_id);
}

#[cfg(test)]
pub async fn allocated_grid_slot(browser_id: &str) -> Option<u32> {
    let allocator = global_grid_slots().lock().await;
    allocator.slots.get(browser_id).copied()
}

pub fn adjust_slot_bounds_for_cdp(
    bounds: (i32, i32, u32, u32),
    monitor_origin: (i32, i32),
    monitor_os_scale: f64,
    forced_dpr: Option<f64>,
) -> (i32, i32, u32, u32) {
    let Some(dpr) = forced_dpr.filter(|v| v.is_finite() && *v > 0.1) else {
        return bounds;
    };
    let os_scale = if monitor_os_scale.is_finite() && monitor_os_scale > 0.1 {
        monitor_os_scale
    } else {
        1.0
    };
    let ratio = os_scale / dpr;
    if (ratio - 1.0).abs() < 0.001 {
        return bounds;
    }
    let (mx, my) = monitor_origin;
    (
        mx + (f64::from(bounds.0 - mx) * ratio).round() as i32,
        my + (f64::from(bounds.1 - my) * ratio).round() as i32,
        ((f64::from(bounds.2) * ratio).round() as u32).max(1),
        ((f64::from(bounds.3) * ratio).round() as u32).max(1),
    )
}

fn rect_intersection_area(bounds: (i32, i32, u32, u32), rect: &DisplayRect) -> u64 {
    let x1 = i64::from(bounds.0).max(i64::from(rect.x));
    let y1 = i64::from(bounds.1).max(i64::from(rect.y));
    let x2 =
        (i64::from(bounds.0) + i64::from(bounds.2)).min(i64::from(rect.x) + i64::from(rect.width));
    let y2 =
        (i64::from(bounds.1) + i64::from(bounds.3)).min(i64::from(rect.y) + i64::from(rect.height));
    if x2 <= x1 || y2 <= y1 {
        0
    } else {
        ((x2 - x1) as u64).saturating_mul((y2 - y1) as u64)
    }
}

fn find_monitor_for_bounds(
    monitors: &[DisplayMonitorInfo],
    bounds: (i32, i32, u32, u32),
    preferred_index: u32,
) -> Option<&DisplayMonitorInfo> {
    monitors
        .iter()
        .filter_map(|m| {
            let area = rect_intersection_area(bounds, &m.bounds);
            (area > 0).then_some((area, m))
        })
        .max_by_key(|(area, _)| *area)
        .map(|(_, m)| m)
        .or_else(|| monitors.iter().find(|m| m.index == preferred_index))
        .or_else(|| monitors.iter().find(|m| m.is_primary))
        .or_else(|| monitors.first())
}

fn clamp_bounds_to_rect(
    bounds: (i32, i32, u32, u32),
    container: &DisplayRect,
) -> (i32, i32, u32, u32) {
    let max_w = container.width.max(1);
    let max_h = container.height.max(1);
    let w = bounds.2.max(1).min(max_w);
    let h = bounds.3.max(1).min(max_h);
    let max_x = container.x.saturating_add(max_w.saturating_sub(w) as i32);
    let max_y = container.y.saturating_add(max_h.saturating_sub(h) as i32);
    let x = bounds.0.clamp(container.x, max_x.max(container.x));
    let y = bounds.1.clamp(container.y, max_y.max(container.y));
    (x, y, w, h)
}

/// Keeps a grid cell inside connected monitors (relocates stale DB regions and clips L-shaped gaps).
pub fn clamp_slot_bounds_to_monitors(
    bounds: (i32, i32, u32, u32),
    monitors: &[DisplayMonitorInfo],
    preferred_monitor_index: u32,
) -> (i32, i32, u32, u32) {
    if monitors.is_empty() {
        return bounds;
    }

    let touched: Vec<&DisplayMonitorInfo> = monitors
        .iter()
        .filter(|m| rect_intersection_area(bounds, &m.bounds) > 0)
        .collect();

    if touched.is_empty() {
        let fallback = find_monitor_for_bounds(monitors, bounds, preferred_monitor_index)
            .expect("non-empty monitors guarantees fallback");
        return clamp_bounds_to_rect(bounds, &fallback.work_area);
    }

    if touched.len() == 1 {
        return clamp_bounds_to_rect(bounds, &touched[0].work_area);
    }

    // Legitimate multi-monitor spanning cell: fit horizontally across union and vertically inside shared band.
    let min_x = touched.iter().map(|m| m.work_area.x).min().unwrap_or(0);
    let max_right = touched
        .iter()
        .map(|m| m.work_area.x.saturating_add(m.work_area.width as i32))
        .max()
        .unwrap_or(min_x);
    let shared_top = touched.iter().map(|m| m.work_area.y).max().unwrap_or(0);
    let shared_bottom = touched
        .iter()
        .map(|m| m.work_area.y.saturating_add(m.work_area.height as i32))
        .min()
        .unwrap_or(shared_top);

    if shared_bottom > shared_top && max_right > min_x {
        let band = DisplayRect {
            x: min_x,
            y: shared_top,
            width: (max_right - min_x) as u32,
            height: (shared_bottom - shared_top) as u32,
        };
        return clamp_bounds_to_rect(bounds, &band);
    }

    let primary = find_monitor_for_bounds(monitors, bounds, preferred_monitor_index)
        .expect("non-empty monitors guarantees primary");
    clamp_bounds_to_rect(bounds, &primary.work_area)
}

pub fn resolve_slot_cdp_bounds(
    raw_bounds: (i32, i32, u32, u32),
    monitors: &[DisplayMonitorInfo],
    preferred_monitor_index: u32,
    fallback_origin: (i32, i32),
    forced_dpr: Option<f64>,
) -> ((i32, i32, u32, u32), f64) {
    let clamped = clamp_slot_bounds_to_monitors(raw_bounds, monitors, preferred_monitor_index);
    let (monitor_origin, os_scale) =
        find_monitor_for_bounds(monitors, clamped, preferred_monitor_index)
            .map(|m| ((m.bounds.x, m.bounds.y), m.scale_factor))
            .unwrap_or((fallback_origin, 1.0));
    let adjusted = adjust_slot_bounds_for_cdp(clamped, monitor_origin, os_scale, forced_dpr);
    (adjusted, os_scale)
}

/// Reconciles `grid.display` into live connected `work_area`s before subdividing into cells
/// (handles Windows 11 top/left/right/bottom/auto-hide taskbar shifts or disconnected displays).
pub fn clamp_grid_display_to_monitors(
    grid: &GridSettings,
    monitors: &[DisplayMonitorInfo],
) -> GridSettings {
    if monitors.is_empty() {
        return grid.clone();
    }
    let mut effective = grid.clone();
    let (ox, oy, sw, sh) = clamp_slot_bounds_to_monitors(
        (
            grid.display.offset_x,
            grid.display.offset_y,
            grid.display.screen_width.max(1),
            grid.display.screen_height.max(1),
        ),
        monitors,
        grid.display.monitor_index,
    );
    effective.display.offset_x = ox;
    effective.display.offset_y = oy;
    effective.display.screen_width = sw;
    effective.display.screen_height = sh;
    effective
}

pub fn apply_grid_launch_args_with_monitors(
    args: &mut Vec<String>,
    grid: &GridSettings,
    slot_index: u32,
    active_count: usize,
    monitors: &[DisplayMonitorInfo],
) -> (i32, i32, u32, u32) {
    let effective_grid = clamp_grid_display_to_monitors(grid, monitors);
    if (effective_grid.behavior.scale_factor - 1.0).abs() > f64::EPSILON
        && !args
            .iter()
            .any(|a| a.starts_with("--force-device-scale-factor="))
    {
        args.push(format!(
            "--force-device-scale-factor={:.2}",
            effective_grid.behavior.scale_factor
        ));
    }
    let forced_dpr = browser::extract_forced_device_scale_factor(args);
    let raw_bounds = effective_grid.calculate_slot_bounds_for_count(slot_index, active_count);
    let ((pos_x, pos_y, slot_w, slot_h), _) = resolve_slot_cdp_bounds(
        raw_bounds,
        monitors,
        effective_grid.display.monitor_index,
        (
            effective_grid.display.offset_x,
            effective_grid.display.offset_y,
        ),
        forced_dpr,
    );
    args.retain(|a| !a.starts_with("--window-position=") && !a.starts_with("--window-size="));
    args.push(format!("--window-position={pos_x},{pos_y}"));
    args.push(format!("--window-size={slot_w},{slot_h}"));
    (pos_x, pos_y, slot_w, slot_h)
}

pub fn apply_grid_launch_args_for_count(
    args: &mut Vec<String>,
    grid: &GridSettings,
    slot_index: u32,
    active_count: usize,
) -> (i32, i32, u32, u32) {
    let monitors = crate::core::system::monitors::collect_connected_monitors();
    apply_grid_launch_args_with_monitors(args, grid, slot_index, active_count, &monitors)
}

pub async fn apply_grid_launch_args_for_count_async(
    args: &mut Vec<String>,
    grid: &GridSettings,
    slot_index: u32,
    active_count: usize,
) -> (i32, i32, u32, u32) {
    let monitors = crate::core::system::monitors::collect_connected_monitors_async().await;
    apply_grid_launch_args_with_monitors(args, grid, slot_index, active_count, &monitors)
}

pub fn apply_grid_launch_args(
    args: &mut Vec<String>,
    grid: &GridSettings,
    slot_index: u32,
) -> (i32, i32, u32, u32) {
    apply_grid_launch_args_for_count(
        args,
        grid,
        slot_index,
        (grid.matrix.columns.max(1) * grid.matrix.rows.max(1)) as usize,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TeleportGridOutcome {
    pub tiled: usize,
    pub failed: usize,
    pub skipped_no_cdp: usize,
    pub dimensions: (u32, u32),
}

pub fn partition_cdp_sessions<'a>(
    all_sessions: impl IntoIterator<Item = (&'a String, &'a String)>,
) -> (Vec<(String, String)>, usize) {
    let mut cdp_sessions = Vec::new();
    let mut skipped_no_cdp = 0usize;
    for (id, ws_url) in all_sessions {
        let trimmed = ws_url.trim();
        if trimmed.is_empty() || trimmed.starts_with("zero-port") {
            skipped_no_cdp += 1;
        } else {
            cdp_sessions.push((id.clone(), trimmed.to_string()));
        }
    }
    (cdp_sessions, skipped_no_cdp)
}

async fn collect_live_cdp_sessions(
    filter_ids: Option<&HashSet<String>>,
) -> (
    Vec<(String, String)>,
    usize,
    HashMap<String, (u32, Option<f64>)>,
) {
    let guard = browser::browser_sessions().read().await;
    let filtered_iter = guard
        .iter()
        .filter(|(id, _)| filter_ids.is_none_or(|allowed| allowed.contains(*id)));
    let (cdp, skipped) = partition_cdp_sessions(filtered_iter.map(|(id, s)| (id, &s.ws_url)));
    let meta: HashMap<String, (u32, Option<f64>)> = guard
        .iter()
        .filter(|(id, _)| filter_ids.is_none_or(|allowed| allowed.contains(*id)))
        .map(|(id, s)| (id.clone(), (s.pid, s.window_scale_factor)))
        .collect();
    (cdp, skipped, meta)
}

/// Computes non-overlapping CDP bounds for all running sessions and teleports them concurrently.
pub async fn teleport_live_grid_windows(grid: &GridSettings) -> TeleportGridOutcome {
    teleport_live_grid_windows_filtered(grid, None).await
}

/// Computes non-overlapping CDP bounds for matching running sessions (or all if `filter_ids` is `None`).
pub async fn teleport_live_grid_windows_filtered(
    grid: &GridSettings,
    filter_ids: Option<&HashSet<String>>,
) -> TeleportGridOutcome {
    let (sessions, skipped_no_cdp, session_meta) = collect_live_cdp_sessions(filter_ids).await;
    if sessions.is_empty() {
        return TeleportGridOutcome {
            tiled: 0,
            failed: 0,
            skipped_no_cdp,
            dimensions: grid.calculate_grid_dimensions(0),
        };
    }

    let monitors = crate::core::system::monitors::collect_connected_monitors_async().await;
    let effective_grid = clamp_grid_display_to_monitors(grid, &monitors);
    let dims = effective_grid.calculate_grid_dimensions(sessions.len());
    let plan = {
        let mut allocator = global_grid_slots().lock().await;
        allocator.build_live_teleport_plan(&effective_grid, &sessions)
    };
    let fallback_origin = (
        effective_grid.display.offset_x,
        effective_grid.display.offset_y,
    );
    let targets: Vec<browser::WindowTeleportTarget> = plan
        .into_iter()
        .map(|(id, ws_url, x, y, w, h)| {
            let (pid_opt, forced_dpr) = match session_meta.get(&id) {
                Some(&(pid, scale)) => (Some(pid), scale),
                None => (None, None),
            };
            let ((ax, ay, aw, ah), slot_os_scale) = resolve_slot_cdp_bounds(
                (x, y, w, h),
                &monitors,
                effective_grid.display.monitor_index,
                fallback_origin,
                forced_dpr,
            );
            browser::WindowTeleportTarget {
                ws_url,
                left: ax,
                top: ay,
                width: aw,
                height: ah,
                pid: pid_opt,
                cdp_scale_override: forced_dpr.or(Some(slot_os_scale)),
            }
        })
        .collect();
    let results = browser::teleport_browser_windows_targets(targets).await;
    for (ws_url, res) in &results {
        if let Err(err) = res {
            tracing::warn!(
                "[GridTeleport] Failed to tile session ({}): {}",
                ws_url,
                err
            );
        }
    }
    let tiled = results.iter().filter(|(_, r)| r.is_ok()).count();
    let failed = results.len().saturating_sub(tiled);
    TeleportGridOutcome {
        tiled,
        failed,
        skipped_no_cdp,
        dimensions: dims,
    }
}

/// Minimizes matching running CDP browser windows (or all if `filter_ids` is `None`).
pub async fn minimize_live_grid_windows(
    filter_ids: Option<&HashSet<String>>,
) -> TeleportGridOutcome {
    let (sessions, skipped_no_cdp, _) = collect_live_cdp_sessions(filter_ids).await;
    if sessions.is_empty() {
        return TeleportGridOutcome {
            tiled: 0,
            failed: 0,
            skipped_no_cdp,
            dimensions: (0, 0),
        };
    }

    let mut join_set = tokio::task::JoinSet::new();
    for (_id, ws_url) in sessions {
        join_set.spawn(async move { browser::minimize_browser_window(&ws_url).await });
    }
    let mut tiled = 0usize;
    let mut failed = 0usize;
    while let Some(joined) = join_set.join_next().await {
        match joined {
            Ok(Ok(())) => tiled += 1,
            _ => failed += 1,
        }
    }

    TeleportGridOutcome {
        tiled,
        failed,
        skipped_no_cdp,
        dimensions: (0, 0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grid_slot_allocator_assigns_distinct_slots_and_reuses_closed_slots() {
        let grid = GridSettings::default();
        let mut allocator = GridSlotAllocator::default();
        let mut live = HashSet::new();

        let s0 = allocator.allocate_for_live_ids("prf_1", &grid, &live);
        assert_eq!(s0, 0);
        live.insert("prf_1".to_string());

        let s1 = allocator.allocate_for_live_ids("prf_2", &grid, &live);
        assert_eq!(s1, 1);
        live.insert("prf_2".to_string());

        let s2 = allocator.allocate_for_live_ids("prf_3", &grid, &live);
        assert_eq!(s2, 2);
        live.insert("prf_3".to_string());

        live.remove("prf_2");
        let s3 = allocator.allocate_for_live_ids("prf_4", &grid, &live);
        assert_eq!(s3, 1);

        let mut args = Vec::new();
        assert_eq!(grid.display.margin, 0);
        let (x, y, w, h) = apply_grid_launch_args_with_monitors(&mut args, &grid, s3, 6, &[]);
        assert_eq!(x, 640);
        assert_eq!(y, 0);
        assert_eq!((w, h), (640, 540));
        assert!(args.contains(&format!("--window-position={x},{y}")));
        assert!(args.contains(&format!("--window-size={w},{h}")));

        let mut no_recycle = GridSettings::default();
        no_recycle.behavior.auto_recycle_slots = false;
        let mut monotonic_alloc = GridSlotAllocator::default();
        let mut monotonic_live = HashSet::new();
        assert_eq!(
            monotonic_alloc.allocate_for_live_ids("p1", &no_recycle, &monotonic_live),
            0
        );
        monotonic_live.insert("p1".to_string());
        assert_eq!(
            monotonic_alloc.allocate_for_live_ids("p2", &no_recycle, &monotonic_live),
            1
        );
        monotonic_live.insert("p2".to_string());
        monotonic_live.remove("p1");
        assert_eq!(
            monotonic_alloc.allocate_for_live_ids("p3", &no_recycle, &monotonic_live),
            2
        );
    }

    #[test]
    fn partition_cdp_sessions_tracks_non_cdp_sessions() {
        let mut sessions = HashMap::new();
        sessions.insert(
            "prf_cdp".to_string(),
            "ws://127.0.0.1:9222/devtools/browser/abc".to_string(),
        );
        sessions.insert("prf_ext".to_string(), "zero-port".to_string());
        sessions.insert("prf_blank".to_string(), "   ".to_string());

        let (cdp, skipped) = partition_cdp_sessions(&sessions);
        assert_eq!(cdp.len(), 1);
        assert_eq!(cdp[0].0, "prf_cdp");
        assert_eq!(skipped, 2);
    }

    #[test]
    fn adjust_slot_bounds_for_cdp_preserves_monitor_origin_and_compensates_scale() {
        assert_eq!(
            adjust_slot_bounds_for_cdp((1928, 23, 948, 504), (1920, 0), 1.0, Some(2.0)),
            (1924, 12, 474, 252)
        );
        assert_eq!(
            adjust_slot_bounds_for_cdp((1024, 0, 1016, 1104), (0, 0), 1.25, Some(1.0)),
            (1280, 0, 1270, 1380)
        );
        assert_eq!(
            adjust_slot_bounds_for_cdp((1928, 23, 948, 504), (1920, 0), 1.25, None),
            (1928, 23, 948, 504)
        );
    }

    #[test]
    fn resolve_slot_cdp_bounds_isolates_per_monitor_dpi_and_clamps_stale_regions() {
        let monitors = vec![
            DisplayMonitorInfo {
                index: 0,
                id: "PRIMARY".to_string(),
                name: "PRIMARY".to_string(),
                is_primary: true,
                scale_factor: 1.25,
                bounds: DisplayRect {
                    x: 0,
                    y: 0,
                    width: 1536,
                    height: 864,
                },
                work_area: DisplayRect {
                    x: 0,
                    y: 0,
                    width: 1536,
                    height: 824,
                },
                physical_bounds: DisplayRect {
                    x: 0,
                    y: 0,
                    width: 1920,
                    height: 1080,
                },
                physical_work_area: DisplayRect {
                    x: 0,
                    y: 0,
                    width: 1920,
                    height: 1030,
                },
            },
            DisplayMonitorInfo {
                index: 1,
                id: "LEFT_SHORTER".to_string(),
                name: "LEFT_SHORTER".to_string(),
                is_primary: false,
                scale_factor: 1.0,
                bounds: DisplayRect {
                    x: -1280,
                    y: 0,
                    width: 1280,
                    height: 720,
                },
                work_area: DisplayRect {
                    x: -1280,
                    y: 0,
                    width: 1280,
                    height: 680,
                },
                physical_bounds: DisplayRect {
                    x: -1280,
                    y: 0,
                    width: 1280,
                    height: 720,
                },
                physical_work_area: DisplayRect {
                    x: -1280,
                    y: 0,
                    width: 1280,
                    height: 680,
                },
            },
        ];

        let ((x, y, w, h), os_scale) =
            resolve_slot_cdp_bounds((-1280, 400, 640, 400), &monitors, 0, (0, 0), Some(1.0));
        assert_eq!(os_scale, 1.0);
        assert_eq!((x, y, w, h), (-1280, 280, 640, 400));

        let ((rx, ry, rw, rh), _) =
            resolve_slot_cdp_bounds((3000, 50, 900, 500), &monitors, 0, (0, 0), None);
        assert!(rx >= 0 && rx + rw as i32 <= 1536);
        assert!(ry >= 0 && ry + rh as i32 <= 824);

        let ((sx, sy, sw, sh), _) =
            resolve_slot_cdp_bounds((-640, 0, 1280, 800), &monitors, 0, (0, 0), None);
        assert_eq!((sx, sy, sw, sh), (-640, 0, 1280, 680));
    }

    #[test]
    fn clamp_grid_display_reconciles_top_docked_taskbar_work_area_before_tiling() {
        let top_taskbar_monitor = vec![DisplayMonitorInfo {
            index: 0,
            id: "DISPLAY1".to_string(),
            name: "DISPLAY1".to_string(),
            is_primary: true,
            scale_factor: 1.0,
            bounds: DisplayRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            work_area: DisplayRect {
                x: 0,
                y: 48,
                width: 1920,
                height: 1032,
            },
            physical_bounds: DisplayRect {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
            },
            physical_work_area: DisplayRect {
                x: 0,
                y: 48,
                width: 1920,
                height: 1032,
            },
        }];

        let mut stale_grid = GridSettings {
            mode: "fixed".to_string(),
            ..Default::default()
        };
        stale_grid.matrix.columns = 3;
        stale_grid.matrix.rows = 3;
        stale_grid.display.offset_x = 0;
        stale_grid.display.offset_y = 0;
        stale_grid.display.screen_width = 1920;
        stale_grid.display.screen_height = 1032;

        let adjusted = clamp_grid_display_to_monitors(&stale_grid, &top_taskbar_monitor);
        assert_eq!(adjusted.display.offset_y, 48);
        assert_eq!(adjusted.display.screen_height, 1032);
        assert_eq!(adjusted.calculate_slot_bounds(0), (0, 48, 640, 344));
        assert_eq!(adjusted.calculate_slot_bounds(3), (0, 392, 640, 344));
        assert_eq!(adjusted.calculate_slot_bounds(6), (0, 736, 640, 344));
    }
}
