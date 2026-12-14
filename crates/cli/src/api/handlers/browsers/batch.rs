use super::crud::{PreparedBrowserPatch, apply_prepared_patch_in_db, perform_delete_browser};
use super::types::{
    BrowserResponse, PatchBrowserRequest, build_browser_response, emit_browser_event,
};
use crate::AppState;
use crate::core::browser::manager::browser_registry;
use crate::core::browser::profile_config::is_valid_id;
use crate::core::error::ApiError;
use axum::extract::{Json, State};
use browser::connected_browsers;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BatchDeleteBrowsersRequest {
    pub ids: Vec<String>,
    #[serde(default)]
    pub force: Option<bool>,
    #[serde(default)]
    pub permanent: Option<bool>,
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BatchDeleteFailure {
    pub id: String,
    pub reason: String,
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BatchDeleteBrowsersResponse {
    pub deleted: Vec<String>,
    pub skipped: Vec<BatchDeleteFailure>,
    pub errors: Vec<BatchDeleteFailure>,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/batch/delete",
    operation_id = "batch_delete_browsers",
    summary = "Batch delete multiple browser profiles",
    description = "Deletes multiple profiles with per-ID result reporting (skipping running profiles unless force=true).",
    request_body = BatchDeleteBrowsersRequest,
    responses(
        (status = 200, description = "Batch delete summary", body = BatchDeleteBrowsersResponse)
    )
)]
pub async fn batch_delete_browsers(
    State(state): State<AppState>,
    Json(req): Json<BatchDeleteBrowsersRequest>,
) -> Json<BatchDeleteBrowsersResponse> {
    let force = req.force.unwrap_or(false);
    let permanent = req.permanent.unwrap_or(false);
    let mut deleted = Vec::new();
    let mut skipped = Vec::new();
    let mut errors = Vec::new();

    for id in req.ids {
        match perform_delete_browser(&state, &id, force, permanent).await {
            Ok(_) => deleted.push(id),
            Err(ApiError::Conflict(reason)) => skipped.push(BatchDeleteFailure { id, reason }),
            Err(ApiError::NotFound(reason)) => skipped.push(BatchDeleteFailure { id, reason }),
            Err(e) => errors.push(BatchDeleteFailure {
                id,
                reason: e.to_string(),
            }),
        }
    }

    Json(BatchDeleteBrowsersResponse {
        deleted,
        skipped,
        errors,
    })
}

const MAX_BATCH_PATCH_IDS: usize = 500;

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum BatchTagsMode {
    #[default]
    Replace,
    Append,
    Remove,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BatchPatchBrowsersRequest {
    pub ids: Vec<String>,
    #[serde(default)]
    pub tags_mode: BatchTagsMode,
    pub patch: PatchBrowserRequest,
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BatchPatchBrowsersResponse {
    pub updated: Vec<BrowserResponse>,
    pub skipped: Vec<BatchDeleteFailure>,
    pub errors: Vec<BatchDeleteFailure>,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/batch/patch",
    operation_id = "batch_patch_browsers",
    summary = "Batch partially update multiple browser profiles",
    description = "Applies a validated partial patch to multiple profiles inside one SQLite write transaction while preserving omitted fields.",
    request_body = BatchPatchBrowsersRequest,
    responses(
        (status = 200, description = "Batch patch summary", body = BatchPatchBrowsersResponse),
        (status = 400, description = "Invalid batch size or patch fields", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn batch_patch_browsers(
    State(state): State<AppState>,
    Json(req): Json<BatchPatchBrowsersRequest>,
) -> Result<Json<BatchPatchBrowsersResponse>, ApiError> {
    if req.ids.is_empty() || req.ids.len() > MAX_BATCH_PATCH_IDS {
        return Err(ApiError::BadRequest(format!(
            "Batch patch requires between 1 and {} profile IDs",
            MAX_BATCH_PATCH_IDS
        )));
    }

    let prepared = PreparedBrowserPatch::from_request(&state.config.data_dir, req.patch)?;
    let tags_mode = req.tags_mode;

    let mut seen = std::collections::HashSet::new();
    let mut unique_ids = Vec::with_capacity(req.ids.len());
    for raw_id in req.ids {
        if seen.insert(raw_id.clone()) {
            unique_ids.push(raw_id);
        }
    }

    let (records, mut skipped, errors, settings) = state
        .db
        .write(move |db| {
            let mut updated_records = Vec::new();
            let mut skipped_list = Vec::new();
            let mut error_list = Vec::new();
            let settings = db.settings().get_settings().unwrap_or_default();

            for id in unique_ids {
                if !is_valid_id(&id) {
                    skipped_list.push(BatchDeleteFailure {
                        id,
                        reason: "Invalid browser ID".to_string(),
                    });
                    continue;
                }
                match apply_prepared_patch_in_db(db, &id, &prepared, tags_mode) {
                    Ok(Some(rec)) => updated_records.push(rec),
                    Ok(None) => skipped_list.push(BatchDeleteFailure {
                        reason: format!("Browser '{}' not found", id),
                        id,
                    }),
                    Err(e) => error_list.push(BatchDeleteFailure {
                        id,
                        reason: e.to_string(),
                    }),
                }
            }
            Ok((updated_records, skipped_list, error_list, settings))
        })
        .await?;

    let registry_snapshot = browser_registry().read().await.clone();
    let connected_snapshot = connected_browsers().read().await.clone();
    let sessions_snapshot = crate::core::browser::manager::browser_sessions()
        .read()
        .await
        .clone();

    let mut sys = sysinfo::System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, false);

    let mut updated = Vec::with_capacity(records.len());
    for rec in records {
        emit_browser_event(&state, "update", &rec.id, &rec.workspace_id, None);
        let is_running = registry_snapshot
            .get(&rec.id)
            .is_some_and(|&pid| sys.process(sysinfo::Pid::from_u32(pid)).is_some())
            || connected_snapshot.contains(&rec.id);
        let sess = sessions_snapshot.get(&rec.id);
        updated.push(build_browser_response(
            rec,
            &settings,
            is_running,
            sess,
            None,
            &state.config.data_dir,
        ));
    }

    skipped.shrink_to_fit();
    Ok(Json(BatchPatchBrowsersResponse {
        updated,
        skipped,
        errors,
    }))
}
