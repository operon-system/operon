use super::cdp_ephemeral::with_cdp_cookie_ws;
use crate::AppState;
use crate::core::browser::lifecycle::yield_input_sync_for_profiles;
use crate::core::browser::profile_config::is_valid_id;
use crate::core::error::ApiError;
use axum::extract::{Json, Path, Query, State};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(Deserialize, IntoParams, Default)]
pub struct ExportCookiesQuery {
    /// Cookie export format ('json' | 'netscape')
    pub format: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExportCookiesResponse {
    pub browser_id: String,
    pub format: String,
    pub count: usize,
    pub content: String,
    pub cookies: Vec<browser::PortableCookie>,
}

#[utoipa::path(
    tag = "Browsers",
    get,
    path = "/api/v1/browsers/{id}/cookies",
    operation_id = "export_browser_cookies",
    summary = "Export profile cookies via CDP or ephemeral headless bootstrap",
    params(
        ("id" = String, Path, description = "Browser profile ID"),
        ExportCookiesQuery
    ),
    responses((status = 200, description = "Exported cookies", body = ExportCookiesResponse))
)]
pub async fn export_browser_cookies(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ExportCookiesQuery>,
) -> Result<Json<ExportCookiesResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    yield_input_sync_for_profiles(&state, std::slice::from_ref(&id)).await;
    let fmt = browser::CookieFormat::parse_str(query.format.as_deref().unwrap_or("json"))
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    let id_clone = id.clone();
    let profile_runtime_version = state
        .db
        .read(move |db| {
            let profile = db
                .browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Browser '{}' not found", id_clone)))?;
            Ok(profile.runtime_version)
        })
        .await?;

    let cookies = with_cdp_cookie_ws(&state, &id, profile_runtime_version, |ws_url| async move {
        browser::export_cookies_via_cdp(&ws_url)
            .await
            .map_err(|e| ApiError::Internal(format!("CDP cookie export failed: {}", e)))
    })
    .await?;

    let content =
        browser::format_cookies(&cookies, fmt).map_err(|e| ApiError::Internal(e.to_string()))?;
    Ok(Json(ExportCookiesResponse {
        browser_id: id,
        format: if fmt == browser::CookieFormat::Netscape {
            "netscape".to_string()
        } else {
            "json".to_string()
        },
        count: cookies.len(),
        content,
        cookies,
    }))
}

#[derive(Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportCookiesRequest {
    pub format: Option<String>,
    pub content: Option<String>,
    pub cookies: Option<Vec<browser::PortableCookie>>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportCookiesResponse {
    pub success: bool,
    pub browser_id: String,
    pub imported: usize,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/cookies/import",
    operation_id = "import_browser_cookies",
    summary = "Import JSON or Netscape cookies into a browser profile",
    params(("id" = String, Path, description = "Browser profile ID")),
    request_body = ImportCookiesRequest,
    responses((status = 200, description = "Cookies imported", body = ImportCookiesResponse))
)]
pub async fn import_browser_cookies(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ImportCookiesRequest>,
) -> Result<Json<ImportCookiesResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    yield_input_sync_for_profiles(&state, std::slice::from_ref(&id)).await;
    let parsed = if let Some(list) = req.cookies {
        list
    } else if let Some(ref raw) = req.content {
        let fmt = browser::CookieFormat::parse_str(req.format.as_deref().unwrap_or("json"))
            .map_err(|e| ApiError::BadRequest(e.to_string()))?;
        browser::parse_cookies(raw, fmt).map_err(|e| ApiError::BadRequest(e.to_string()))?
    } else {
        return Err(ApiError::BadRequest(
            "Either 'cookies' array or 'content' string is required".to_string(),
        ));
    };

    let id_clone = id.clone();
    let profile_runtime_version = state
        .db
        .read(move |db| {
            let profile = db
                .browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Browser '{}' not found", id_clone)))?;
            Ok(profile.runtime_version)
        })
        .await?;

    let imported = with_cdp_cookie_ws(
        &state,
        &id,
        profile_runtime_version,
        move |ws_url| async move {
            browser::import_cookies_via_cdp(&ws_url, &parsed)
                .await
                .map_err(|e| ApiError::Internal(format!("CDP cookie import failed: {}", e)))
        },
    )
    .await?;

    Ok(Json(ImportCookiesResponse {
        success: true,
        browser_id: id,
        imported,
    }))
}
