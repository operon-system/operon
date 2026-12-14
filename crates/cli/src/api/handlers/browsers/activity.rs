use super::types::is_browser_running;
use crate::AppState;
use crate::core::browser::profile_config::is_valid_id;
use crate::core::error::ApiError;
use crate::infrastructure::db::{BrowserActivityLog, MAX_BROWSER_ACTIVITY_LOGS_PER_PROFILE};
use axum::extract::{Json, Path, Query, State};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(Deserialize, IntoParams, Default)]
#[serde(rename_all = "camelCase")]
pub struct GetBrowserActivityQuery {
    #[param(example = 50)]
    pub limit: Option<usize>,
}

#[derive(Deserialize, IntoParams, Default)]
#[serde(rename_all = "camelCase")]
pub struct ListWorkspaceBrowserActivityQuery {
    pub workspace_id: Option<String>,
    pub browser_id: Option<String>,
    pub event_type: Option<String>,
    #[param(example = 500)]
    pub limit: Option<usize>,
}

#[derive(Deserialize, IntoParams, Default)]
#[serde(rename_all = "camelCase")]
pub struct ClearWorkspaceBrowserActivityQuery {
    pub workspace_id: Option<String>,
    pub browser_id: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct BatchDeleteBrowserActivityRequest {
    pub ids: Vec<i64>,
}

async fn refresh_live_page_activity_for_profile(state: &AppState, browser_id: &str) {
    if !is_browser_running(browser_id).await {
        return;
    }
    let sess = crate::core::browser::manager::browser_sessions()
        .read()
        .await
        .get(browser_id)
        .cloned();
    if let Some(port) = sess.map(|s| s.debugging_port).filter(|&p| p > 0)
        && let Ok(targets) = browser::CdpConnection::list_page_targets(port).await
    {
        let preferred = targets
            .iter()
            .find(|t| {
                t.url
                    .as_deref()
                    .is_some_and(|u| u.starts_with("http://") || u.starts_with("https://"))
            })
            .or_else(|| {
                targets.iter().find(|t| {
                    t.url
                        .as_deref()
                        .is_some_and(|u| !u.starts_with("devtools://"))
                })
            })
            .or_else(|| targets.first());
        if let Some(target) = preferred {
            let bid = browser_id.to_string();
            let url_clone = target.url.clone();
            let title_clone = target.title.clone();
            let tabs = Some(targets.len());
            let _ = state
                .db
                .write(move |db| {
                    let _ = db.browsers().record_live_page_activity(
                        &bid,
                        url_clone.as_deref(),
                        title_clone.as_deref(),
                        tabs,
                    );
                    Ok(())
                })
                .await;
        }
    }
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BrowserActivityListResponse {
    pub items: Vec<BrowserActivityLog>,
    pub total: usize,
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClearBrowserActivityResponse {
    pub success: bool,
    pub deleted: usize,
}

#[utoipa::path(
    tag = "Browsers",
    get,
    path = "/api/v1/browsers/{id}/activity",
    operation_id = "list_browser_activity",
    summary = "List collected activity logs for a browser profile",
    description = "Returns collected page visits, session start/stop lifecycle events, and inspection logs for the browser profile (newest first).",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier"),
        GetBrowserActivityQuery
    ),
    responses(
        (status = 200, description = "Collected browser activity logs", body = BrowserActivityListResponse),
        (status = 400, description = "Invalid browser ID", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Browser profile not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn list_browser_activity(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<GetBrowserActivityQuery>,
) -> Result<Json<BrowserActivityListResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    let id_clone = id.clone();
    let profile_opt = state
        .db
        .read(move |db| {
            db.browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;
    let Some(profile) = profile_opt else {
        return Err(ApiError::NotFound(format!("Browser '{id}' not found")));
    };

    refresh_live_page_activity_for_profile(&state, &profile.id).await;

    let limit = query
        .limit
        .unwrap_or(MAX_BROWSER_ACTIVITY_LOGS_PER_PROFILE)
        .clamp(1, MAX_BROWSER_ACTIVITY_LOGS_PER_PROFILE);
    let id_for_list = id.clone();
    let items = state
        .db
        .read(move |db| {
            db.browsers()
                .list_browser_activity(&id_for_list, limit)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;
    let total = items.len();
    Ok(Json(BrowserActivityListResponse { items, total }))
}

#[utoipa::path(
    tag = "Browsers",
    get,
    path = "/api/v1/browsers/activity",
    operation_id = "list_workspace_browser_activity",
    summary = "List collected activity logs across browser profiles in a workspace",
    description = "Returns collected page visits, session start/stop lifecycle events, and stealth check logs across matching profiles (newest first).",
    params(ListWorkspaceBrowserActivityQuery),
    responses(
        (status = 200, description = "Workspace browser activity logs", body = BrowserActivityListResponse),
        (status = 400, description = "Invalid filter ID", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn list_workspace_browser_activity(
    State(state): State<AppState>,
    Query(query): Query<ListWorkspaceBrowserActivityQuery>,
) -> Result<Json<BrowserActivityListResponse>, ApiError> {
    if let Some(ws) = query
        .workspace_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && !is_valid_id(ws)
    {
        return Err(ApiError::BadRequest("Invalid workspace ID".to_string()));
    }
    if let Some(bid) = query
        .browser_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && !is_valid_id(bid)
    {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    // Refresh live CDP page targets for active sessions so opening/refreshing Activity tab stays current.
    let active_ids: Vec<String> = {
        let sessions = crate::core::browser::manager::browser_sessions()
            .read()
            .await;
        sessions.keys().cloned().collect()
    };
    for bid in active_ids {
        if let Some(filter_bid) = query
            .browser_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && bid != filter_bid
        {
            continue;
        }
        refresh_live_page_activity_for_profile(&state, &bid).await;
    }

    let limit = query.limit.unwrap_or(500).clamp(1, 2000);
    let ws = query.workspace_id;
    let bid = query.browser_id;
    let et = query.event_type;
    let items = state
        .db
        .read(move |db| {
            db.browsers()
                .list_workspace_browser_activity(
                    ws.as_deref(),
                    bid.as_deref(),
                    et.as_deref(),
                    limit,
                )
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;
    let total = items.len();
    Ok(Json(BrowserActivityListResponse { items, total }))
}

#[utoipa::path(
    tag = "Browsers",
    delete,
    path = "/api/v1/browsers/activity",
    operation_id = "clear_workspace_browser_activity",
    summary = "Clear collected activity logs across a workspace or profile",
    params(ClearWorkspaceBrowserActivityQuery),
    responses(
        (status = 200, description = "Cleared browser activity logs", body = ClearBrowserActivityResponse),
        (status = 400, description = "Invalid workspace or browser ID", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn clear_workspace_browser_activity(
    State(state): State<AppState>,
    Query(query): Query<ClearWorkspaceBrowserActivityQuery>,
) -> Result<Json<ClearBrowserActivityResponse>, ApiError> {
    if let Some(ws) = query
        .workspace_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && !is_valid_id(ws)
    {
        return Err(ApiError::BadRequest("Invalid workspace ID".to_string()));
    }
    if let Some(bid) = query
        .browser_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if !is_valid_id(bid) {
            return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
        }
        let bid_owned = bid.to_string();
        let deleted = state
            .db
            .write(move |db| {
                db.browsers()
                    .clear_browser_activity(&bid_owned)
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))
            })
            .await?;
        return Ok(Json(ClearBrowserActivityResponse {
            success: true,
            deleted,
        }));
    }

    let ws_owned = query.workspace_id;
    let deleted = state
        .db
        .write(move |db| {
            db.browsers()
                .clear_workspace_browser_activity(ws_owned.as_deref())
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;
    Ok(Json(ClearBrowserActivityResponse {
        success: true,
        deleted,
    }))
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/activity/batch/delete",
    operation_id = "batch_delete_browser_activity",
    summary = "Delete selected browser activity log rows by ID",
    request_body = BatchDeleteBrowserActivityRequest,
    responses(
        (status = 200, description = "Deleted selected activity logs", body = ClearBrowserActivityResponse)
    )
)]
pub async fn batch_delete_browser_activity(
    State(state): State<AppState>,
    Json(req): Json<BatchDeleteBrowserActivityRequest>,
) -> Result<Json<ClearBrowserActivityResponse>, ApiError> {
    let ids = req.ids;
    let deleted = state
        .db
        .write(move |db| {
            db.browsers()
                .delete_browser_activity_logs(&ids)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;
    Ok(Json(ClearBrowserActivityResponse {
        success: true,
        deleted,
    }))
}

#[utoipa::path(
    tag = "Browsers",
    delete,
    path = "/api/v1/browsers/{id}/activity",
    operation_id = "clear_browser_activity",
    summary = "Clear collected activity logs for a browser profile",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier")
    ),
    responses(
        (status = 200, description = "Cleared browser activity logs", body = ClearBrowserActivityResponse),
        (status = 400, description = "Invalid browser ID", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn clear_browser_activity(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ClearBrowserActivityResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }
    let id_clone = id.clone();
    let deleted = state
        .db
        .write(move |db| {
            db.browsers()
                .clear_browser_activity(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;
    Ok(Json(ClearBrowserActivityResponse {
        success: true,
        deleted,
    }))
}
