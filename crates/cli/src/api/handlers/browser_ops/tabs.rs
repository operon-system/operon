use super::cdp_ephemeral::require_running_cdp_session;
use crate::AppState;
use crate::api::handlers::browsers::validate_startup_url;
use crate::core::browser::lifecycle::yield_input_sync_for_profiles;
use crate::core::browser::profile_config::is_valid_id;
use crate::core::error::ApiError;
use axum::extract::{Json, Path, Query, State};
use axum::http::header;
use axum::response::AppendHeaders;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BrowserTabItem {
    pub id: String,
    pub title: String,
    pub url: String,
    pub ws_debugger_url: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BrowserTabsResponse {
    pub browser_id: String,
    pub tabs: Vec<BrowserTabItem>,
}

#[derive(Debug, Deserialize, ToSchema, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BrowserTabActionRequest {
    pub action: Option<String>,
    pub url: Option<String>,
    pub target_id: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BrowserTabActionResponse {
    pub status: String,
    pub message: String,
    pub browser_id: String,
    pub target_id: Option<String>,
    pub url: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BatchNavigateBrowsersRequest {
    pub browser_ids: Vec<String>,
    pub action: Option<String>,
    pub url: Option<String>,
    pub new_tab: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BatchNavigateItemResult {
    pub browser_id: String,
    pub ok: bool,
    pub target_id: Option<String>,
    pub error: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BatchNavigateBrowsersResponse {
    pub succeeded: usize,
    pub failed: usize,
    pub results: Vec<BatchNavigateItemResult>,
}

#[utoipa::path(
    tag = "Browsers",
    get,
    path = "/api/v1/browsers/{id}/tabs",
    operation_id = "list_browser_tabs",
    summary = "List open tabs in a running browser session over CDP",
    params(("id" = String, Path, description = "Unique browser profile identifier")),
    responses(
        (status = 200, description = "Open browser tabs", body = BrowserTabsResponse),
        (status = 404, description = "Browser profile not found", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Browser session is not running with CDP", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn list_browser_tabs(
    State(state): State<AppState>,
    Path(browser_id): Path<String>,
) -> Result<Json<BrowserTabsResponse>, ApiError> {
    let (port, _) = require_running_cdp_session(&state, &browser_id).await?;
    let raw_tabs = browser::CdpConnection::list_tabs(port)
        .await
        .map_err(ApiError::Internal)?;
    let tabs = raw_tabs
        .into_iter()
        .map(|t| BrowserTabItem {
            id: t.id,
            title: t.title,
            url: t.url,
            ws_debugger_url: t.ws_debugger_url,
        })
        .collect();
    Ok(Json(BrowserTabsResponse { browser_id, tabs }))
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/tabs",
    operation_id = "operate_browser_tab",
    summary = "Open a new tab or navigate, reload, go back, or go forward on a running session tab",
    params(("id" = String, Path, description = "Unique browser profile identifier")),
    request_body = BrowserTabActionRequest,
    responses(
        (status = 200, description = "Tab action completed", body = BrowserTabActionResponse),
        (status = 400, description = "Invalid action or URL", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Browser session is not running with CDP", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn operate_browser_tab(
    State(state): State<AppState>,
    Path(browser_id): Path<String>,
    Json(req): Json<BrowserTabActionRequest>,
) -> Result<Json<BrowserTabActionResponse>, ApiError> {
    let action = req
        .action
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("goto")
        .to_lowercase();

    let clean_url = match action.as_str() {
        "goto" => {
            let raw = req.url.as_deref().unwrap_or("").trim();
            Some(
                validate_startup_url(raw)?
                    .ok_or_else(|| ApiError::BadRequest("URL is required".to_string()))?,
            )
        }
        "new_tab" => match req.url.as_deref() {
            Some(raw) => validate_startup_url(raw)?,
            None => None,
        },
        "reload" | "back" | "forward" => None,
        other => {
            return Err(ApiError::BadRequest(format!(
                "Unsupported tab action '{other}'; expected goto, new_tab, reload, back, or forward"
            )));
        }
    };

    let (port, browser_ws) = require_running_cdp_session(&state, &browser_id).await?;
    yield_input_sync_for_profiles(&state, std::slice::from_ref(&browser_id)).await;
    let (resolved_tid, final_url) = if action == "new_tab" {
        let target_url = clean_url
            .clone()
            .unwrap_or_else(|| "about:blank".to_string());
        let tid = browser::CdpConnection::create_tab(&browser_ws, &target_url)
            .await
            .map_err(ApiError::Internal)?;
        (Some(tid), Some(target_url))
    } else {
        let (tid, page_ws) =
            browser::CdpConnection::resolve_page_ws_url(port, req.target_id.as_deref())
                .await
                .map_err(ApiError::BadRequest)?;
        let out =
            browser::CdpConnection::navigate_page_tab(&page_ws, &action, clean_url.as_deref())
                .await
                .map_err(ApiError::Internal)?;
        (Some(tid), clean_url.or(Some(out)))
    };

    browser::touch_session_activity(&browser_id).await;
    Ok(Json(BrowserTabActionResponse {
        status: "success".to_string(),
        message: format!("Tab action '{action}' completed"),
        browser_id,
        target_id: resolved_tid,
        url: final_url,
    }))
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/tabs/{target_id}/activate",
    operation_id = "activate_browser_tab",
    summary = "Switch focus to an open tab inside a running browser session",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier"),
        ("target_id" = String, Path, description = "CDP page target identifier")
    ),
    responses(
        (status = 200, description = "Tab activated", body = BrowserTabActionResponse),
        (status = 409, description = "Browser session is not running with CDP", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn activate_browser_tab(
    State(state): State<AppState>,
    Path((browser_id, target_id)): Path<(String, String)>,
) -> Result<Json<BrowserTabActionResponse>, ApiError> {
    if target_id.trim().is_empty() {
        return Err(ApiError::BadRequest("Invalid tab target ID".to_string()));
    }
    let (_, browser_ws) = require_running_cdp_session(&state, &browser_id).await?;
    yield_input_sync_for_profiles(&state, std::slice::from_ref(&browser_id)).await;
    browser::CdpConnection::activate_tab(&browser_ws, target_id.trim())
        .await
        .map_err(ApiError::Internal)?;
    browser::touch_session_activity(&browser_id).await;
    Ok(Json(BrowserTabActionResponse {
        status: "success".to_string(),
        message: "Tab activated".to_string(),
        browser_id,
        target_id: Some(target_id),
        url: None,
    }))
}

#[utoipa::path(
    tag = "Browsers",
    delete,
    path = "/api/v1/browsers/{id}/tabs/{target_id}",
    operation_id = "close_browser_tab",
    summary = "Close an open tab inside a running browser session",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier"),
        ("target_id" = String, Path, description = "CDP page target identifier")
    ),
    responses(
        (status = 200, description = "Tab closed", body = BrowserTabActionResponse),
        (status = 409, description = "Browser session is not running with CDP", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn close_browser_tab(
    State(state): State<AppState>,
    Path((browser_id, target_id)): Path<(String, String)>,
) -> Result<Json<BrowserTabActionResponse>, ApiError> {
    if target_id.trim().is_empty() {
        return Err(ApiError::BadRequest("Invalid tab target ID".to_string()));
    }
    let (_, browser_ws) = require_running_cdp_session(&state, &browser_id).await?;
    yield_input_sync_for_profiles(&state, std::slice::from_ref(&browser_id)).await;
    browser::CdpConnection::close_tab(&browser_ws, target_id.trim())
        .await
        .map_err(ApiError::Internal)?;
    browser::touch_session_activity(&browser_id).await;
    Ok(Json(BrowserTabActionResponse {
        status: "success".to_string(),
        message: "Tab closed".to_string(),
        browser_id,
        target_id: Some(target_id),
        url: None,
    }))
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/batch/navigate",
    operation_id = "batch_navigate_browsers",
    summary = "Navigate or reload pages across multiple running browser sessions concurrently",
    request_body = BatchNavigateBrowsersRequest,
    responses(
        (status = 200, description = "Batch navigation finished", body = BatchNavigateBrowsersResponse),
        (status = 400, description = "Invalid browser IDs, action, or URL", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn batch_navigate_browsers(
    State(state): State<AppState>,
    Json(req): Json<BatchNavigateBrowsersRequest>,
) -> Result<Json<BatchNavigateBrowsersResponse>, ApiError> {
    if req.browser_ids.is_empty() {
        return Err(ApiError::BadRequest(
            "browserIds must contain at least one ID".to_string(),
        ));
    }
    for id in &req.browser_ids {
        if !is_valid_id(id) {
            return Err(ApiError::BadRequest(format!("Invalid browser ID '{id}'")));
        }
    }

    let raw_action = req
        .action
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("goto")
        .to_lowercase();

    let effective_action = if req.new_tab == Some(true) && raw_action == "goto" {
        "new_tab".to_string()
    } else {
        raw_action
    };

    let clean_url = match effective_action.as_str() {
        "goto" | "new_tab" => {
            let raw = req.url.as_deref().unwrap_or("").trim();
            Some(
                validate_startup_url(raw)?
                    .ok_or_else(|| ApiError::BadRequest("URL is required".to_string()))?,
            )
        }
        "reload" | "back" | "forward" => None,
        other => {
            return Err(ApiError::BadRequest(format!(
                "Unsupported batch navigation action '{other}'"
            )));
        }
    };

    yield_input_sync_for_profiles(&state, &req.browser_ids).await;

    let sessions_snapshot = {
        let guard = crate::core::browser::manager::browser_sessions()
            .read()
            .await;
        req.browser_ids
            .iter()
            .map(|id| {
                let entry = guard.get(id).map(|s| (s.debugging_port, s.ws_url.clone()));
                (id.clone(), entry)
            })
            .collect::<Vec<_>>()
    };

    let mut join_set = tokio::task::JoinSet::new();
    let mut results = Vec::with_capacity(sessions_snapshot.len());

    for (bid, sess_opt) in sessions_snapshot {
        let Some((port, browser_ws)) = sess_opt else {
            results.push(BatchNavigateItemResult {
                browser_id: bid,
                ok: false,
                target_id: None,
                error: Some("Browser session is not running".to_string()),
            });
            continue;
        };
        if browser_ws.trim().is_empty() || browser_ws.starts_with("zero-port") || port == 0 {
            results.push(BatchNavigateItemResult {
                browser_id: bid,
                ok: false,
                target_id: None,
                error: Some("Session has no active CDP port".to_string()),
            });
            continue;
        }
        let action_cloned = effective_action.clone();
        let url_cloned = clean_url.clone();
        join_set.spawn(async move {
            let res = if action_cloned == "new_tab" {
                let target_url = url_cloned.as_deref().unwrap_or("about:blank");
                browser::CdpConnection::create_tab(&browser_ws, target_url).await
            } else {
                match browser::CdpConnection::resolve_page_ws_url(port, None).await {
                    Ok((tid, page_ws)) => browser::CdpConnection::navigate_page_tab(
                        &page_ws,
                        &action_cloned,
                        url_cloned.as_deref(),
                    )
                    .await
                    .map(|_| tid),
                    Err(e) => Err(e),
                }
            };
            match res {
                Ok(tid) => {
                    browser::touch_session_activity(&bid).await;
                    BatchNavigateItemResult {
                        browser_id: bid,
                        ok: true,
                        target_id: Some(tid),
                        error: None,
                    }
                }
                Err(err) => BatchNavigateItemResult {
                    browser_id: bid,
                    ok: false,
                    target_id: None,
                    error: Some(err),
                },
            }
        });
    }

    while let Some(joined) = join_set.join_next().await {
        if let Ok(item) = joined {
            results.push(item);
        }
    }

    let succeeded = results.iter().filter(|r| r.ok).count();
    let failed = results.len().saturating_sub(succeeded);

    Ok(Json(BatchNavigateBrowsersResponse {
        succeeded,
        failed,
        results,
    }))
}

#[derive(Debug, Deserialize, IntoParams, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct CaptureScreenshotQuery {
    pub target_id: Option<String>,
    pub format: Option<String>,
    pub quality: Option<u8>,
    pub full_page: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BrowserScreenshotResponse {
    pub browser_id: String,
    pub target_id: String,
    pub format: String,
    pub data_url: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub captured_at: String,
}

#[derive(Debug, Deserialize, ToSchema, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ClearBrowserStorageRequest {
    pub origin: Option<String>,
    pub target_id: Option<String>,
    pub types: Option<Vec<String>>,
    pub include_cookies: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ClearBrowserStorageResponse {
    pub status: String,
    pub message: String,
    pub browser_id: String,
    pub origin: String,
    pub storage_types: Vec<String>,
}

#[derive(Debug, Deserialize, ToSchema, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct EvaluateBrowserScriptRequest {
    pub script: String,
    pub target_id: Option<String>,
    pub timeout_ms: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
pub struct EvaluateBrowserScriptResponse {
    pub status: String,
    pub browser_id: String,
    pub target_id: String,
    pub result: serde_json::Value,
}

#[utoipa::path(
    tag = "Browsers",
    get,
    path = "/api/v1/browsers/{id}/screenshot",
    operation_id = "capture_browser_screenshot",
    summary = "Capture an on-demand in-memory screenshot of a running browser tab over CDP",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier"),
        CaptureScreenshotQuery
    ),
    responses(
        (status = 200, description = "Screenshot captured", body = BrowserScreenshotResponse),
        (status = 409, description = "Browser session is not running with CDP", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn capture_browser_screenshot(
    State(state): State<AppState>,
    Path(browser_id): Path<String>,
    Query(query): Query<CaptureScreenshotQuery>,
) -> Result<
    (
        AppendHeaders<[(header::HeaderName, &'static str); 2]>,
        Json<BrowserScreenshotResponse>,
    ),
    ApiError,
> {
    let fmt = match query.format.as_deref().map(str::trim) {
        None | Some("") | Some("jpeg") | Some("jpg") => "jpeg",
        Some("png") => "png",
        Some(other) => {
            return Err(ApiError::BadRequest(format!(
                "Unsupported screenshot format '{other}'; expected 'jpeg' or 'png'"
            )));
        }
    };
    let (port, _) = require_running_cdp_session(&state, &browser_id).await?;
    let (target_id, page_ws) =
        browser::CdpConnection::resolve_page_ws_url(port, query.target_id.as_deref())
            .await
            .map_err(ApiError::BadRequest)?;
    let shot = browser::CdpConnection::capture_page_screenshot(
        &page_ws,
        fmt,
        query.quality,
        query.full_page.unwrap_or(false),
    )
    .await
    .map_err(ApiError::Internal)?;

    let data_url = format!("data:image/{};base64,{}", shot.format, shot.base64);
    let captured_at = chrono::Utc::now().to_rfc3339();
    browser::touch_session_activity(&browser_id).await;

    Ok((
        AppendHeaders([
            (header::CACHE_CONTROL, "no-store, no-cache, must-revalidate"),
            (header::PRAGMA, "no-cache"),
        ]),
        Json(BrowserScreenshotResponse {
            browser_id,
            target_id,
            format: shot.format,
            data_url,
            width: shot.width,
            height: shot.height,
            captured_at,
        }),
    ))
}

const ALLOWED_STORAGE_TYPES: &[&str] = &[
    "local_storage",
    "indexeddb",
    "cache_storage",
    "service_workers",
    "websql",
    "file_systems",
    "cookies",
];

pub(crate) fn normalize_storage_types(
    requested: Option<&[String]>,
    include_cookies: bool,
) -> Result<Vec<String>, ApiError> {
    let mut out = match requested {
        Some(list) if !list.is_empty() => {
            let mut valid = Vec::with_capacity(list.len());
            for item in list {
                let norm = item.trim().to_lowercase();
                if !ALLOWED_STORAGE_TYPES.contains(&norm.as_str()) {
                    return Err(ApiError::BadRequest(format!(
                        "Unsupported storage type '{item}'"
                    )));
                }
                if !valid.contains(&norm) {
                    valid.push(norm);
                }
            }
            valid
        }
        _ => vec![
            "local_storage".to_string(),
            "indexeddb".to_string(),
            "cache_storage".to_string(),
            "service_workers".to_string(),
            "websql".to_string(),
        ],
    };
    if include_cookies && !out.iter().any(|t| t == "cookies") {
        out.push("cookies".to_string());
    }
    Ok(out)
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/storage/clear",
    operation_id = "clear_browser_storage",
    summary = "Clear site cache and web storage for the active tab origin while keeping cookies by default",
    params(("id" = String, Path, description = "Unique browser profile identifier")),
    request_body = ClearBrowserStorageRequest,
    responses(
        (status = 200, description = "Site storage cleared", body = ClearBrowserStorageResponse),
        (status = 400, description = "Invalid storage type or origin", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Browser session is not running with CDP", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn clear_browser_storage(
    State(state): State<AppState>,
    Path(browser_id): Path<String>,
    Json(req): Json<ClearBrowserStorageRequest>,
) -> Result<Json<ClearBrowserStorageResponse>, ApiError> {
    let storage_types =
        normalize_storage_types(req.types.as_deref(), req.include_cookies.unwrap_or(false))?;
    if let Some(ref origin) = req.origin
        && !origin.trim().is_empty()
        && !origin.trim().starts_with("http://")
        && !origin.trim().starts_with("https://")
    {
        return Err(ApiError::BadRequest(
            "Origin must start with http:// or https://".to_string(),
        ));
    }

    let (port, _) = require_running_cdp_session(&state, &browser_id).await?;
    yield_input_sync_for_profiles(&state, std::slice::from_ref(&browser_id)).await;
    let (_, page_ws) = browser::CdpConnection::resolve_page_ws_url(port, req.target_id.as_deref())
        .await
        .map_err(ApiError::BadRequest)?;
    let joined_types = storage_types.join(",");
    let cleared_origin =
        browser::CdpConnection::clear_page_storage(&page_ws, req.origin.as_deref(), &joined_types)
            .await
            .map_err(ApiError::BadRequest)?;

    browser::touch_session_activity(&browser_id).await;
    Ok(Json(ClearBrowserStorageResponse {
        status: "success".to_string(),
        message: format!("Cleared site storage for {cleared_origin}"),
        browser_id,
        origin: cleared_origin,
        storage_types,
    }))
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/evaluate",
    operation_id = "evaluate_browser_js",
    summary = "Run bounded JavaScript inside the CDP Isolated World for a running session tab",
    params(("id" = String, Path, description = "Unique browser profile identifier")),
    request_body = EvaluateBrowserScriptRequest,
    responses(
        (status = 200, description = "JavaScript evaluation completed", body = EvaluateBrowserScriptResponse),
        (status = 400, description = "Empty script or invalid target tab", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Browser session is not running with CDP", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn evaluate_browser_js(
    State(state): State<AppState>,
    Path(browser_id): Path<String>,
    Json(req): Json<EvaluateBrowserScriptRequest>,
) -> Result<Json<EvaluateBrowserScriptResponse>, ApiError> {
    if req.script.trim().is_empty() {
        return Err(ApiError::BadRequest("Script must not be empty".to_string()));
    }
    let (port, _) = require_running_cdp_session(&state, &browser_id).await?;
    yield_input_sync_for_profiles(&state, std::slice::from_ref(&browser_id)).await;
    let (target_id, page_ws) =
        browser::CdpConnection::resolve_page_ws_url(port, req.target_id.as_deref())
            .await
            .map_err(ApiError::BadRequest)?;
    let timeout_ms = req.timeout_ms.unwrap_or(5_000).clamp(250, 30_000);
    let result = browser::CdpConnection::evaluate_page_isolated(&page_ws, &req.script, timeout_ms)
        .await
        .map_err(ApiError::BadRequest)?;

    browser::touch_session_activity(&browser_id).await;
    Ok(Json(EvaluateBrowserScriptResponse {
        status: "success".to_string(),
        browser_id,
        target_id,
        result,
    }))
}
