use crate::core::error::ApiError;
use crate::core::models::settings::BrowsersSettings;
use browser::browser_registry;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

pub struct AdmissionState {
    last_launch: Mutex<Option<Instant>>,
    pending_launches: Arc<AtomicU32>,
}

impl AdmissionState {
    pub fn new() -> Self {
        Self {
            last_launch: Mutex::new(None),
            pending_launches: Arc::new(AtomicU32::new(0)),
        }
    }

    pub fn pending_count(&self) -> u32 {
        self.pending_launches.load(Ordering::SeqCst)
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

/// Atomically enforces session cap, RAM/CPU guardrails, and sequential launch staggering.
/// Caller must hold the returned `LaunchSlotGuard` across `BrowserManager::launch()`.
pub async fn check_and_reserve_launch_slot(
    settings: &BrowsersSettings,
) -> Result<LaunchSlotGuard, ApiError> {
    let active_sessions = browser_registry().read().await.len() as u32;
    let mut sys = sysinfo::System::new();
    sys.refresh_memory();
    sys.refresh_cpu_all();

    let host_threads = sys.cpus().len().max(1);
    let total_mem = sys.total_memory();
    let available_mb = sys.available_memory() / (1024 * 1024);

    let first_cpu = sys.global_cpu_usage();
    let effective_cpu = if settings.resources.max_cpu_percent > 0
        && first_cpu >= f32::from(settings.resources.max_cpu_percent)
    {
        // Average two short samples (200ms apart) so brief OS spikes do not block valid starts.
        tokio::time::sleep(Duration::from_millis(200)).await;
        sys.refresh_cpu_all();
        (first_cpu + sys.global_cpu_usage()) / 2.0
    } else {
        first_cpu
    };

    global_admission()
        .reserve_slot_with_metrics(
            settings,
            active_sessions,
            host_threads,
            total_mem,
            available_mb,
            effective_cpu,
        )
        .await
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

pub fn build_global_engine_args(
    settings: &BrowsersSettings,
    headless: bool,
    has_proxy: bool,
) -> Vec<String> {
    let mut sys = sysinfo::System::new();
    sys.refresh_cpu_all();
    let host_threads = sys.cpus().len().max(1);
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
}
