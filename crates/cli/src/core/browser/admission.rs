use crate::core::error::ApiError;
use crate::core::models::settings::BrowsersSettings;
use browser::browser_registry;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

pub use super::engine_args::*;
pub use super::grid_bounds::*;

pub struct AdmissionState {
    queue_gate: Mutex<()>,
    last_launch: Mutex<Option<Instant>>,
    pending_launches: Arc<AtomicU32>,
    sys: Arc<std::sync::Mutex<Option<sysinfo::System>>>,
}

impl AdmissionState {
    pub fn new() -> Self {
        let sys = sysinfo::System::new().ok().map(|mut s| {
            s.refresh_memory();
            s.refresh_cpu_all();
            s
        });
        Self {
            queue_gate: Mutex::new(()),
            last_launch: Mutex::new(None),
            pending_launches: Arc::new(AtomicU32::new(0)),
            sys: Arc::new(std::sync::Mutex::new(sys)),
        }
    }

    pub fn pending_count(&self) -> u32 {
        self.pending_launches.load(Ordering::SeqCst)
    }

    async fn sample_host_metrics(&self, wait_min_interval: bool) -> (usize, u64, u64, f32) {
        if wait_min_interval {
            tokio::time::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL).await;
        }
        let sys_arc = Arc::clone(&self.sys);
        tokio::task::spawn_blocking(move || {
            if let Ok(mut guard) = sys_arc.lock()
                && let Some(sys) = guard.as_mut()
            {
                sys.refresh_memory();
                sys.refresh_cpu_all();
                let host_threads = sys.cpus().len().max(1);
                let total_mem = sys.total_memory();
                let available_mb = sys.available_memory() / (1024 * 1024);
                let cpu_percent = sys.global_cpu_usage();
                return (host_threads, total_mem, available_mb, cpu_percent);
            }
            (1, 0, 0, 0.0)
        })
        .await
        .unwrap_or((1, 0, 0, 0.0))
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

/// Atomically enforces session cap, RAM/CPU guardrails, and sequential FIFO launch stagger queue.
/// Caller must hold the returned `LaunchSlotGuard` across `BrowserManager::launch()`.
pub async fn check_and_reserve_launch_slot(
    settings: &BrowsersSettings,
) -> Result<LaunchSlotGuard, ApiError> {
    let admission = global_admission();

    // Retry briefly when transient launch CPU spikes exceed max_cpu_percent without holding
    // `queue_gate` across retry backoffs.
    const MAX_CPU_QUEUE_WAIT_ATTEMPTS: usize = 6;
    let stagger_ms = settings.resources.launch_stagger_ms.min(10_000);
    let retry_sleep = Duration::from_millis(u64::from(stagger_ms).clamp(500, 1_500));

    for attempt in 0..=MAX_CPU_QUEUE_WAIT_ATTEMPTS {
        let mut queue_guard = admission.queue_gate.lock().await;

        if attempt == 0 && stagger_ms > 0 {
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

        let (mut host_threads, mut total_mem, mut available_mb, mut effective_cpu) =
            admission.sample_host_metrics(false).await;

        if settings.resources.max_cpu_percent > 0
            && effective_cpu >= f32::from(settings.resources.max_cpu_percent)
        {
            // Release gate during CPU settle window so non-contending callers are not stalled.
            drop(queue_guard);
            let fresh = admission.sample_host_metrics(true).await;
            queue_guard = admission.queue_gate.lock().await;
            host_threads = fresh.0;
            total_mem = fresh.1;
            available_mb = fresh.2;
            effective_cpu = fresh.3;
        }

        let active_sessions = browser_registry().read().await.len() as u32;
        let result = admission
            .reserve_slot_with_metrics(
                settings,
                active_sessions,
                host_threads,
                total_mem,
                available_mb,
                effective_cpu,
            )
            .await;
        drop(queue_guard);

        match result {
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

        assert!(evaluate_hardware_limits(10, 0, 256, 0, 99.0, 0).is_ok());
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
}
