use axum::{Json, extract::State, http::StatusCode, response::IntoResponse};
use sysinfo::System;

use super::types::{
    MachineInfo, RunnerIdentityResponse, SystemMetricsResponse, SystemMonitorsResponse,
};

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
    let mut sys = System::new();
    sys.refresh_cpu_all();
    sys.refresh_memory();

    let cpu_usage = sys.global_cpu_usage();
    let memory_free = sys.free_memory();
    let memory_total = sys.total_memory();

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
    let mut sys = System::new();
    sys.refresh_cpu_all();
    sys.refresh_memory();

    let hostname = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "unknown".to_string());
    let os = System::name().unwrap_or_else(|| std::env::consts::OS.to_string());
    let os_version = System::os_version().unwrap_or_default();
    let cpu_arch = {
        let arch = System::cpu_arch();
        if arch.is_empty() {
            std::env::consts::ARCH.to_string()
        } else {
            arch
        }
    };
    let total_memory = sys.total_memory();
    let cpu_threads = sys.cpus().len().max(1);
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
    let machine = collect_machine_info();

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
    let monitors =
        tokio::task::spawn_blocking(crate::core::system::monitors::collect_connected_monitors)
            .await
            .unwrap_or_default();
    (StatusCode::OK, Json(SystemMonitorsResponse { monitors })).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collect_machine_info_populates_logical_cpu_threads() {
        let info = collect_machine_info();
        assert!(info.cpu_threads >= 1);
        if let Some(physical) = sysinfo::System::physical_core_count() {
            assert!(
                info.cpu_threads >= physical,
                "expected logical threads ({}) >= physical cores ({physical})",
                info.cpu_threads
            );
        }
    }
}
