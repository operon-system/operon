use crate::AppState;
use crate::api::handlers::browsers::{BrowserResponse, build_browser_response};
use crate::core::browser::lifecycle::emit_browser_event;
use crate::core::browser::profile_config::is_valid_id;
use crate::core::error::ApiError;
use axum::extract::{Json, Path, Query, State};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BrowserPresetItem {
    pub id: String,
    pub label: String,
    pub os_platform: String,
    pub os_version: String,
    pub browser_brand: String,
    pub hardware_concurrency: u32,
    pub device_memory_gb: u32,
    pub screen_width: u32,
    pub screen_height: u32,
    pub device_pixel_ratio: f32,
    pub user_agent: String,
    pub sec_ch_ua: String,
    pub sec_ch_ua_platform: String,
    pub sec_ch_ua_mobile: bool,
}

#[utoipa::path(
    tag = "Browsers",
    get,
    path = "/api/v1/browsers/presets",
    operation_id = "list_browser_presets",
    summary = "List coherent antidetect hardware/OS presets",
    responses((status = 200, description = "Preset catalog", body = Vec<BrowserPresetItem>))
)]
pub async fn list_browser_presets() -> Json<Vec<BrowserPresetItem>> {
    let list = browser::BrowserPreset::catalog()
        .into_iter()
        .map(|s| BrowserPresetItem {
            id: s.id.to_string(),
            label: s.label.to_string(),
            os_platform: s.os_platform.to_string(),
            os_version: s.os_version.to_string(),
            browser_brand: s.browser_brand.to_string(),
            hardware_concurrency: s.hardware_concurrency,
            device_memory_gb: s.device_memory_gb,
            screen_width: s.screen_width,
            screen_height: s.screen_height,
            device_pixel_ratio: s.device_pixel_ratio,
            user_agent: s.user_agent.to_string(),
            sec_ch_ua: s.sec_ch_ua.to_string(),
            sec_ch_ua_platform: s.sec_ch_ua_platform.to_string(),
            sec_ch_ua_mobile: s.sec_ch_ua_mobile,
        })
        .collect();
    Json(list)
}

#[derive(Deserialize, IntoParams, Default)]
#[serde(rename_all = "camelCase")]
pub struct ListTrashQuery {
    pub workspace_id: Option<String>,
    pub scope: Option<String>,
}

#[utoipa::path(
    tag = "Browsers",
    get,
    path = "/api/v1/browsers/trash",
    operation_id = "list_trashed_browsers",
    summary = "List soft-deleted browser profiles in Trash",
    params(ListTrashQuery),
    responses((status = 200, description = "Trashed profiles", body = Vec<BrowserResponse>))
)]
pub async fn list_trashed_browsers(
    State(state): State<AppState>,
    Query(query): Query<ListTrashQuery>,
) -> Result<Json<Vec<BrowserResponse>>, ApiError> {
    let ws_owned = if query.scope.as_deref() == Some("all") {
        None
    } else {
        query
            .workspace_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let (items, settings) = state
        .db
        .read(move |db| {
            let rows = db
                .browsers()
                .list_trashed_browsers(ws_owned.as_deref())
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            let settings = db.settings().get_settings().unwrap_or_default();
            Ok((rows, settings))
        })
        .await?;
    Ok(Json(
        items
            .into_iter()
            .map(|p| {
                build_browser_response(p, &settings, false, None, None, &state.config.data_dir)
            })
            .collect(),
    ))
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/restore",
    operation_id = "restore_browser",
    summary = "Restore a soft-deleted browser profile from Trash",
    params(("id" = String, Path, description = "Browser profile ID")),
    responses(
        (status = 200, description = "Restored profile", body = BrowserResponse),
        (status = 404, description = "Not found in Trash", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn restore_browser(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<BrowserResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    let id_clone = id.clone();
    let (restored, settings) = state
        .db
        .write(move |db| {
            let affected = db
                .browsers()
                .restore_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            if affected == 0 {
                return Err(ApiError::NotFound(format!(
                    "Browser '{}' not found in Trash",
                    id_clone
                )));
            }
            let rec = db
                .browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Browser '{}' missing", id_clone)))?;
            let settings = db.settings().get_settings().unwrap_or_default();
            Ok((rec, settings))
        })
        .await?;
    emit_browser_event(&state, "restore", &id, &restored.workspace_id, None);
    Ok(Json(build_browser_response(
        restored,
        &settings,
        false,
        None,
        None,
        &state.config.data_dir,
    )))
}
