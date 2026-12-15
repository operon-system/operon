use super::types::{
    BrowserResponse, build_browser_response_async, emit_browser_event, is_browser_running,
};
use crate::AppState;
use crate::core::browser::archive::get_browsers_base_path;
use crate::core::browser::profile_config::{
    is_valid_id, validate_name, validate_optional_workspace_id,
};
use crate::core::error::ApiError;
use crate::infrastructure::db::CreateBrowserRecord;
use axum::extract::{Json, Path, State};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

fn copy_dir_recursive_skip_locks(
    src: &std::path::Path,
    dst: &std::path::Path,
) -> std::io::Result<()> {
    const LOCK_FILES: &[&str] = &[
        "SingletonLock",
        "SingletonSocket",
        "SingletonCookie",
        "lockfile",
    ];
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let file_name = entry.file_name();
        let name_str = file_name.to_string_lossy();
        if LOCK_FILES.iter().any(|&lock| lock == name_str) {
            continue;
        }
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        let src_path = entry.path();
        let dst_path = dst.join(&file_name);
        if file_type.is_dir() {
            copy_dir_recursive_skip_locks(&src_path, &dst_path)?;
        } else if file_type.is_file() {
            std::fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

#[derive(Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct CloneBrowserRequest {
    pub new_id: Option<String>,
    pub name: Option<String>,
    pub target_workspace_id: Option<String>,
    pub preserve_seed: Option<bool>,
    pub copy_storage: Option<bool>,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/clone",
    operation_id = "clone_browser",
    summary = "Duplicate or copy browser profile",
    description = "Clones profile metadata (with a fresh fingerprint seed by default) into the same or another workspace.",
    params(
        ("id" = String, Path, description = "Source browser profile identifier")
    ),
    request_body = CloneBrowserRequest,
    responses(
        (status = 200, description = "Cloned browser profile", body = BrowserResponse),
        (status = 400, description = "Invalid browser ID or target workspace", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Source browser profile not found", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Target ID exists or source is running while copyStorage requested", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn clone_browser(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<CloneBrowserRequest>,
) -> Result<Json<BrowserResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    let id_clone = id.clone();
    let source = state
        .db
        .read(move |db| {
            db.browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Browser '{}' not found", id_clone)))
        })
        .await?;

    if req.copy_storage.unwrap_or(false) && is_browser_running(&id).await {
        return Err(ApiError::Conflict(format!(
            "Stop browser '{}' before cloning its session storage",
            id
        )));
    }

    let target_workspace = match validate_optional_workspace_id(req.target_workspace_id.as_deref())?
    {
        Some(t) => t,
        None => source.workspace_id.clone(),
    };
    let clone_id = match req
        .new_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(custom) => custom.to_string(),
        None => format!(
            "{}_copy_{}",
            id,
            &uuid::Uuid::new_v4().simple().to_string()[..6]
        ),
    };
    if !is_valid_id(&clone_id) {
        return Err(ApiError::BadRequest(
            "Invalid target browser ID".to_string(),
        ));
    }
    let clone_name = match req.name {
        Some(ref raw) => validate_name(raw)?,
        None => format!("{} (Copy)", source.name),
    };

    let mut fp = source.fingerprint_config.clone();
    if !req.preserve_seed.unwrap_or(false) {
        fp.seed = Some(
            u32::from_le_bytes(
                uuid::Uuid::new_v4().as_bytes()[..4]
                    .try_into()
                    .unwrap_or([1, 2, 3, 4]),
            )
            .max(1000),
        );
    }

    let copy_storage = req.copy_storage.unwrap_or(false);
    let source_workspace = source.workspace_id.clone();
    let clone_id_write = clone_id.clone();
    let target_ws_write = target_workspace.clone();
    let (cloned, settings, resolved_target_ws) = state
        .db
        .write(move |db| {
            let ws_rec = db
                .workspaces()
                .get_workspace(&target_ws_write)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| {
                    ApiError::NotFound(format!("Workspace '{}' not found", target_ws_write))
                })?;

            if db
                .browsers()
                .get_browser(&clone_id_write)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .is_some()
            {
                return Err(ApiError::Conflict(format!(
                    "Browser '{}' already exists",
                    clone_id_write
                )));
            }

            let exts = source.extensions.unwrap_or_default();
            let cloned_proxy_id = if ws_rec.id == source_workspace {
                source.proxy_id.as_deref()
            } else {
                None
            };
            db.browsers()
                .create_browser_record(&CreateBrowserRecord {
                    id: &clone_id_write,
                    workspace_id: &ws_rec.id,
                    name: &clone_name,
                    group_name: source.group_name.as_deref(),
                    tags: Some(&source.tags),
                    user_agent: source.user_agent.as_deref(),
                    timezone: source.timezone.as_deref(),
                    proxy: source.proxy.as_deref(),
                    proxy_id: cloned_proxy_id,
                    extensions: Some(&exts),
                    fingerprint_config: Some(&fp),
                    startup_flags: Some(&source.startup_flags),
                    startup_urls: Some(&source.startup_urls),
                    runtime_version: source.runtime_version.as_deref(),
                })
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;

            let rec = db
                .browsers()
                .get_browser(&clone_id_write)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::DatabaseError("Cloned row missing".to_string()))?;
            let settings = db.settings().get_settings().unwrap_or_default();
            Ok((rec, settings, ws_rec.id))
        })
        .await?;

    if copy_storage {
        let base_rel = get_browsers_base_path(&state.config.data_dir).await;
        let data_src = std::path::PathBuf::from(&state.config.data_dir)
            .join(&base_rel)
            .join(&id);
        let ssot_src = browser::BrowserProfile::default_profiles_dir().join(&id);
        let src_opt = if data_src.is_dir() {
            Some(data_src)
        } else if ssot_src.is_dir() {
            Some(ssot_src)
        } else {
            None
        };

        if let Some(src_dir) = src_opt {
            let dst_dir = std::path::PathBuf::from(&state.config.data_dir)
                .join(&base_rel)
                .join(&clone_id);
            let dst_for_copy = dst_dir.clone();
            let copy_res = tokio::task::spawn_blocking(move || {
                copy_dir_recursive_skip_locks(&src_dir, &dst_for_copy)
            })
            .await;

            let failed = match copy_res {
                Ok(Ok(())) => None,
                Ok(Err(e)) => Some(format!("Failed to copy profile storage: {e}")),
                Err(e) => Some(format!("Profile storage copy task failed: {e}")),
            };
            if let Some(err_msg) = failed {
                let _ = tokio::fs::remove_dir_all(&dst_dir).await;
                let rollback_id = clone_id.clone();
                let _ = state
                    .db
                    .write(move |db| {
                        let _ = db.browsers().delete_browser_checked(&rollback_id);
                        Ok(())
                    })
                    .await;
                return Err(ApiError::Internal(err_msg));
            }
        }
    }

    emit_browser_event(&state, "create", &clone_id, &resolved_target_ws, None);
    Ok(Json(
        build_browser_response_async(
            cloned,
            settings,
            false,
            None,
            None,
            state.config.data_dir.clone(),
        )
        .await,
    ))
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MoveBrowserRequest {
    pub target_workspace_id: String,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/move",
    operation_id = "move_browser_workspace",
    summary = "Move browser profile across workspaces",
    description = "Reassigns a stopped browser profile to another workspace.",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier")
    ),
    request_body = MoveBrowserRequest,
    responses(
        (status = 200, description = "Browser moved to target workspace", body = BrowserResponse),
        (status = 400, description = "Invalid browser ID or target workspaceId", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Browser profile not found", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Cannot move a running browser profile", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn move_browser(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<MoveBrowserRequest>,
) -> Result<Json<BrowserResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }
    if req.target_workspace_id.trim().is_empty() {
        return Err(ApiError::BadRequest(
            "targetWorkspaceId is required".to_string(),
        ));
    }
    let target_workspace = validate_optional_workspace_id(Some(&req.target_workspace_id))?
        .ok_or_else(|| ApiError::BadRequest("targetWorkspaceId is required".to_string()))?;

    if is_browser_running(&id).await {
        return Err(ApiError::Conflict(format!(
            "Stop browser '{}' before moving it to another workspace",
            id
        )));
    }

    let id_clone = id.clone();
    let target_ws_clone = target_workspace.clone();
    let (moved, old_workspace, resolved_target_ws, settings, unlinked_tasks) = state
        .db
        .write(move |db| {
            let target_ws_rec = db
                .workspaces()
                .get_workspace(&target_ws_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| {
                    ApiError::NotFound(format!("Workspace '{}' not found", target_ws_clone))
                })?;

            let existing = db
                .browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Browser '{}' not found", id_clone)))?;
            let old_workspace = existing.workspace_id.clone();

            db.browsers()
                .move_browser_workspace(&id_clone, &target_ws_rec.id)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;

            let unlinked_tasks = if old_workspace == target_ws_rec.id {
                0
            } else {
                db.tasks()
                    .unlink_browser_outside_workspace(&id_clone, &target_ws_rec.id)
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))?
            };

            let mut settings = db.settings().get_settings().unwrap_or_default();
            if old_workspace != target_ws_rec.id
                && settings.get_default_profile_for(&old_workspace) == Some(id_clone.as_str())
            {
                settings.set_default_profile_for(&old_workspace, None);
                let _ = db.settings().save_settings(&settings);
            }

            let updated = db
                .browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Browser '{}' not found", id_clone)))?;
            Ok((
                updated,
                old_workspace,
                target_ws_rec.id,
                settings,
                unlinked_tasks,
            ))
        })
        .await?;

    if unlinked_tasks > 0 {
        let _ = state.tx.send(
            json!({
                "type": "task_changed",
                "action": "unlink_on_move",
                "browserId": id,
            })
            .to_string(),
        );
    }
    emit_browser_event(
        &state,
        "move",
        &id,
        &resolved_target_ws,
        Some(json!({ "sourceWorkspaceId": old_workspace })),
    );
    Ok(Json(
        build_browser_response_async(
            moved,
            settings,
            false,
            None,
            None,
            state.config.data_dir.clone(),
        )
        .await,
    ))
}

