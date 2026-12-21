use crate::AppState;
use crate::core::error::{ApiError, SystemResponse};
use crate::infrastructure::db::{
    ChatEngineSettingsRecord, ChatRecallMatch, StoredChatThreadSummary,
};
use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChatWorkspaceStateResponse {
    pub active_thread_id: Option<String>,
    pub checkpoints_by_thread: std::collections::BTreeMap<String, Vec<serde_json::Value>>,
    pub settings: ChatEngineSettingsRecord,
    pub threads: Vec<StoredChatThreadSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateChatWorkspaceRequest {
    pub active_thread_id: Option<String>,
    pub settings: Option<ChatEngineSettingsRecord>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SaveChatThreadStateRequest {
    pub state: serde_json::Value,
    pub title: Option<String>,
    pub workspace_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct RecallChatQuery {
    pub q: String,
    pub workspace_id: Option<String>,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChatRecallResponse {
    pub matches: Vec<ChatRecallMatch>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChatThreadStateResponse {
    pub state: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AddChatCheckpointRequest {
    pub entry: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChatCheckpointsResponse {
    pub checkpoints: Vec<serde_json::Value>,
}

#[utoipa::path(
    tag = "Chat",
    get,
    path = "/api/v1/chat/workspace",
    operation_id = "get_chat_workspace",
    summary = "Load persisted chat threads, checkpoints, active thread, and AI settings from SQLite",
    responses(
        (status = 200, description = "Chat workspace state", body = ChatWorkspaceStateResponse),
        (status = 500, description = "Database query error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn get_chat_workspace(
    State(state): State<AppState>,
) -> Result<Json<ChatWorkspaceStateResponse>, ApiError> {
    let secret_store = crate::core::secrets::SecretStore::for_data_dir(&state.config.data_dir);
    let data = state
        .db
        .read(move |db| {
            let repo = db.chat();
            let mut settings = repo.get_engine_settings()?;
            if !settings.api_key.is_empty() {
                settings.api_key = secret_store.unseal_value(&settings.api_key).map_err(|e| {
                    ApiError::Internal(format!("Failed to decrypt chat API key: {e}"))
                })?;
            }
            Ok(ChatWorkspaceStateResponse {
                active_thread_id: repo.get_active_thread_id()?,
                checkpoints_by_thread: repo.list_checkpoints()?,
                settings,
                threads: repo.list_threads()?,
            })
        })
        .await?;
    Ok(Json(data))
}

#[utoipa::path(
    tag = "Chat",
    put,
    path = "/api/v1/chat/workspace",
    operation_id = "update_chat_workspace",
    summary = "Update active chat thread or AI engine settings in SQLite",
    request_body = UpdateChatWorkspaceRequest,
    responses(
        (status = 200, description = "Updated chat metadata", body = SystemResponse),
        (status = 500, description = "Database write error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn update_chat_workspace(
    State(state): State<AppState>,
    Json(req): Json<UpdateChatWorkspaceRequest>,
) -> Result<Json<SystemResponse>, ApiError> {
    let secret_store = crate::core::secrets::SecretStore::for_data_dir(&state.config.data_dir);
    state
        .db
        .write(move |db| {
            let repo = db.chat();
            if let Some(active) = req.active_thread_id {
                repo.set_active_thread_id(&active)?;
            }
            if let Some(mut settings) = req.settings {
                if !settings.api_key.is_empty() {
                    settings.api_key = secret_store.seal_value(&settings.api_key).map_err(|e| {
                        ApiError::Internal(format!("Failed to encrypt chat API key: {e}"))
                    })?;
                }
                repo.set_engine_settings(&settings)?;
            }
            Ok(())
        })
        .await?;
    Ok(Json(SystemResponse {
        success: true,
        message: "Chat workspace saved".to_string(),
    }))
}

#[utoipa::path(
    tag = "Chat",
    post,
    path = "/api/v1/chat/threads",
    operation_id = "create_chat_thread",
    summary = "Create or update a chat thread summary in SQLite",
    request_body = StoredChatThreadSummary,
    responses(
        (status = 200, description = "Created chat thread", body = StoredChatThreadSummary),
        (status = 500, description = "Database write error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn create_chat_thread(
    State(state): State<AppState>,
    Json(summary): Json<StoredChatThreadSummary>,
) -> Result<Json<StoredChatThreadSummary>, ApiError> {
    let saved = summary.clone();
    state
        .db
        .write(move |db| {
            db.chat().create_thread(&summary)?;
            Ok(())
        })
        .await?;
    Ok(Json(saved))
}

#[utoipa::path(
    tag = "Chat",
    get,
    path = "/api/v1/chat/threads/{id}",
    operation_id = "get_chat_thread_state",
    params(("id" = String, Path, description = "Chat thread ID")),
    summary = "Load persisted TanStack AI message state for a thread from SQLite",
    responses(
        (status = 200, description = "Thread persisted state", body = ChatThreadStateResponse),
        (status = 500, description = "Database query error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn get_chat_thread_state(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ChatThreadStateResponse>, ApiError> {
    let thread_state = state
        .db
        .read(move |db| Ok(db.chat().get_thread_state(&id)?))
        .await?;
    Ok(Json(ChatThreadStateResponse {
        state: thread_state,
    }))
}

#[utoipa::path(
    tag = "Chat",
    put,
    path = "/api/v1/chat/threads/{id}",
    operation_id = "save_chat_thread_state",
    params(("id" = String, Path, description = "Chat thread ID")),
    summary = "Save persisted TanStack AI message state for a thread in SQLite",
    request_body = SaveChatThreadStateRequest,
    responses(
        (status = 200, description = "Thread state saved", body = SystemResponse),
        (status = 500, description = "Database write error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn save_chat_thread_state(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<SaveChatThreadStateRequest>,
) -> Result<Json<SystemResponse>, ApiError> {
    state
        .db
        .write(move |db| {
            db.chat().save_thread_state(
                &id,
                &req.state,
                req.title.as_deref(),
                req.workspace_id.as_deref(),
            )?;
            Ok(())
        })
        .await?;
    Ok(Json(SystemResponse {
        success: true,
        message: "Chat thread state saved".to_string(),
    }))
}

#[utoipa::path(
    tag = "Chat",
    get,
    path = "/api/v1/chat/recall",
    operation_id = "recall_chat_threads",
    params(RecallChatQuery),
    summary = "Search persisted chat threads and message bodies via SQLite FTS5",
    responses(
        (status = 200, description = "Ranked matching threads and snippets", body = ChatRecallResponse),
        (status = 500, description = "Database query error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn recall_chat_threads(
    State(state): State<AppState>,
    Query(query): Query<RecallChatQuery>,
) -> Result<Json<ChatRecallResponse>, ApiError> {
    let matches = state
        .db
        .read(move |db| {
            Ok(db.chat().recall_threads(
                &query.q,
                query.workspace_id.as_deref(),
                query.limit.unwrap_or(15),
            )?)
        })
        .await?;
    Ok(Json(ChatRecallResponse { matches }))
}

#[utoipa::path(
    tag = "Chat",
    delete,
    path = "/api/v1/chat/threads/{id}",
    operation_id = "delete_chat_thread",
    params(("id" = String, Path, description = "Chat thread ID")),
    summary = "Delete a chat thread and its checkpoints from SQLite",
    responses(
        (status = 200, description = "Thread deleted", body = SystemResponse),
        (status = 500, description = "Database write error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn delete_chat_thread(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<SystemResponse>, ApiError> {
    state
        .db
        .write(move |db| {
            db.chat().delete_thread(&id)?;
            Ok(())
        })
        .await?;
    Ok(Json(SystemResponse {
        success: true,
        message: "Chat thread deleted".to_string(),
    }))
}

#[utoipa::path(
    tag = "Chat",
    post,
    path = "/api/v1/chat/threads/{id}/checkpoints",
    operation_id = "add_chat_checkpoint",
    params(("id" = String, Path, description = "Chat thread ID")),
    summary = "Append a checkpoint snapshot for a chat thread in SQLite",
    request_body = AddChatCheckpointRequest,
    responses(
        (status = 200, description = "Updated thread checkpoints", body = ChatCheckpointsResponse),
        (status = 500, description = "Database write error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn add_chat_checkpoint(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<AddChatCheckpointRequest>,
) -> Result<Json<ChatCheckpointsResponse>, ApiError> {
    let checkpoints = state
        .db
        .write(move |db| Ok(db.chat().add_checkpoint(&id, &req.entry)?))
        .await?;
    Ok(Json(ChatCheckpointsResponse { checkpoints }))
}
