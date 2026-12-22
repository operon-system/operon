use axum::{Json, extract::State, http::StatusCode, response::IntoResponse};
use std::sync::{Mutex, OnceLock};
use sysinfo::System;

use super::types::{
    MachineInfo, RunnerIdentityResponse, SystemMetricsResponse, SystemMonitorsResponse,
};

fn sample_cpu_and_memory() -> (f32, u64, u64) {
    static METRICS_SYSTEM: OnceLock<Mutex<Option<System>>> = OnceLock::new();
    let lock = METRICS_SYSTEM.get_or_init(|| {
        let sys = System::new().ok().map(|mut s| {
            s.refresh_cpu_all();
            s.refresh_memory();
            s
        });
        Mutex::new(sys)
    });

    if let Ok(mut guard) = lock.lock()
        && let Some(sys) = guard.as_mut()
    {
        sys.refresh_cpu_all();
        sys.refresh_memory();
        return (
            sys.global_cpu_usage(),
            sys.free_memory(),
            sys.total_memory(),
        );
    }
    (0.0, 0, 0)
}

#[utoipa::path(
    tag = "System",
    get,
    path = "/api/v1/system/metrics",
    operation_id = "get_system_metrics",
    summary = "Get host system performance metrics",
    description = "Samples current CPU load, memory utilization, and active browser runner counts.",
    responses(
        (status = 200, description = "System performance metrics sampled successfully", body = SystemMetricsResponse)
    )
)]
pub async fn get_metrics() -> impl IntoResponse {
    let (cpu_usage, memory_free, memory_total) = tokio::task::spawn_blocking(sample_cpu_and_memory)
        .await
        .unwrap_or((0.0, 0, 0));

    // Connect to connected_browsers for active runners
    let active_runners = {
        let guard = browser::connected_browsers().read().await;
        guard.len()
    };

    (
        StatusCode::OK,
        Json(SystemMetricsResponse {
            cpu_usage,
            memory_free,
            memory_total,
            active_runners,
        }),
    )
        .into_response()
}

pub(crate) fn collect_machine_info() -> MachineInfo {
    let (total_memory, cpu_threads) = if let Ok(mut sys) = System::new() {
        sys.refresh_cpu_all();
        sys.refresh_memory();
        (sys.total_memory(), sys.cpus().len().max(1))
    } else {
        (0, 1)
    };

    let hostname = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "unknown".to_string());
    let os = System::name().unwrap_or_else(|_| std::env::consts::OS.to_string());
    let os_version = System::os_version().unwrap_or_default();
    let cpu_arch = {
        let arch = System::cpu_arch();
        if arch.is_empty() {
            std::env::consts::ARCH.to_string()
        } else {
            arch
        }
    };
    let cpu_cores = sysinfo::System::physical_core_count()
        .unwrap_or(cpu_threads)
        .max(1);

    MachineInfo {
        hostname,
        os,
        os_version,
        cpu_arch,
        cpu_cores,
        cpu_threads,
        total_memory,
    }
}

#[utoipa::path(
    tag = "System",
    get,
    path = "/api/v1/system/info",
    operation_id = "get_system_info",
    summary = "Get runner machine identity and system capabilities",
    description = "Returns host machine identity (hostname, OS, architecture), runner service protocol, and runtime capabilities for Runner orchestration.",
    responses(
        (status = 200, description = "Runner machine identity information", body = RunnerIdentityResponse)
    )
)]
pub async fn get_system_info(State(state): State<crate::AppState>) -> impl IntoResponse {
    let machine = tokio::task::spawn_blocking(collect_machine_info)
        .await
        .unwrap_or_else(|_| collect_machine_info());

    let active_runners = {
        let guard = browser::connected_browsers().read().await;
        guard.len()
    };

    (
        StatusCode::OK,
        Json(RunnerIdentityResponse {
            service: "cli".to_string(),
            protocol: crate::constants::PROTOCOL_BROWSER_V1.to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            status: "ready".to_string(),
            machine,
            active_runners,
            server_port: state.config.server_port,
            data_dir: state.config.data_dir.clone(),
        }),
    )
        .into_response()
}

#[utoipa::path(
    tag = "System",
    get,
    path = "/api/v1/system/monitors",
    operation_id = "get_system_monitors",
    summary = "List connected host monitors for window grid layout",
    description = "Detects monitors connected to the PC, returning logical DIP work areas, bounds, primary flag, and DPI scale factors.",
    responses(
        (status = 200, description = "Connected host monitors", body = SystemMonitorsResponse)
    )
)]
pub async fn get_system_monitors() -> impl IntoResponse {
    let monitors = crate::core::system::monitors::collect_connected_monitors_async().await;
    (StatusCode::OK, Json(SystemMonitorsResponse { monitors })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collect_machine_info_populates_logical_cpu_threads() {
        let info = collect_machine_info();
        assert!(info.cpu_threads >= 1);
        if let Ok(physical) = sysinfo::System::physical_core_count() {
            assert!(
                info.cpu_threads >= physical,
                "expected logical threads ({}) >= physical cores ({physical})",
                info.cpu_threads
            );
        }
    }
}
