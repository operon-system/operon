use super::types::SystemResponse;
use crate::core::error::ApiError;
use crate::core::process::{ProcessEngine, ProcessOutputPage, ProcessSummary};
use axum::Json;
use axum::extract::{Path, Query};
use serde::Deserialize;
use utoipa::IntoParams;

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct ProcessListQuery {
    pub kind: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct ProcessOutputQuery {
    #[serde(default)]
    pub after_seq: u64,
}

#[utoipa::path(
    tag = "System",
    get,
    path = "/api/v1/system/processes",
    operation_id = "list_processes",
    summary = "List active and recent managed processes",
    params(ProcessListQuery),
    responses(
        (status = 200, description = "Managed process summaries", body = Vec<ProcessSummary>)
    )
)]
pub async fn list_processes(Query(query): Query<ProcessListQuery>) -> Json<Vec<ProcessSummary>> {
    Json(ProcessEngine::global().list(query.kind.as_deref()).await)
}

#[utoipa::path(
    tag = "System",
    get,
    path = "/api/v1/system/processes/{run_id}/output",
    operation_id = "get_process_output",
    summary = "Read incremental or full stdout/stderr lines for a process run",
    params(
        ("run_id" = String, Path, description = "Process run UUID"),
        ProcessOutputQuery
    ),
    responses(
        (status = 200, description = "Process output slice", body = ProcessOutputPage),
        (status = 404, description = "Process run not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn get_process_output(
    Path(run_id): Path<String>,
    Query(query): Query<ProcessOutputQuery>,
) -> Result<Json<ProcessOutputPage>, ApiError> {
    ProcessEngine::global()
        .read_output(&run_id, query.after_seq)
        .await
        .map(Json)
        .ok_or_else(|| ApiError::NotFound(format!("Process run `{run_id}` not found")))
}

#[utoipa::path(
    tag = "System",
    delete,
    path = "/api/v1/system/processes/{run_id}",
    operation_id = "stop_process",
    summary = "Stop a running managed process",
    params(
        ("run_id" = String, Path, description = "Process run UUID")
    ),
    responses(
        (status = 200, description = "Process cancellation requested", body = ProcessSummary),
        (status = 404, description = "Process run not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn stop_process(Path(run_id): Path<String>) -> Result<Json<ProcessSummary>, ApiError> {
    ProcessEngine::global().stop(&run_id).await.map(Json)
}

#[utoipa::path(
    tag = "System",
    delete,
    path = "/api/v1/system/processes",
    operation_id = "clear_processes",
    summary = "Clear all finished managed process records",
    responses(
        (status = 200, description = "Finished process records cleared", body = SystemResponse)
    )
)]
pub async fn clear_processes() -> Json<SystemResponse> {
    let removed = ProcessEngine::global().clear_finished().await;
    Json(SystemResponse {
        success: true,
        message: format!("Cleared {removed} finished process(es)"),
    })
}
