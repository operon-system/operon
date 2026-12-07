use crate::AppState;
use crate::core::browser::profile_config::sanitize_startup_flags;
use crate::core::error::ApiError;
use crate::core::models::settings::{BrowsersSettings, UpdateBrowsersSettingsRequest};
use axum::{Json, extract::State};

fn finalize_settings(mut settings: BrowsersSettings) -> Result<BrowsersSettings, ApiError> {
    settings
        .normalize_and_validate()
        .map_err(ApiError::BadRequest)?;
    settings.engine.extra_flags = sanitize_startup_flags(&settings.engine.extra_flags)?;
    Ok(settings)
}

#[utoipa::path(
    tag = "Browsers",
    get,
    path = "/api/v1/browsers/settings",
    operation_id = "get_browsers_settings",
    summary = "Get browser engine, hardware guard, and grid settings",
    description = "Returns the current browser engine configuration, hardware safety limits, grid matrix layout, network defaults, and lifecycle rules.",
    responses(
        (status = 200, description = "Current browser settings", body = BrowsersSettings),
        (status = 500, description = "Database query error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn get_settings(
    State(state): State<AppState>,
) -> Result<Json<BrowsersSettings>, ApiError> {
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
    summary = "Overwrite browser settings",
    description = "Validates and persists full browser engine, resource guard, grid, optimization, network, and lifecycle settings.",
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
) -> Result<Json<BrowsersSettings>, ApiError> {
    let validated = finalize_settings(payload)?;
    let saved = validated.clone();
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
    Ok(Json(validated))
}

#[utoipa::path(
    tag = "Browsers",
    patch,
    path = "/api/v1/browsers/settings",
    operation_id = "patch_browsers_settings",
    summary = "Partially update browser settings",
    description = "Selectively updates browser settings sections without overwriting other properties.",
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
) -> Result<Json<BrowsersSettings>, ApiError> {
    let existing = state
        .db
        .read(|db| Ok(db.settings().get_settings()?))
        .await?;
    let mut candidate = existing;
    candidate.apply_patch(patch);
    let validated = finalize_settings(candidate)?;
    let saved = validated.clone();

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
    Ok(Json(validated))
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
        assert_eq!(settings.engine.engine_type, "chromium");
        assert_eq!(settings.resources.min_free_memory_mb, 1024);
        assert_eq!(settings.resources.max_cpu_percent, 90);
        assert_eq!(settings.grid.matrix.columns, 3);
        assert_eq!(settings.grid.matrix.rows, 2);
        assert_eq!(settings.grid.display.screen_width, 1920);
        assert!(settings.grid.enabled);
    }

    #[tokio::test]
    async fn test_patch_grid_and_resources_settings() {
        let state = create_test_state();
        let patch = UpdateBrowsersSettingsRequest {
            resources: Some(UpdateResourceSettingsRequest {
                cpu_threads: Some(4),
                max_concurrent_sessions: Some(6),
                min_free_memory_mb: Some(2048),
                max_cpu_percent: Some(85),
                launch_stagger_ms: Some(750),
                js_heap_limit_mb: Some(1024),
            }),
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
            ..Default::default()
        };

        let Json(updated) = patch_settings(State(state.clone()), Json(patch))
            .await
            .unwrap();
        assert_eq!(updated.resources.cpu_threads, 4);
        assert_eq!(updated.resources.max_concurrent_sessions, 6);
        assert_eq!(updated.grid.matrix.columns, 4);
        assert_eq!(updated.grid.display.screen_width, 2560);

        let Json(fetched) = get_settings(State(state)).await.unwrap();
        assert_eq!(fetched.resources.cpu_threads, 4);
        assert_eq!(fetched.grid.matrix.columns, 4);
        assert_eq!(fetched.grid.display.screen_width, 2560);
    }

    #[tokio::test]
    async fn test_rejects_locked_engine_type_override_or_unsafe_flag() {
        let state = create_test_state();
        let bad_engine = UpdateBrowsersSettingsRequest {
            engine: Some(UpdateEngineSettingsRequest {
                engine_type: Some("edge".to_string()),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(
            patch_settings(State(state.clone()), Json(bad_engine))
                .await
                .is_err()
        );

        let bad_flag = UpdateBrowsersSettingsRequest {
            engine: Some(UpdateEngineSettingsRequest {
                extra_flags: Some(vec!["--no-sandbox".to_string()]),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert!(patch_settings(State(state), Json(bad_flag)).await.is_err());
    }
}
