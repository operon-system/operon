use crate::AppState;
use crate::core::error::{ApiError, SystemResponse};
use crate::core::skills::validate_workspace_segment;
use crate::infrastructure::db::{WorkspaceMemoryListResponse, WorkspaceMemoryRecord};
use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(Debug, Clone, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct ListMemoryQuery {
    pub workspace_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkspaceMemoryRequest {
    pub workspace_id: String,
    pub category: Option<String>,
    pub content: String,
    pub source_thread_id: Option<String>,
    pub pinned: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateWorkspaceMemoryRequest {
    pub category: Option<String>,
    pub content: Option<String>,
    pub pinned: Option<bool>,
}

#[utoipa::path(
    tag = "Chat",
    get,
    path = "/api/v1/memory",
    operation_id = "list_workspace_memories",
    params(ListMemoryQuery),
    summary = "List bounded memory entries and character budget usage for a workspace",
    responses(
        (status = 200, description = "Workspace memory list and budget", body = WorkspaceMemoryListResponse),
        (status = 400, description = "Invalid workspace ID", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn list_workspace_memories(
    State(state): State<AppState>,
    Query(query): Query<ListMemoryQuery>,
) -> Result<Json<WorkspaceMemoryListResponse>, ApiError> {
    let workspace_id = validate_workspace_segment(&query.workspace_id)?;
    let list = state
        .db
        .read(move |db| db.memory().list_memories(&workspace_id))
        .await?;
    Ok(Json(list))
}

#[utoipa::path(
    tag = "Chat",
    post,
    path = "/api/v1/memory",
    operation_id = "create_workspace_memory",
    summary = "Save a bounded memory note in local SQLite for a workspace",
    request_body = CreateWorkspaceMemoryRequest,
    responses(
        (status = 200, description = "Saved workspace memory entry", body = WorkspaceMemoryRecord),
        (status = 400, description = "Invalid memory entry", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Workspace memory budget exceeded", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn create_workspace_memory(
    State(state): State<AppState>,
    Json(req): Json<CreateWorkspaceMemoryRequest>,
) -> Result<Json<WorkspaceMemoryRecord>, ApiError> {
    let workspace_id = validate_workspace_segment(&req.workspace_id)?;
    let created = state
        .db
        .write(move |db| {
            db.memory().create_memory(
                &workspace_id,
                req.category.as_deref(),
                &req.content,
                req.source_thread_id.as_deref(),
                req.pinned.unwrap_or(false),
            )
        })
        .await?;
    Ok(Json(created))
}

#[utoipa::path(
    tag = "Chat",
    put,
    path = "/api/v1/memory/{id}",
    operation_id = "update_workspace_memory",
    params(("id" = String, Path, description = "Workspace memory ID")),
    summary = "Update or pin a workspace memory entry in local SQLite",
    request_body = UpdateWorkspaceMemoryRequest,
    responses(
        (status = 200, description = "Updated workspace memory entry", body = WorkspaceMemoryRecord),
        (status = 404, description = "Memory entry not found", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Workspace memory budget exceeded", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn update_workspace_memory(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateWorkspaceMemoryRequest>,
) -> Result<Json<WorkspaceMemoryRecord>, ApiError> {
    let updated = state
        .db
        .write(move |db| {
            db.memory().update_memory(
                &id,
                req.category.as_deref(),
                req.content.as_deref(),
                req.pinned,
            )
        })
        .await?;
    Ok(Json(updated))
}

#[utoipa::path(
    tag = "Chat",
    delete,
    path = "/api/v1/memory/{id}",
    operation_id = "delete_workspace_memory",
    params(("id" = String, Path, description = "Workspace memory ID")),
    summary = "Delete a workspace memory entry from local SQLite",
    responses(
        (status = 200, description = "Memory entry deleted", body = SystemResponse),
        (status = 404, description = "Memory entry not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn delete_workspace_memory(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<SystemResponse>, ApiError> {
    state
        .db
        .write(move |db| {
            if !db.memory().delete_memory(&id)? {
                return Err(ApiError::NotFound(format!(
                    "Workspace memory '{id}' not found"
                )));
            }
            Ok(())
        })
        .await?;
    Ok(Json(SystemResponse {
        success: true,
        message: "Workspace memory deleted".to_string(),
    }))
}
