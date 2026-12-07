use crate::AppState;
use crate::core::models::settings::{BrowsersSettings, UpdateBrowsersSettingsRequest};
use axum::{Json, extract::State};

#[utoipa::path(
    tag = "Browsers",
    get,
    path = "/api/v1/browsers/settings",
    operation_id = "get_browsers_settings",
    summary = "Get current browser engine and grid settings",
    description = "Retrieves current daemon browser configuration including Grid Matrix layout and default browser launch preferences.",
    responses(
        (status = 200, description = "Current browser engine and grid settings", body = BrowsersSettings),
        (status = 500, description = "Database query error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn get_settings(
    State(state): State<AppState>,
) -> Result<Json<BrowsersSettings>, crate::core::error::ApiError> {
    let settings = state
        .db
        .read(|db| Ok(db.settings().get_settings()?))
        .await?;
    Ok(Json(settings))
}

#[utoipa::path(
    tag = "Browsers",
    put,
    path = "/api/v1/browsers/settings",
    operation_id = "update_browsers_settings",
    summary = "Overwrite browser engine and grid settings",
    description = "Replaces the browser configuration and persists new grid matrix and browser launch defaults.",
    request_body = BrowsersSettings,
    responses(
        (status = 200, description = "Browser settings replaced successfully", body = BrowsersSettings),
        (status = 400, description = "Invalid settings payload", body = crate::core::error::ApiErrorResponse),
        (status = 500, description = "Database write error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn update_settings(
    State(state): State<AppState>,
    Json(payload): Json<BrowsersSettings>,
) -> Result<Json<BrowsersSettings>, crate::core::error::ApiError> {
    let saved = payload.clone();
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
    Ok(Json(payload))
}

#[utoipa::path(
    tag = "Browsers",
    patch,
    path = "/api/v1/browsers/settings",
    operation_id = "patch_browsers_settings",
    summary = "Partially update browser engine and grid settings",
    description = "Selectively updates sections of browser settings (grid matrix rows/columns, display bounds, or browser defaults) without overwriting other properties.",
    request_body = UpdateBrowsersSettingsRequest,
    responses(
        (status = 200, description = "Browser settings patched successfully", body = BrowsersSettings),
        (status = 400, description = "Invalid patch payload", body = crate::core::error::ApiErrorResponse),
        (status = 500, description = "Database update error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn patch_settings(
    State(state): State<AppState>,
    Json(patch): Json<UpdateBrowsersSettingsRequest>,
) -> Result<Json<BrowsersSettings>, crate::core::error::ApiError> {
    let settings = state
        .db
        .write(move |db| {
            let mut settings = db.settings().get_settings()?;
            settings.apply_patch(patch);
            db.settings().save_settings(&settings)?;
            Ok(settings)
        })
        .await?;
    let _ = state
        .tx
        .send(serde_json::json!({ "type": "settings_updated" }).to_string());
    Ok(Json(settings))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::models::settings::*;
    use crate::infrastructure::db::OperonDbPool;
    use std::sync::Arc;
    use tokio::sync::broadcast;

    fn create_test_state() -> AppState {
        let (tx, _) = broadcast::channel(10);
        let db = OperonDbPool::new_in_memory().unwrap();
        let config = Arc::new(crate::config::AppConfig::load());
        AppState {
            db,
            config,
            tx,
            profile_sync: Arc::new(crate::core::ports::NoopProfileSync),
            daemon_token: None,
        }
    }

    #[tokio::test]
    async fn test_get_default_settings() {
        let state = create_test_state();
        let Json(settings) = get_settings(State(state)).await.unwrap();
        assert_eq!(settings.grid.matrix.columns, 3);
        assert_eq!(settings.grid.matrix.rows, 2);
        assert_eq!(settings.grid.display.screen_width, 1920);
        assert!(settings.grid.enabled);
    }

    #[tokio::test]
    async fn test_patch_grid_settings() {
        let state = create_test_state();
        let patch = UpdateBrowsersSettingsRequest {
            grid: Some(UpdateGridSettingsRequest {
                enabled: Some(true),
                matrix: Some(UpdateGridMatrixRequest {
                    columns: Some(4),
                    rows: Some(3),
                }),
                display: Some(UpdateDisplaySettingsRequest {
                    screen_width: Some(2560),
                    screen_height: Some(1440),
                    offset_x: None,
                    offset_y: None,
                    margin: Some(16),
                    monitor_index: Some(1),
                }),
                behavior: None,
            }),
            browser: None,
        };

        let Json(updated) = patch_settings(State(state.clone()), Json(patch))
            .await
            .unwrap();
        assert_eq!(updated.grid.matrix.columns, 4);
        assert_eq!(updated.grid.matrix.rows, 3);
        assert_eq!(updated.grid.display.screen_width, 2560);
        assert_eq!(updated.grid.display.screen_height, 1440);
        assert_eq!(updated.grid.display.margin, 16);
        assert_eq!(updated.grid.display.monitor_index, 1);

        // Verify persistence
        let Json(fetched) = get_settings(State(state)).await.unwrap();
        assert_eq!(fetched.grid.matrix.columns, 4);
        assert_eq!(fetched.grid.display.screen_width, 2560);
    }

    #[tokio::test]
    async fn test_update_full_settings() {
        let state = create_test_state();
        let mut custom = BrowsersSettings::default();
        custom.browser.default_type = "chromium".to_string();
        custom.browser.headless = true;

        let Json(saved) = update_settings(State(state.clone()), Json(custom))
            .await
            .unwrap();
        assert_eq!(saved.browser.default_type, "chromium");
        assert!(saved.browser.headless);

        let Json(fetched) = get_settings(State(state)).await.unwrap();
        assert_eq!(fetched.browser.default_type, "chromium");
        assert!(fetched.browser.headless);
    }

    #[tokio::test]
    async fn test_patch_browser_default_profile_id() {
        let state = create_test_state();
        let patch = UpdateBrowsersSettingsRequest {
            grid: None,
            browser: Some(UpdateBrowserSettingsRequest {
                default_type: None,
                default_profile_id: Some("profile_custom_99".to_string()),
                default_profiles: None,
                executable_path: None,
                headless: None,
                default_user_agent: None,
            }),
        };

        let Json(updated) = patch_settings(State(state.clone()), Json(patch))
            .await
            .unwrap();
        assert_eq!(
            updated.browser.default_profile_id.as_deref(),
            Some("profile_custom_99")
        );

        let Json(fetched) = get_settings(State(state)).await.unwrap();
        assert_eq!(
            fetched.browser.default_profile_id.as_deref(),
            Some("profile_custom_99")
        );
    }
}
