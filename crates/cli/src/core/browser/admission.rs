use crate::core::error::ApiError;
use crate::core::models::settings::{BrowsersSettings, GridSettings};
use crate::core::system::monitors::{DisplayMonitorInfo, DisplayRect};
use browser::{browser_registry, connected_browsers};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

pub struct AdmissionState {
    queue_gate: Mutex<()>,
    last_launch: Mutex<Option<Instant>>,
    pending_launches: Arc<AtomicU32>,
    sys: Mutex<sysinfo::System>,
}

impl AdmissionState {
    pub fn new() -> Self {
        let mut sys = sysinfo::System::new();
        sys.refresh_memory();
        sys.refresh_cpu_all();
        Self {
            queue_gate: Mutex::new(()),
            last_launch: Mutex::new(None),
            pending_launches: Arc::new(AtomicU32::new(0)),
            sys: Mutex::new(sys),
        }
    }

    pub fn pending_count(&self) -> u32 {
        self.pending_launches.load(Ordering::SeqCst)
    }

    async fn sample_host_metrics(&self, wait_min_interval: bool) -> (usize, u64, u64, f32) {
        if wait_min_interval {
            tokio::time::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL).await;
        }
        let mut sys = self.sys.lock().await;
        sys.refresh_memory();
        sys.refresh_cpu_all();
        let host_threads = sys.cpus().len().max(1);
        let total_mem = sys.total_memory();
        let available_mb = sys.available_memory() / (1024 * 1024);
        let cpu_percent = sys.global_cpu_usage();
        (host_threads, total_mem, available_mb, cpu_percent)
    }

    pub async fn reserve_slot_with_metrics(
        &self,
        settings: &BrowsersSettings,
        registered_sessions: u32,
        host_threads: usize,
        total_mem: u64,
        available_mb: u64,
        cpu_percent: f32,
    ) -> Result<LaunchSlotGuard, ApiError> {
        let mut last_launch = self.last_launch.lock().await;
        let max_sessions = settings
            .resources
            .effective_max_sessions(host_threads, total_mem);
        let active_sessions = registered_sessions.saturating_add(self.pending_count());

        evaluate_hardware_limits(
            active_sessions,
            max_sessions,
            available_mb,
            settings.resources.min_free_memory_mb,
            cpu_percent,
            settings.resources.max_cpu_percent,
        )
        .map_err(ApiError::TooManyRequests)?;

        let stagger_ms = settings.resources.launch_stagger_ms.min(10_000);
        if stagger_ms > 0
            && let Some(prev) = *last_launch
        {
            let min_gap = Duration::from_millis(u64::from(stagger_ms));
            let elapsed = prev.elapsed();
            if elapsed < min_gap {
                tokio::time::sleep(min_gap - elapsed).await;
            }
        }

        self.pending_launches.fetch_add(1, Ordering::SeqCst);
        *last_launch = Some(Instant::now());
        Ok(LaunchSlotGuard {
            pending: Arc::clone(&self.pending_launches),
        })
    }
}

impl Default for AdmissionState {
    fn default() -> Self {
        Self::new()
    }
}

/// Decrements the in-flight launch reservation when the launch finishes or fails.
pub struct LaunchSlotGuard {
    pending: Arc<AtomicU32>,
}

impl Drop for LaunchSlotGuard {
    fn drop(&mut self) {
        self.pending.fetch_sub(1, Ordering::SeqCst);
    }
}

fn global_admission() -> &'static AdmissionState {
    static ADMISSION: OnceLock<AdmissionState> = OnceLock::new();
    ADMISSION.get_or_init(AdmissionState::new)
}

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

