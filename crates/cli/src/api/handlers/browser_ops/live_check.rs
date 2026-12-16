use crate::AppState;
use crate::core::browser::live_check::{
    BatchLiveCheckRequest, LiveCheckPreset, LiveCheckRequest, ProfileLiveCheckResult,
    list_presets, run_batch_live_check, run_profile_live_check,
};
use crate::core::error::ApiError;
use crate::infrastructure::db::{BrowserSessionRow, SessionCheckQuery};
use axum::extract::{Json, Path, Query, State};
use serde::Deserialize;
use utoipa::IntoParams;

#[derive(Debug, Deserialize, IntoParams, Default)]
#[serde(rename_all = "camelCase")]
pub struct ListBrowserSessionsQuery {
    pub workspace_id: Option<String>,
    pub domain: Option<String>,
    pub status_code: Option<u16>,
    pub platform_code: Option<String>,
    pub search: Option<String>,
}

#[utoipa::path(
    tag = "Browsers",
    get,
    path = "/api/v1/browsers/live-check/presets",
    operation_id = "list_live_check_presets",
    summary = "List built-in multi-domain live check presets",
    responses((status = 200, description = "Built-in live check presets", body = Vec<LiveCheckPreset>))
)]
pub async fn list_live_check_presets() -> Json<Vec<LiveCheckPreset>> {
    Json(list_presets())
}

#[utoipa::path(
    tag = "Browsers",
    get,
    path = "/api/v1/browsers/sessions",
    operation_id = "list_browser_sessions",
    summary = "List persisted multi-domain session check rows across profiles",
    params(ListBrowserSessionsQuery),
    responses((status = 200, description = "Flattened browser x domain session rows", body = Vec<BrowserSessionRow>))
)]
pub async fn list_browser_sessions(
    State(state): State<AppState>,
    Query(query): Query<ListBrowserSessionsQuery>,
) -> Result<Json<Vec<BrowserSessionRow>>, ApiError> {
    let rows = state
        .db
        .read(move |db| {
            db.browser_sessions()
                .query_session_rows(&SessionCheckQuery {
                    workspace_id: query.workspace_id.as_deref(),
                    domain: query.domain.as_deref(),
                    status_code: query.status_code,
                    platform_code: query.platform_code.as_deref(),
                    search: query.search.as_deref(),
                })
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;
    Ok(Json(rows))
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/live-check",
    operation_id = "live_check_browser",
    summary = "Run two-tier multi-domain live session check for a single profile",
    params(("id" = String, Path, description = "Browser profile ID")),
    request_body = LiveCheckRequest,
    responses((status = 200, description = "Profile session check results", body = ProfileLiveCheckResult))
)]
pub async fn live_check_browser(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<LiveCheckRequest>,
) -> Result<Json<ProfileLiveCheckResult>, ApiError> {
    let result = run_profile_live_check(&state, &id, &req).await?;
    Ok(Json(result))
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/batch/live-check",
    operation_id = "batch_live_check_browsers",
    summary = "Run bounded-concurrency multi-domain live session checks across multiple profiles",
    request_body = BatchLiveCheckRequest,
    responses((status = 200, description = "Batch live check results", body = Vec<ProfileLiveCheckResult>))
)]
pub async fn batch_live_check_browsers(
    State(state): State<AppState>,
    Json(req): Json<BatchLiveCheckRequest>,
) -> Result<Json<Vec<ProfileLiveCheckResult>>, ApiError> {
    let results = run_batch_live_check(&state, &req).await?;
    Ok(Json(results))
}
