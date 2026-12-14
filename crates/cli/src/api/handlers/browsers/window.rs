use crate::AppState;
use crate::core::browser::launch::{WorkAreaBounds, apply_work_area_bounds};
use crate::core::browser::manager::browser_registry;
use crate::core::browser::profile_config::is_valid_id;
use crate::core::error::ApiError;
use axum::body::Bytes;
use axum::extract::{Json, Path, State};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Deserialize, ToSchema, Default, Clone)]
#[serde(rename_all = "camelCase")]
/// Optional host display work-area bounds reported by UI (`screen.avail*`).
pub struct GridWorkArea {
    pub screen_width: Option<u32>,
    pub screen_height: Option<u32>,
    pub offset_x: Option<i32>,
    pub offset_y: Option<i32>,
}

impl From<&GridWorkArea> for WorkAreaBounds {
    fn from(wa: &GridWorkArea) -> Self {
        Self {
            screen_width: wa.screen_width,
            screen_height: wa.screen_height,
            offset_x: wa.offset_x,
            offset_y: wa.offset_y,
        }
    }
}

impl From<GridWorkArea> for WorkAreaBounds {
    fn from(wa: GridWorkArea) -> Self {
        Self {
            screen_width: wa.screen_width,
            screen_height: wa.screen_height,
            offset_x: wa.offset_x,
            offset_y: wa.offset_y,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TileBrowserWindowsRequest {
    pub work_area: Option<GridWorkArea>,
    pub enabled: Option<bool>,
    pub mode: Option<String>,
    pub columns: Option<u32>,
    pub rows: Option<u32>,
    pub margin: Option<u32>,
    pub scale_factor: Option<f64>,
    pub monitor_index: Option<u32>,
    pub persist: Option<bool>,
    pub browser_ids: Option<Vec<String>>,
    pub window_state: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FocusBrowserResponse {
    pub status: String,
    pub message: String,
    pub browser_id: String,
    pub target_id: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TileBrowserWindowsResponse {
    pub tiled: usize,
    pub failed: usize,
    pub skipped_no_cdp: usize,
    pub columns: u32,
    pub rows: u32,
    pub mode: String,
}

fn apply_tile_overrides(
    grid: &mut crate::core::models::settings::GridSettings,
    req: &TileBrowserWindowsRequest,
) -> Result<(), ApiError> {
    let work_area = req.work_area.as_ref().map(WorkAreaBounds::from);
    apply_work_area_bounds(grid, work_area.as_ref());
    if let Some(enabled) = req.enabled {
        grid.enabled = enabled;
    }
    if let Some(ref raw_mode) = req.mode {
        grid.mode = raw_mode.clone();
    }
    if let Some(cols) = req.columns {
        grid.matrix.columns = cols;
    }
    if let Some(rows) = req.rows {
        grid.matrix.rows = rows;
    }
    if let Some(margin) = req.margin {
        grid.display.margin = margin;
    }
    if let Some(scale) = req.scale_factor {
        grid.behavior.scale_factor = scale;
    }
    if let Some(mon_idx) = req.monitor_index {
        grid.display.monitor_index = mon_idx;
    }
    grid.normalize_and_validate().map_err(ApiError::BadRequest)
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/focus",
    operation_id = "focus_browser",
    summary = "Restore and bring a running browser session window to the front",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier")
    ),
    responses(
        (status = 200, description = "Browser window focused", body = FocusBrowserResponse),
        (status = 400, description = "Invalid browser ID", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Browser profile not found", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Browser session is not running", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn focus_browser(
    State(state): State<AppState>,
    Path(browser_id): Path<String>,
) -> Result<Json<FocusBrowserResponse>, ApiError> {
    if !is_valid_id(&browser_id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    let id_for_db = browser_id.clone();
    let exists = state
        .db
        .read(move |db| Ok(db.browsers().get_browser(&id_for_db)?))
        .await?
        .is_some();
    if !exists {
        return Err(ApiError::NotFound("Browser profile not found".to_string()));
    }

    let (pid_opt, ws_url_opt) = {
        let reg = browser_registry().read().await;
        let sessions = crate::core::browser::manager::browser_sessions()
            .read()
            .await;
        let sess = sessions.get(&browser_id);
        let pid = reg
            .get(&browser_id)
            .copied()
            .or_else(|| sess.map(|s| s.pid));
        let ws_url = sess.map(|s| s.ws_url.clone());
        (pid, ws_url)
    };

    if pid_opt.is_none() && ws_url_opt.is_none() {
        return Err(ApiError::Conflict(
            "Browser session is not running".to_string(),
        ));
    }

    let target_id = browser::focus_browser_window(ws_url_opt.as_deref(), pid_opt)
        .await
        .map_err(ApiError::Internal)?;

    browser::touch_session_activity(&browser_id).await;

    Ok(Json(FocusBrowserResponse {
        status: "success".to_string(),
        message: "Browser window focused".to_string(),
        browser_id,
        target_id,
    }))
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/grid/tile",
    operation_id = "tile_browser_windows",
    summary = "Arrange running browser windows across screen grid cells via CDP",
    request_body = TileBrowserWindowsRequest,
    responses(
        (status = 200, description = "Running windows arranged inside window grid", body = TileBrowserWindowsResponse),
        (status = 400, description = "Invalid browser IDs or window state", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn tile_browser_windows(
    State(state): State<AppState>,
    body: Bytes,
) -> Result<Json<TileBrowserWindowsResponse>, ApiError> {
    let req: TileBrowserWindowsRequest = if body.is_empty() {
        TileBrowserWindowsRequest::default()
    } else {
        serde_json::from_slice::<TileBrowserWindowsRequest>(&body)
            .map_err(|e| ApiError::BadRequest(format!("Invalid JSON payload: {e}")))?
    };

    let normalized_state = match req.window_state.as_deref().map(str::trim) {
        None | Some("") | Some("normal") => "normal",
        Some("minimized") => "minimized",
        Some(other) => {
            return Err(ApiError::BadRequest(format!(
                "Unsupported windowState '{other}'; expected 'normal' or 'minimized'"
            )));
        }
    };

    let filter_ids = match req.browser_ids.as_ref() {
        Some(ids) => {
            let mut set = std::collections::HashSet::with_capacity(ids.len());
            for id in ids {
                if !is_valid_id(id) {
                    return Err(ApiError::BadRequest(format!("Invalid browser ID '{id}'")));
                }
                set.insert(id.clone());
            }
            Some(set)
        }
        None => None,
    };

    let mut settings = state
        .db
        .read(|db| Ok(db.settings().get_settings().unwrap_or_default()))
        .await?;
    apply_tile_overrides(&mut settings.grid, &req)?;

    if req.persist == Some(true) {
        settings
            .normalize_and_validate()
            .map_err(ApiError::BadRequest)?;
        let saved = settings.clone();
        state
            .db
            .write(move |db| {
                db.settings().save_settings(&saved)?;
                Ok(())
            })
            .await?;
        let _ = state
            .tx
            .send(serde_json::json!({ "type": "settings_updated" }).to_string());
    }

    let outcome = if normalized_state == "minimized" {
        crate::core::browser::admission::minimize_live_grid_windows(filter_ids.as_ref()).await
    } else {
        crate::core::browser::admission::teleport_live_grid_windows_filtered(
            &settings.grid,
            filter_ids.as_ref(),
        )
        .await
    };

    Ok(Json(TileBrowserWindowsResponse {
        tiled: outcome.tiled,
        failed: outcome.failed,
        skipped_no_cdp: outcome.skipped_no_cdp,
        columns: outcome.dimensions.0,
        rows: outcome.dimensions.1,
        mode: if normalized_state == "minimized" {
            "minimized".to_string()
        } else {
            settings.grid.mode
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::handlers::browsers::session::tests::create_test_state;

    #[tokio::test]
    async fn focus_browser_validates_existence_and_running_state() {
        let state = create_test_state();
        let missing_err = focus_browser(State(state.clone()), Path("prf_missing".to_string()))
            .await
            .unwrap_err();
        assert!(matches!(missing_err, ApiError::NotFound(_)));

        state
            .db
            .write(|db| {
                db.browsers()
                    .create_browser_record(&crate::infrastructure::db::CreateBrowserRecord {
                        id: "prf_stopped_focus",
                        workspace_id: "local-default",
                        name: "Stopped Profile",
                        ..Default::default()
                    })
                    .unwrap();
                Ok(())
            })
            .await
            .unwrap();

        let stopped_err = focus_browser(State(state), Path("prf_stopped_focus".to_string()))
            .await
            .unwrap_err();
        assert!(matches!(stopped_err, ApiError::Conflict(_)));
    }

    #[tokio::test]
    async fn tile_browser_windows_validates_filter_ids_and_window_state() {
        let state = create_test_state();
        let bad_state_err = tile_browser_windows(
            State(state.clone()),
            Bytes::from_static(br#"{"windowState":"invalid_state"}"#),
        )
        .await
        .unwrap_err();
        assert!(matches!(bad_state_err, ApiError::BadRequest(_)));

        let bad_id_err = tile_browser_windows(
            State(state.clone()),
            Bytes::from_static(br#"{"browserIds":["../bad"]}"#),
        )
        .await
        .unwrap_err();
        assert!(matches!(bad_id_err, ApiError::BadRequest(_)));

        let ok_res = tile_browser_windows(
            State(state),
            Bytes::from_static(br#"{"browserIds":["prf_none"],"windowState":"minimized"}"#),
        )
        .await
        .unwrap();
        assert_eq!(ok_res.0.tiled, 0);
        assert_eq!(ok_res.0.mode, "minimized");
    }
}