/// Computes non-overlapping CDP bounds for all running sessions and teleports them concurrently.
pub async fn teleport_live_grid_windows(grid: &GridSettings) -> TeleportGridOutcome {
    let (sessions, skipped_no_cdp, session_meta) = {
        let guard = browser::browser_sessions().read().await;
        let (cdp, skipped) = partition_cdp_sessions(guard.iter().map(|(id, s)| (id, &s.ws_url)));
        let meta: HashMap<String, (u32, Option<f64>)> = guard
            .iter()
            .map(|(id, s)| (id.clone(), (s.pid, s.window_scale_factor)))
            .collect();
        (cdp, skipped, meta)
    };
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

/// Evaluates session count, free RAM, and CPU utilization limits before spawning Chromium.
pub fn evaluate_hardware_limits(
    active_sessions: u32,
    max_sessions: u32,
    available_memory_mb: u64,
    min_free_memory_mb: u32,
    cpu_percent: f32,
    max_cpu_percent: u8,
) -> Result<(), String> {
    if max_sessions > 0 && active_sessions >= max_sessions {
        return Err(format!(
            "Max concurrent browser sessions reached ({}/{} active). Stop an idle session or raise resources.maxConcurrentSessions.",
            active_sessions, max_sessions
        ));
    }

    if min_free_memory_mb > 0 {
        // Reserve 350 MB startup headroom above the configured RAM floor to avoid OS OOM freezes.
        let required_mb = u64::from(min_free_memory_mb) + 350;
        if available_memory_mb < required_mb {
            return Err(format!(
                "Host free RAM is too low ({} MB available, {} MB required with 350 MB startup headroom).",
                available_memory_mb, required_mb
            ));
        }
    }

    if max_cpu_percent > 0 && cpu_percent >= f32::from(max_cpu_percent) {
        return Err(format!(
            "Host CPU load is {:.0}% (guard threshold {}%). Wait briefly before starting another session.",
            cpu_percent, max_cpu_percent
        ));
    }

    Ok(())
}

/// Atomically enforces session cap, RAM/CPU guardrails, and sequential FIFO launch stagger queue.
/// Caller must hold the returned `LaunchSlotGuard` across `BrowserManager::launch()`.
pub async fn check_and_reserve_launch_slot(
    settings: &BrowsersSettings,
) -> Result<LaunchSlotGuard, ApiError> {
    let admission = global_admission();
    let _queue_guard = admission.queue_gate.lock().await;

    // Respect launch stagger before sampling CPU/RAM so queued starts settle naturally.
    let stagger_ms = settings.resources.launch_stagger_ms.min(10_000);
    if stagger_ms > 0 {
        let wait_for = {
            let last = admission.last_launch.lock().await;
            last.and_then(|prev| {
                Duration::from_millis(u64::from(stagger_ms)).checked_sub(prev.elapsed())
            })
        };
        if let Some(remaining) = wait_for {
            tokio::time::sleep(remaining).await;
        }
    }

    // Retry briefly in queue when transient launch CPU spikes exceed max_cpu_percent.
    const MAX_CPU_QUEUE_WAIT_ATTEMPTS: usize = 6;
    let retry_sleep = Duration::from_millis(u64::from(stagger_ms).clamp(500, 1_500));

    for attempt in 0..=MAX_CPU_QUEUE_WAIT_ATTEMPTS {
        let active_sessions = browser_registry().read().await.len() as u32;
        let (host_threads, total_mem, available_mb, first_cpu) =
            admission.sample_host_metrics(false).await;

        let effective_cpu = if settings.resources.max_cpu_percent > 0
            && first_cpu >= f32::from(settings.resources.max_cpu_percent)
        {
            // Discard stale baseline and read a fresh CPU window over MINIMUM_CPU_UPDATE_INTERVAL.
            let (_, _, _, fresh_cpu) = admission.sample_host_metrics(true).await;
            fresh_cpu
        } else {
            first_cpu
        };

        match admission
            .reserve_slot_with_metrics(
                settings,
                active_sessions,
                host_threads,
                total_mem,
                available_mb,
                effective_cpu,
            )
            .await
        {
            Ok(guard) => return Ok(guard),
            Err(ApiError::TooManyRequests(msg))
                if attempt < MAX_CPU_QUEUE_WAIT_ATTEMPTS && msg.contains("CPU load") =>
            {
                tokio::time::sleep(retry_sleep).await;
            }
            Err(err) => return Err(err),
        }
    }

    unreachable!("loop returns before exhausting MAX_CPU_QUEUE_WAIT_ATTEMPTS")
}

/// Builds Chromium CLI flags from `BrowsersSettings` engine, resource, optimization, and network fields.
pub fn build_engine_args_for_host(
    settings: &BrowsersSettings,
    host_logical_threads: usize,
    is_linux: bool,
    headless: bool,
    has_proxy: bool,
) -> Vec<String> {
    let mut args = Vec::new();

    let renderer_limit = settings
        .resources
        .effective_cpu_threads(host_logical_threads);
    args.push(format!("--renderer-process-limit={}", renderer_limit));

    if settings.resources.js_heap_limit_mb > 0 {
        args.push(format!(
            "--js-flags=--max-old-space-size={}",
            settings.resources.js_heap_limit_mb
        ));
    }

    if settings.optimization.mute_audio {
        args.push("--mute-audio".to_string());
    }
    if is_linux && settings.optimization.disable_dev_shm_usage {
        args.push("--disable-dev-shm-usage".to_string());
    }
    if settings.optimization.disk_cache_size_mb > 0 {
        let bytes = u64::from(settings.optimization.disk_cache_size_mb) * 1024 * 1024;
        args.push(format!("--disk-cache-size={}", bytes));
    }
    if settings.optimization.block_images {
        args.push("--blink-settings=imagesEnabled=false".to_string());
    }
    if !headless && settings.optimization.disable_gpu {
        args.push("--disable-gpu".to_string());
    }

    if has_proxy && let Some(ref bypass) = settings.network.bypass_list {
        let clean = bypass.trim();
        if !clean.is_empty() {
            let mut entries: Vec<String> = clean
                .split([';', ','])
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect();
            for required in ["127.0.0.1", "localhost"] {
                if !entries.iter().any(|e| e.eq_ignore_ascii_case(required)) {
                    entries.push(required.to_string());
                }
            }
            args.push(format!("--proxy-bypass-list={}", entries.join(";")));
        }
    }

    for flag in &settings.engine.extra_flags {
        let clean = flag.trim();
        if !clean.is_empty() && !args.iter().any(|a| a == clean) {
            args.push(clean.to_string());
        }
    }

    args
}

fn cached_host_threads() -> usize {
    static HOST_THREADS: OnceLock<usize> = OnceLock::new();
    *HOST_THREADS.get_or_init(|| {
        std::thread::available_parallelism()
            .map(std::num::NonZeroUsize::get)
            .unwrap_or(1)
            .max(1)
    })
}

pub fn build_global_engine_args(
    settings: &BrowsersSettings,
    headless: bool,
    has_proxy: bool,
) -> Vec<String> {
    let host_threads = cached_host_threads();
    let is_linux = cfg!(target_os = "linux");
    build_engine_args_for_host(settings, host_threads, is_linux, headless, has_proxy)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluate_hardware_limits_blocks_overflow_and_allows_safe_state() {
        assert!(evaluate_hardware_limits(2, 4, 4096, 1024, 45.0, 90).is_ok());

        let cap_err = evaluate_hardware_limits(4, 4, 4096, 1024, 45.0, 90).unwrap_err();
        assert!(cap_err.contains("Max concurrent browser sessions"));

        let ram_err = evaluate_hardware_limits(1, 4, 1200, 1024, 45.0, 90).unwrap_err();
        assert!(ram_err.contains("free RAM"));

        let cpu_err = evaluate_hardware_limits(1, 4, 4096, 1024, 92.0, 90).unwrap_err();
        assert!(cpu_err.contains("CPU load"));

        // Disabled guards (0) permit launches even under pressure
        assert!(evaluate_hardware_limits(10, 0, 256, 0, 99.0, 0).is_ok());
    }

    #[test]
    fn build_engine_args_includes_cpu_threads_heap_and_bypass_loopback() {
        let mut s = BrowsersSettings::default();
        s.resources.cpu_threads = 3;
        s.resources.js_heap_limit_mb = 768;
        s.optimization.disk_cache_size_mb = 128;
        s.optimization.block_images = true;
        s.network.bypass_list = Some("*.internal.local".to_string());

        let args = build_engine_args_for_host(&s, 8, true, false, true);
        assert!(args.contains(&"--renderer-process-limit=3".to_string()));
        assert!(args.contains(&"--js-flags=--max-old-space-size=768".to_string()));
        assert!(args.contains(&"--mute-audio".to_string()));
        assert!(args.contains(&"--disable-dev-shm-usage".to_string()));
        assert!(args.contains(&"--disk-cache-size=134217728".to_string()));
        assert!(args.contains(&"--blink-settings=imagesEnabled=false".to_string()));
        let bypass = args
            .iter()
            .find(|a| a.starts_with("--proxy-bypass-list="))
            .expect("expected bypass list");
        assert!(bypass.contains("127.0.0.1"));
        assert!(bypass.contains("localhost"));
    }

    #[tokio::test]
    async fn reserve_slot_blocks_parallel_launches_while_guard_held_and_staggers() {
        let admission = Arc::new(AdmissionState::new());
        let mut settings = BrowsersSettings::default();
        settings.resources.max_concurrent_sessions = 1;
        settings.resources.min_free_memory_mb = 0;
        settings.resources.max_cpu_percent = 0;
        settings.resources.launch_stagger_ms = 60;

        let guard = admission
            .reserve_slot_with_metrics(&settings, 0, 4, 16 * 1024 * 1024 * 1024, 8192, 10.0)
            .await
            .expect("first reservation must succeed");
        assert_eq!(admission.pending_count(), 1);

        let second = admission
            .reserve_slot_with_metrics(&settings, 0, 4, 16 * 1024 * 1024 * 1024, 8192, 10.0)
            .await;
        assert!(
            matches!(second, Err(ApiError::TooManyRequests(_))),
            "parallel launch before guard drop must fail with 429"
        );

        drop(guard);
        assert_eq!(admission.pending_count(), 0);

        let t0 = Instant::now();
        let _third = admission
            .reserve_slot_with_metrics(&settings, 0, 4, 16 * 1024 * 1024 * 1024, 8192, 10.0)
            .await
            .expect("reservation after drop must succeed");
        assert!(
            t0.elapsed() >= Duration::from_millis(45),
            "launch_stagger_ms must pace subsequent launches"
        );
    }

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

        // Close prf_2 -> prf_4 should reclaim freed slot 1 instead of stacking on slot 0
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

        // When auto_recycle_slots is false, new launches advance past existing high-water slot
        // instead of backfilling freed lower slots.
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

    #[tokio::test]
    async fn check_and_reserve_launch_slot_queues_and_staggers_sequential_starts() {
        let mut settings = BrowsersSettings::default();
        settings.resources.max_concurrent_sessions = 4;
        settings.resources.min_free_memory_mb = 0;
        settings.resources.max_cpu_percent = 0;
        settings.resources.launch_stagger_ms = 50;

        let t0 = Instant::now();
        let g1 = check_and_reserve_launch_slot(&settings)
            .await
            .expect("first queued launch must pass");
        let g2 = check_and_reserve_launch_slot(&settings)
            .await
            .expect("second queued launch must pass after stagger");
        assert!(
            t0.elapsed() >= Duration::from_millis(40),
            "sequential queue must wait at least launch_stagger_ms"
        );
        drop(g2);
        drop(g1);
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
        // Monitor 2 origin at (1920, 0) stays anchored inside Monitor 2 instead of crossing into Monitor 1
        assert_eq!(
            adjust_slot_bounds_for_cdp((1928, 23, 948, 504), (1920, 0), 1.0, Some(2.0)),
            (1924, 12, 474, 252)
        );
        // Primary monitor origin at (0, 0) with 125% Windows display + 1.0 DPR profile
        assert_eq!(
            adjust_slot_bounds_for_cdp((1024, 0, 1016, 1104), (0, 0), 1.25, Some(1.0)),
            (1280, 0, 1270, 1380)
        );
        // Unforced DPR leaves logical bounds untouched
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

        // Slot on left 100% monitor (-1280..0, max height 680) must NOT scale by primary 1.25x or hang below 680px
        let ((x, y, w, h), os_scale) =
            resolve_slot_cdp_bounds((-1280, 400, 640, 400), &monitors, 0, (0, 0), Some(1.0));
        assert_eq!(os_scale, 1.0);
        assert_eq!((x, y, w, h), (-1280, 280, 640, 400));

        // Stale unplugged monitor region (x = 3000) relocates cleanly back onto fallback monitor work area
        let ((rx, ry, rw, rh), _) =
            resolve_slot_cdp_bounds((3000, 50, 900, 500), &monitors, 0, (0, 0), None);
        assert!(rx >= 0 && rx + rw as i32 <= 1536);
        assert!(ry >= 0 && ry + rh as i32 <= 824);

        // Multi-monitor spanning slot keeps shared band (width across both monitors, height <= 680)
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
        // Row 0 = 48..392, Row 1 = 392..736, Row 2 = 736..1080 with 0 overlap
        assert_eq!(adjusted.calculate_slot_bounds(0), (0, 48, 640, 344));
        assert_eq!(adjusted.calculate_slot_bounds(3), (0, 392, 640, 344));
        assert_eq!(adjusted.calculate_slot_bounds(6), (0, 736, 640, 344));
    }
}
