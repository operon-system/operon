use crate::AppState;
use crate::core::error::ApiError;
use crate::infrastructure::db::{OperatorProfileRecord, StoredNotification};
use axum::{Json, extract::State};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateOperatorProfileRequest {
    pub avatar_url: Option<String>,
    pub full_name: Option<String>,
    pub introduction: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct NotificationsStateResponse {
    pub do_not_disturb: bool,
    pub items: Vec<StoredNotification>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MarkNotificationsReadRequest {
    #[serde(default)]
    pub all: bool,
    #[serde(default)]
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BatchDeleteNotificationsRequest {
    #[serde(default)]
    pub ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SetNotificationsDndRequest {
    pub do_not_disturb: bool,
}

#[utoipa::path(
    tag = "System",
    get,
    path = "/api/v1/system/profile",
    operation_id = "get_operator_profile",
    summary = "Get local operator profile from SQLite",
    responses(
        (status = 200, description = "Operator profile", body = OperatorProfileRecord),
        (status = 500, description = "Database query error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn get_operator_profile(
    State(state): State<AppState>,
) -> Result<Json<OperatorProfileRecord>, ApiError> {
    let profile = state
        .db
        .read(|db| Ok(db.settings().get_operator_profile()?))
        .await?;
    Ok(Json(profile))
}

#[utoipa::path(
    tag = "System",
    put,
    path = "/api/v1/system/profile",
    operation_id = "update_operator_profile",
    summary = "Update local operator profile in SQLite",
    request_body = UpdateOperatorProfileRequest,
    responses(
        (status = 200, description = "Updated operator profile", body = OperatorProfileRecord),
        (status = 500, description = "Database write error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn update_operator_profile(
    State(state): State<AppState>,
    Json(patch): Json<UpdateOperatorProfileRequest>,
) -> Result<Json<OperatorProfileRecord>, ApiError> {
    let updated = state
        .db
        .write(move |db| {
            let repo = db.settings();
            let mut next = repo.get_operator_profile()?;
            if let Some(name) = patch.full_name {
                next.full_name = name;
            }
            if let Some(avatar) = patch.avatar_url {
                next.avatar_url = avatar;
            }
            if let Some(intro) = patch.introduction {
                next.introduction = intro;
            }
            repo.save_operator_profile(&next)?;
            Ok(next)
        })
        .await?;
    Ok(Json(updated))
}

#[utoipa::path(
    tag = "System",
    get,
    path = "/api/v1/system/notifications",
    operation_id = "list_notifications",
    summary = "List stored notifications and do-not-disturb flag from SQLite",
    responses(
        (status = 200, description = "Notifications state", body = NotificationsStateResponse),
        (status = 500, description = "Database query error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn list_notifications(
    State(state): State<AppState>,
) -> Result<Json<NotificationsStateResponse>, ApiError> {
    let data = state
        .db
        .read(|db| {
            let repo = db.notifications();
            Ok(NotificationsStateResponse {
                do_not_disturb: repo.get_dnd()?,
                items: repo.list()?,
            })
        })
        .await?;
    Ok(Json(data))
}

#[utoipa::path(
    tag = "System",
    post,
    path = "/api/v1/system/notifications",
    operation_id = "upsert_notification",
    summary = "Persist a notification item in SQLite",
    request_body = StoredNotification,
    responses(
        (status = 200, description = "Stored notification", body = StoredNotification),
        (status = 500, description = "Database write error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn upsert_notification(
    State(state): State<AppState>,
    Json(item): Json<StoredNotification>,
) -> Result<Json<StoredNotification>, ApiError> {
    let saved = item.clone();
    state
        .db
        .write(move |db| {
            db.notifications().upsert(&item)?;
            Ok(())
        })
        .await?;
    Ok(Json(saved))
}

#[utoipa::path(
    tag = "System",
    post,
    path = "/api/v1/system/notifications/read",
    operation_id = "mark_notifications_read",
    summary = "Mark one, multiple, or all notifications as read in SQLite",
    request_body = MarkNotificationsReadRequest,
    responses(
        (status = 200, description = "Notifications marked read", body = super::types::SystemResponse),
        (status = 500, description = "Database write error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn mark_notifications_read(
    State(state): State<AppState>,
    Json(req): Json<MarkNotificationsReadRequest>,
) -> Result<Json<super::types::SystemResponse>, ApiError> {
    state
        .db
        .write(move |db| {
            db.notifications().mark_read(&req.ids, req.all)?;
            Ok(())
        })
        .await?;
    Ok(Json(super::types::SystemResponse {
        success: true,
        message: "Notifications marked read".to_string(),
    }))
}

#[utoipa::path(
    tag = "System",
    post,
    path = "/api/v1/system/notifications/batch-delete",
    operation_id = "batch_delete_notifications",
    summary = "Delete selected notifications from SQLite",
    request_body = BatchDeleteNotificationsRequest,
    responses(
        (status = 200, description = "Notifications removed", body = super::types::SystemResponse),
        (status = 500, description = "Database write error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn batch_delete_notifications(
    State(state): State<AppState>,
    Json(req): Json<BatchDeleteNotificationsRequest>,
) -> Result<Json<super::types::SystemResponse>, ApiError> {
    state
        .db
        .write(move |db| {
            db.notifications().delete_many(&req.ids)?;
            Ok(())
        })
        .await?;
    Ok(Json(super::types::SystemResponse {
        success: true,
        message: "Notifications removed".to_string(),
    }))
}

#[utoipa::path(
    tag = "System",
    delete,
    path = "/api/v1/system/notifications",
    operation_id = "clear_notifications",
    summary = "Clear all stored notifications from SQLite",
    responses(
        (status = 200, description = "All notifications cleared", body = super::types::SystemResponse),
        (status = 500, description = "Database write error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn clear_notifications(
    State(state): State<AppState>,
) -> Result<Json<super::types::SystemResponse>, ApiError> {
    state
        .db
        .write(|db| {
            db.notifications().clear()?;
            Ok(())
        })
        .await?;
    Ok(Json(super::types::SystemResponse {
        success: true,
        message: "Notifications cleared".to_string(),
    }))
}

#[utoipa::path(
    tag = "System",
    put,
    path = "/api/v1/system/notifications/dnd",
    operation_id = "set_notifications_dnd",
    summary = "Set notification do-not-disturb flag in SQLite",
    request_body = SetNotificationsDndRequest,
    responses(
        (status = 200, description = "DND flag saved", body = SetNotificationsDndRequest),
        (status = 500, description = "Database write error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn set_notifications_dnd(
    State(state): State<AppState>,
    Json(req): Json<SetNotificationsDndRequest>,
) -> Result<Json<SetNotificationsDndRequest>, ApiError> {
    let val = req.do_not_disturb;
    state
        .db
        .write(move |db| {
            db.notifications().set_dnd(val)?;
            Ok(())
        })
        .await?;
    Ok(Json(req))
}