#[derive(Serialize, Deserialize, ToSchema, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UnbindBrowserResponse {
    pub success: bool,
    pub message: String,
    pub id: String,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/unbind",
    operation_id = "unbind_browser",
    summary = "Reset local session lock state for a browser profile",
    description = "Clears stale local session lock metadata after ensuring the profile is stopped.",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier")
    ),
    responses(
        (status = 200, description = "Profile lease unbound", body = UnbindBrowserResponse),
        (status = 400, description = "Invalid browser ID", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Browser profile not found", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Cannot unbind an actively running browser session", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn unbind_browser(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<UnbindBrowserResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    let id_clone = id.clone();
    let profile = state
        .db
        .read(move |db| {
            db.browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Browser '{}' not found", id_clone)))
        })
        .await?;

    if is_browser_running(&id).await {
        return Err(ApiError::Conflict(format!(
            "Stop browser '{}' before unbinding its device lease",
            id
        )));
    }

    emit_browser_event(&state, "unbind", &id, &profile.workspace_id, None);

    Ok(Json(UnbindBrowserResponse {
        success: true,
        message: format!("Unbound local lease state for '{}'", id),
        id,
    }))
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SetDefaultBrowserResponse {
    pub success: bool,
    pub message: String,
    pub workspace_id: String,
    pub default_profile_id: String,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/set-default",
    operation_id = "set_default_browser",
    summary = "Set default browser profile for its workspace",
    description = "Updates per-workspace default browser profile in gateway settings.",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier")
    ),
    responses(
        (status = 200, description = "Default browser updated successfully", body = SetDefaultBrowserResponse),
        (status = 400, description = "Invalid browser ID", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Browser profile not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn set_default_browser(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<SetDefaultBrowserResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    let id_clone = id.clone();
    let workspace_id = state
        .db
        .write(move |db| {
            let existing = db
                .browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;

            let workspace_id = match existing {
                Some(b) => b.workspace_id,
                None if id_clone == "default" => db
                    .workspaces()
                    .get_active_workspace_id()
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))?,
                None => {
                    return Err(ApiError::NotFound(format!(
                        "Browser profile '{}' not found",
                        id_clone
                    )));
                }
            };

            let mut settings = db.settings().get_settings().unwrap_or_default();
            settings.set_default_profile_for(&workspace_id, Some(id_clone));
            db.settings()
                .save_settings(&settings)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            Ok(workspace_id)
        })
        .await?;

    let _ = state.tx.send(
        json!({
            "type": "settings_updated",
            "workspaceId": workspace_id,
            "default_profile_id": id
        })
        .to_string(),
    );

    Ok(Json(SetDefaultBrowserResponse {
        success: true,
        message: format!("Profile '{}' set as default browser", id),
        workspace_id,
        default_profile_id: id,
    }))
}
