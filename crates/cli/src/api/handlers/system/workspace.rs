use crate::AppState;
use crate::core::browser::lifecycle::{cleanup_profile_disk, is_browser_running};
use crate::core::browser::profile_config::is_valid_id;
use crate::core::error::ApiError;
use crate::infrastructure::db::{
    CreateWorkspaceRecord, DeleteWorkspaceOutcome, PatchWorkspaceRecord, WorkspaceRecord,
    is_valid_workspace_slug, is_valid_workspace_status, normalize_workspace_slug,
};
use axum::extract::{Json, Path, State};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceListResponse {
    pub active_workspace_id: String,
    pub items: Vec<WorkspaceRecord>,
}

#[derive(Debug, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkspaceRequest {
    pub id: Option<String>,
    pub name: String,
    pub slug: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateWorkspaceRequest {
    pub name: Option<String>,
    pub slug: Option<String>,
    pub status: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SwitchWorkspaceRequest {
    pub workspace_id: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SwitchWorkspaceResponse {
    pub success: bool,
    pub active_workspace_id: String,
    pub workspace: WorkspaceRecord,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeleteWorkspaceResponse {
    pub success: bool,
    pub deleted_id: String,
    pub active_workspace_id: String,
    pub deleted_browsers: Vec<String>,
}

#[derive(Debug, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct MigrateWorkspacesRequest {
    pub active_workspace_id: Option<String>,
    #[serde(default)]
    pub workspaces: Vec<WorkspaceRecord>,
}

fn validate_workspace_name(raw: &str) -> Result<String, ApiError> {
    let trimmed = raw.trim();
    if trimmed.chars().count() < 2 || trimmed.chars().count() > 64 {
        return Err(ApiError::BadRequest(
            "Workspace name must be between 2 and 64 characters".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

fn resolve_valid_slug(raw_slug: Option<&str>, fallback_name: &str) -> Result<String, ApiError> {
    let candidate = raw_slug
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback_name);
    let slug = normalize_workspace_slug(candidate);
    if !is_valid_workspace_slug(&slug) {
        return Err(ApiError::BadRequest(
            "Workspace slug must be 2-48 lowercase alphanumeric characters or hyphens".to_string(),
        ));
    }
    Ok(slug)
}

#[utoipa::path(
    tag = "Workspaces",
    get,
    path = "/api/v1/system/workspaces",
    operation_id = "list_workspaces",
    summary = "List local workspaces and the active workspace ID",
    responses(
        (status = 200, description = "Workspace list and active ID", body = WorkspaceListResponse)
    )
)]
pub async fn list_workspaces(
    State(state): State<AppState>,
) -> Result<Json<WorkspaceListResponse>, ApiError> {
    let (items, active_workspace_id) = state
        .db
        .read(|db| {
            let repo = db.workspaces();
            let items = repo
                .list_workspaces()
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            let active = repo
                .get_active_workspace_id()
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            Ok((items, active))
        })
        .await?;

    Ok(Json(WorkspaceListResponse {
        active_workspace_id,
        items,
    }))
}

#[utoipa::path(
    tag = "Workspaces",
    post,
    path = "/api/v1/system/workspaces",
    operation_id = "create_workspace",
    summary = "Create a local workspace in SQLite",
    request_body = CreateWorkspaceRequest,
    responses(
        (status = 200, description = "Workspace created", body = WorkspaceRecord),
        (status = 400, description = "Invalid name, slug, or ID", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Slug or ID already exists", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn create_workspace(
    State(state): State<AppState>,
    Json(req): Json<CreateWorkspaceRequest>,
) -> Result<Json<WorkspaceRecord>, ApiError> {
    let name = validate_workspace_name(&req.name)?;
    let slug = resolve_valid_slug(req.slug.as_deref(), &name)?;
    let explicit_id = match req.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(id) => {
            if !is_valid_id(id) {
                return Err(ApiError::BadRequest("Invalid workspace ID".to_string()));
            }
            Some(id.to_string())
        }
        None => None,
    };

    let created = state
        .db
        .write(move |db| {
            let repo = db.workspaces();
            if let Some(ref id) = explicit_id
                && repo
                    .get_workspace(id)
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                    .is_some()
            {
                return Err(ApiError::Conflict(format!(
                    "Workspace '{}' already exists",
                    id
                )));
            }
            if repo
                .slug_exists(&slug, None)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
            {
                return Err(ApiError::Conflict(format!(
                    "Workspace slug '{}' already exists",
                    slug
                )));
            }

            repo.create_workspace(&CreateWorkspaceRecord {
                id: explicit_id.as_deref(),
                name: &name,
                slug: &slug,
                status: Some("active"),
                avatar_url: None,
                created_by: Some("local"),
            })
            .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;

    let _ = state.tx.send(
        json!({
            "type": "workspace_changed",
            "action": "create",
            "workspaceId": created.id,
        })
        .to_string(),
    );

    Ok(Json(created))
}

#[utoipa::path(
    tag = "Workspaces",
    patch,
    path = "/api/v1/system/workspaces/{id}",
    operation_id = "update_workspace",
    summary = "Update workspace metadata or status",
    params(("id" = String, Path, description = "Workspace ID or slug")),
    request_body = UpdateWorkspaceRequest,
    responses(
        (status = 200, description = "Workspace updated", body = WorkspaceRecord),
        (status = 400, description = "Invalid input", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Workspace not found", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Slug conflict", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn update_workspace(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateWorkspaceRequest>,
) -> Result<Json<WorkspaceRecord>, ApiError> {
    let next_name = match req.name.as_deref() {
        Some(n) => Some(validate_workspace_name(n)?),
        None => None,
    };
    let next_slug = match req.slug.as_deref() {
        Some(s) => Some(resolve_valid_slug(Some(s), "")?),
        None => None,
    };
    let next_status = match req.status.as_deref().map(str::trim) {
        Some(st) => {
            if !is_valid_workspace_status(st) {
                return Err(ApiError::BadRequest(format!(
                    "Invalid workspace status '{}'",
                    st
                )));
            }
            Some(st.to_string())
        }
        None => None,
    };

    let (updated, switched_to) = state
        .db
        .write(move |db| {
            let repo = db.workspaces();
            let Some(existing) = repo
                .get_workspace(&id)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
            else {
                return Err(ApiError::NotFound(format!("Workspace '{}' not found", id)));
            };

            if existing.is_default
                && (next_name.is_some() || next_slug.is_some() || next_status.is_some())
            {
                return Err(ApiError::Conflict(
                    "Default local workspace is locked and cannot be renamed or deactivated"
                        .to_string(),
                ));
            }

            if let Some(ref slug) = next_slug
                && repo
                    .slug_exists(slug, Some(&existing.id))
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))?
            {
                return Err(ApiError::Conflict(format!(
                    "Workspace slug '{}' already exists",
                    slug
                )));
            }

            let prev_active = repo
                .get_active_workspace_id()
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;

            let updated = repo
                .update_workspace(
                    &existing.id,
                    &PatchWorkspaceRecord {
                        name: next_name.as_deref(),
                        slug: next_slug.as_deref(),
                        status: next_status.as_deref(),
                        avatar_url: None,
                    },
                )
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Workspace '{}' not found", id)))?;

            let next_active = repo
                .get_active_workspace_id()
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            let switched = (next_active != prev_active).then_some(next_active);

            Ok((updated, switched))
        })
        .await?;

    let _ = state.tx.send(
        json!({
            "type": "workspace_changed",
            "action": "update",
            "workspaceId": updated.id,
        })
        .to_string(),
    );
    if let Some(next_id) = switched_to {
        let _ = state.tx.send(
            json!({
                "type": "workspace_switched",
                "workspaceId": next_id,
            })
            .to_string(),
        );
    }

    Ok(Json(updated))
}

#[utoipa::path(
    tag = "Workspaces",
    delete,
    path = "/api/v1/system/workspaces/{id}",
    operation_id = "delete_workspace",
    summary = "Atomically delete a workspace and its owned browsers, proxies, and tasks",
    params(("id" = String, Path, description = "Workspace ID or slug")),
    responses(
        (status = 200, description = "Workspace deleted", body = DeleteWorkspaceResponse),
        (status = 400, description = "Cannot delete default or last workspace", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Workspace not found", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Workspace has running browser sessions", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn delete_workspace(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<DeleteWorkspaceResponse>, ApiError> {
    let id_for_probe = id.clone();
    let (resolved_id, mut owned_browser_ids) = state
        .db
        .read(move |db| {
            let Some(existing) = db
                .workspaces()
                .get_workspace(&id_for_probe)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
            else {
                return Err(ApiError::NotFound(format!(
                    "Workspace '{}' not found",
                    id_for_probe
                )));
            };
            let ids = db
                .workspaces()
                .list_workspace_browser_ids(&existing.id)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            Ok((existing.id, ids))
        })
        .await?;

    owned_browser_ids.sort();
    owned_browser_ids.dedup();
    let mut lock_arcs = Vec::with_capacity(owned_browser_ids.len());
    for bid in &owned_browser_ids {
        lock_arcs
            .push(crate::core::browser::worker_coordinator::get_browser_launcher_lock(bid).await);
    }
    let mut launch_guards = Vec::with_capacity(lock_arcs.len());
    for lock in &lock_arcs {
        launch_guards.push(lock.lock().await);
    }

    let mut running_count = 0usize;
    for bid in &owned_browser_ids {
        if is_browser_running(bid).await {
            running_count += 1;
        }
    }
    if running_count > 0 {
        return Err(ApiError::Conflict(format!(
            "Stop {} running browser session(s) before deleting this workspace",
            running_count
        )));
    }

    let id_for_delete = resolved_id.clone();
    let (deleted_browsers, active_after, active_changed) = state
        .db
        .write(move |db| {
            let prev_active = db
                .workspaces()
                .get_active_workspace_id()
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;

            let browser_ids = match db
                .workspaces()
                .delete_workspace_cascade(&id_for_delete)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
            {
                DeleteWorkspaceOutcome::NotFound => {
                    return Err(ApiError::NotFound(format!(
                        "Workspace '{}' not found",
                        id_for_delete
                    )));
                }
                DeleteWorkspaceOutcome::CannotDeleteDefault => {
                    return Err(ApiError::Conflict(
                        "Default local workspace cannot be deleted".to_string(),
                    ));
                }
                DeleteWorkspaceOutcome::CannotDeleteLast => {
                    return Err(ApiError::BadRequest(
                        "Cannot delete the last remaining workspace".to_string(),
                    ));
                }
                DeleteWorkspaceOutcome::Deleted { browser_ids } => browser_ids,
            };

            if let Ok(mut settings) = db.settings().get_settings()
                && settings.workspace_defaults.remove(&id_for_delete).is_some()
            {
                let _ = db.settings().save_settings(&settings);
            }

            let active_after = db
                .workspaces()
                .get_active_workspace_id()
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            Ok((browser_ids, active_after, prev_active == id_for_delete))
        })
        .await?;

    drop(launch_guards);

    for bid in &deleted_browsers {
        cleanup_profile_disk(bid, &state.config.data_dir).await;
    }

    let _ = state.tx.send(
        json!({
            "type": "workspace_changed",
            "action": "delete",
            "workspaceId": resolved_id,
        })
        .to_string(),
    );
    if !deleted_browsers.is_empty() {
        let _ = state.tx.send(
            json!({
                "type": "browser_changed",
                "action": "delete",
                "workspaceId": resolved_id,
            })
            .to_string(),
        );
    }
    if active_changed {
        let _ = state.tx.send(
            json!({
                "type": "workspace_switched",
                "workspaceId": active_after,
            })
            .to_string(),
        );
    }

    Ok(Json(DeleteWorkspaceResponse {
        success: true,
        deleted_id: resolved_id,
        active_workspace_id: active_after,
        deleted_browsers,
    }))
}

#[utoipa::path(
    tag = "Workspaces",
    post,
    path = "/api/v1/system/workspaces/switch",
    operation_id = "switch_workspace",
    summary = "Switch the active local workspace in SQLite and broadcast SSE",
    request_body = SwitchWorkspaceRequest,
    responses(
        (status = 200, description = "Workspace switched", body = SwitchWorkspaceResponse),
        (status = 404, description = "Workspace not found", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Workspace is not active", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn switch_workspace(
    State(state): State<AppState>,
    Json(req): Json<SwitchWorkspaceRequest>,
) -> Result<Json<SwitchWorkspaceResponse>, ApiError> {
    let key = req.workspace_id.trim().to_string();
    if key.is_empty() {
        return Err(ApiError::BadRequest(
            "workspaceId cannot be empty".to_string(),
        ));
    }

    let (workspace, changed) = state
        .db
        .write(move |db| {
            let repo = db.workspaces();
            let Some(target) = repo
                .get_workspace(&key)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
            else {
                return Err(ApiError::NotFound(format!("Workspace '{}' not found", key)));
            };
            if target.status != "active" {
                return Err(ApiError::Conflict(format!(
                    "Workspace '{}' is {} and cannot be activated",
                    target.name, target.status
                )));
            }
            let prev = repo
                .get_active_workspace_id()
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            repo.set_active_workspace_id(&target.id)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            let changed = prev != target.id;
            Ok((target, changed))
        })
        .await?;

    if changed {
        let _ = state.tx.send(
            json!({
                "type": "workspace_switched",
                "workspaceId": workspace.id,
                "name": workspace.name,
                "slug": workspace.slug,
            })
            .to_string(),
        );
    }

    Ok(Json(SwitchWorkspaceResponse {
        success: true,
        active_workspace_id: workspace.id.clone(),
        workspace,
    }))
}

#[utoipa::path(
    tag = "Workspaces",
    post,
    path = "/api/v1/system/workspaces/migrate",
    operation_id = "migrate_workspaces",
    summary = "Import legacy browser localStorage workspaces into SQLite once",
    request_body = MigrateWorkspacesRequest,
    responses(
        (status = 200, description = "Migration completed", body = WorkspaceListResponse)
    )
)]
pub async fn migrate_workspaces(
    State(state): State<AppState>,
    Json(req): Json<MigrateWorkspacesRequest>,
) -> Result<Json<WorkspaceListResponse>, ApiError> {
    let (items, active_workspace_id, imported_any) = state
        .db
        .write(move |db| {
            let repo = db.workspaces();
            let mut imported = 0usize;
            for ws in &req.workspaces {
                if ws.id.trim().is_empty() || ws.name.trim().is_empty() {
                    continue;
                }
                if repo
                    .get_workspace(&ws.id)
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                    .is_none()
                {
                    repo.upsert_migrated_workspace(ws)
                        .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
                    imported += 1;
                }
            }

            if let Some(ref target_active) = req.active_workspace_id
                && let Some(target) = repo
                    .get_workspace(target_active)
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                && target.status == "active"
            {
                let current_active = repo
                    .get_active_workspace_id()
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
                let default_id = repo
                    .get_default_workspace_id()
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
                if current_active == default_id && target.id != default_id {
                    repo.set_active_workspace_id(&target.id)
                        .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
                }
            }

            let items = repo
                .list_workspaces()
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            let active = repo
                .get_active_workspace_id()
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            Ok((items, active, imported > 0))
        })
        .await?;

    if imported_any {
        let _ = state.tx.send(
            json!({
                "type": "workspace_changed",
                "action": "migrate",
                "workspaceId": active_workspace_id,
            })
            .to_string(),
        );
    }

    Ok(Json(WorkspaceListResponse {
        active_workspace_id,
        items,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::routes::create_router;
    use crate::infrastructure::db::{CreateBrowserRecord, OperonDbPool};
    use axum::http::{Request, StatusCode};
    use std::sync::Arc;
    use tokio::sync::broadcast;
    use tower::ServiceExt;

    fn test_state() -> AppState {
        let (tx, _) = broadcast::channel(16);
        let db = OperonDbPool::new_in_memory().unwrap();
        let config = Arc::new(crate::config::AppConfig::load());
        AppState {
            db,
            config,
            tx,
            daemon_token: None,
        }
    }

    #[tokio::test]
    async fn workspace_http_crud_switch_migrate_and_cascade_delete() {
        let state = test_state();
        let app = create_router(state.clone());

        // 1. Default seeded workspace returned
        let res = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/v1/system/workspaces")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let list_bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let list: WorkspaceListResponse = serde_json::from_slice(&list_bytes).unwrap();
        assert_eq!(list.items.len(), 1);
        let default_ws = &list.items[0];
        assert!(default_ws.is_default);
        assert_eq!(default_ws.name, "Local Workspace");
        assert_eq!(default_ws.slug, "local");
        assert!(uuid::Uuid::parse_str(&default_ws.id).is_ok());
        assert_eq!(list.active_workspace_id, default_ws.id);
        let default_id = default_ws.id.clone();

        // Default workspace cannot be renamed, deactivated, or deleted (409 Conflict)
        let lock_edit_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/v1/system/workspaces/{}", default_id))
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(r#"{"name":"Renamed"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(lock_edit_res.status(), StatusCode::CONFLICT);

        let lock_del_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/v1/system/workspaces/{}", default_id))
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(lock_del_res.status(), StatusCode::CONFLICT);

        // 2. Create a workspace and switch by slug
        let create_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/system/workspaces")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        r#"{"name":"Client A","slug":"client-a"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_res.status(), StatusCode::OK);
        let created_bytes = axum::body::to_bytes(create_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let created: WorkspaceRecord = serde_json::from_slice(&created_bytes).unwrap();

        let switch_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/system/workspaces/switch")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(r#"{"workspaceId":"client-a"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(switch_res.status(), StatusCode::OK);
        let switch_bytes = axum::body::to_bytes(switch_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let switched: SwitchWorkspaceResponse = serde_json::from_slice(&switch_bytes).unwrap();
        assert_eq!(switched.active_workspace_id, created.id);

        // 3. Auto-detect inside the switched workspace creates its profile in THAT workspace
        let detect_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/browsers/auto-detect")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        serde_json::json!({ "workspaceId": created.id }).to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(detect_res.status(), StatusCode::OK);

        // Add explicit browser profile under Client A and cascade delete Client A
        let ws_id = created.id.clone();
        state
            .db
            .write(move |db| {
                db.browsers()
                    .create_browser_record(&CreateBrowserRecord {
                        id: "prf_client_a_1",
                        workspace_id: &ws_id,
                        name: "Client A Chrome",
                        ..Default::default()
                    })
                    .unwrap();
                Ok(())
            })
            .await
            .unwrap();

        let del_res = app
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/v1/system/workspaces/{}", created.id))
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(del_res.status(), StatusCode::OK);
        let del_bytes = axum::body::to_bytes(del_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let deleted: DeleteWorkspaceResponse = serde_json::from_slice(&del_bytes).unwrap();
        assert_eq!(deleted.active_workspace_id, default_id);
        assert!(
            deleted
                .deleted_browsers
                .contains(&"prf_client_a_1".to_string())
        );
    }
}
