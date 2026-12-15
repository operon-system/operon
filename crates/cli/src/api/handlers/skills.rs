use crate::AppState;
use crate::core::error::{ApiError, SystemResponse};
use crate::core::skills::{
    delete_skill_dir, render_skill_markdown, resolve_skill_file_path, validate_skill_slug,
    validate_workspace_segment, write_skill_markdown_atomic,
};
use crate::infrastructure::db::{SkillRecord, SkillSummary, UpsertSkillRecord};
use axum::{
    Json,
    extract::{Path, Query, State},
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(Debug, Clone, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct ListSkillsQuery {
    pub workspace_id: Option<String>,
    pub q: Option<String>,
    pub enabled_only: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct GetSkillQuery {
    pub workspace_id: Option<String>,
    pub track_usage: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct DeleteSkillQuery {
    pub workspace_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SkillListResponse {
    pub skills: Vec<SkillSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SaveSkillRequest {
    pub workspace_id: String,
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub triggers: Vec<String>,
    pub body: String,
    pub enabled: Option<bool>,
    pub source_thread_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSkillRequest {
    pub workspace_id: Option<String>,
    pub slug: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub triggers: Option<Vec<String>>,
    pub body: Option<String>,
    pub enabled: Option<bool>,
    pub source_thread_id: Option<String>,
}

fn persist_skill_file(data_dir: &str, record: &SkillRecord) -> Result<(), ApiError> {
    let md = render_skill_markdown(
        &record.slug,
        &record.name,
        &record.description,
        &record.triggers,
        &record.workspace_id,
        record.version,
        &record.updated_at,
        &record.body,
    );
    let path = resolve_skill_file_path(data_dir, &record.workspace_id, &record.slug)?;
    write_skill_markdown_atomic(&path, &md)
}

#[utoipa::path(
    tag = "Chat",
    get,
    path = "/api/v1/skills",
    operation_id = "list_skills",
    params(ListSkillsQuery),
    summary = "List workspace skill metadata for progressive disclosure and FTS5 discovery",
    responses(
        (status = 200, description = "Workspace skill catalog", body = SkillListResponse),
        (status = 500, description = "Database query error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn list_skills(
    State(state): State<AppState>,
    Query(query): Query<ListSkillsQuery>,
) -> Result<Json<SkillListResponse>, ApiError> {
    let ws_id = query.workspace_id.unwrap_or_default().trim().to_string();
    let q = query.q;
    let enabled_only = query.enabled_only.unwrap_or(false);
    let skills = state
        .db
        .read(move |db| db.skills().list_skills(&ws_id, q.as_deref(), enabled_only))
        .await?;
    Ok(Json(SkillListResponse { skills }))
}

#[utoipa::path(
    tag = "Chat",
    get,
    path = "/api/v1/skills/{id}",
    operation_id = "get_skill",
    params(
        ("id" = String, Path, description = "Skill ID or slug"),
        GetSkillQuery
    ),
    summary = "Load full SKILL.md content by ID or slug on demand",
    responses(
        (status = 200, description = "Full workspace skill record", body = SkillRecord),
        (status = 404, description = "Skill not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn get_skill(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<GetSkillQuery>,
) -> Result<Json<SkillRecord>, ApiError> {
    let ws = query.workspace_id;
    let track_usage = query.track_usage.unwrap_or(false);
    let skill = state
        .db
        .write(move |db| {
            let repo = db.skills();
            let mut found = repo
                .get_skill(&id, ws.as_deref())?
                .ok_or_else(|| ApiError::NotFound(format!("Skill '{id}' not found")))?;
            if track_usage {
                repo.increment_usage(&found.id)?;
                found.usage_count += 1;
            }
            Ok(found)
        })
        .await?;
    Ok(Json(skill))
}

#[utoipa::path(
    tag = "Chat",
    post,
    path = "/api/v1/skills",
    operation_id = "save_skill",
    summary = "Create or refine a workspace SKILL.md file and index it in local SQLite FTS5",
    request_body = SaveSkillRequest,
    responses(
        (status = 200, description = "Saved workspace skill record", body = SkillRecord),
        (status = 400, description = "Invalid skill payload", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn save_skill(
    State(state): State<AppState>,
    Json(req): Json<SaveSkillRequest>,
) -> Result<Json<SkillRecord>, ApiError> {
    let workspace_id = validate_workspace_segment(&req.workspace_id)?;
    let slug = validate_skill_slug(&req.slug)?;
    let data_dir = state.config.data_dir.clone();
    let file_path = resolve_skill_file_path(&data_dir, &workspace_id, &slug)?
        .to_string_lossy()
        .to_string();

    let saved = state
        .db
        .write(move |db| {
            db.skills().upsert_skill_with_commit(
                &UpsertSkillRecord {
                    id: None,
                    workspace_id: &workspace_id,
                    slug: &slug,
                    name: &req.name,
                    description: &req.description,
                    triggers: &req.triggers,
                    body: &req.body,
                    enabled: req.enabled,
                    source_thread_id: req.source_thread_id.as_deref(),
                    file_path: &file_path,
                },
                |record| persist_skill_file(&data_dir, record),
            )
        })
        .await?;

    Ok(Json(saved))
}

#[utoipa::path(
    tag = "Chat",
    put,
    path = "/api/v1/skills/{id}",
    operation_id = "update_skill",
    params(("id" = String, Path, description = "Skill ID or slug")),
    summary = "Refine an existing workspace skill and increment its version",
    request_body = UpdateSkillRequest,
    responses(
        (status = 200, description = "Updated workspace skill record", body = SkillRecord),
        (status = 404, description = "Skill not found", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Skill slug already exists in workspace", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn update_skill(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateSkillRequest>,
) -> Result<Json<SkillRecord>, ApiError> {
    let data_dir = state.config.data_dir.clone();
    let updated = state
        .db
        .write(move |db| {
            let repo = db.skills();
            let existing = repo
                .get_skill(&id, req.workspace_id.as_deref())?
                .ok_or_else(|| ApiError::NotFound(format!("Skill '{id}' not found")))?;

            let next_slug = match req.slug.as_deref() {
                Some(s) => validate_skill_slug(s)?,
                None => existing.slug.clone(),
            };
            let next_name = req.name.unwrap_or_else(|| existing.name.clone());
            let next_desc = req
                .description
                .unwrap_or_else(|| existing.description.clone());
            let next_triggers = req.triggers.unwrap_or_else(|| existing.triggers.clone());
            let next_body = req.body.unwrap_or_else(|| existing.body.clone());
            let next_enabled = req.enabled.or(Some(existing.enabled));
            let file_path = resolve_skill_file_path(&data_dir, &existing.workspace_id, &next_slug)?
                .to_string_lossy()
                .to_string();

            let record = repo.upsert_skill_with_commit(
                &UpsertSkillRecord {
                    id: Some(&existing.id),
                    workspace_id: &existing.workspace_id,
                    slug: &next_slug,
                    name: &next_name,
                    description: &next_desc,
                    triggers: &next_triggers,
                    body: &next_body,
                    enabled: next_enabled,
                    source_thread_id: req.source_thread_id.as_deref(),
                    file_path: &file_path,
                },
                |rec| persist_skill_file(&data_dir, rec),
            )?;

            if existing.slug != next_slug {
                let _ = delete_skill_dir(&data_dir, &existing.workspace_id, &existing.slug);
            }
            Ok(record)
        })
        .await?;

    Ok(Json(updated))
}

#[utoipa::path(
    tag = "Chat",
    delete,
    path = "/api/v1/skills/{id}",
    operation_id = "delete_skill",
    params(
        ("id" = String, Path, description = "Skill ID or slug"),
        DeleteSkillQuery
    ),
    summary = "Delete a workspace skill from SQLite and remove its SKILL.md folder",
    responses(
        (status = 200, description = "Skill deleted", body = SystemResponse),
        (status = 404, description = "Skill not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn delete_skill(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<DeleteSkillQuery>,
) -> Result<Json<SystemResponse>, ApiError> {
    let data_dir = state.config.data_dir.clone();
    state
        .db
        .write(move |db| {
            let deleted = db
                .skills()
                .delete_skill(&id, query.workspace_id.as_deref())?
                .ok_or_else(|| ApiError::NotFound(format!("Skill '{id}' not found")))?;
            delete_skill_dir(&data_dir, &deleted.0, &deleted.1)?;
            Ok(())
        })
        .await?;

    Ok(Json(SystemResponse {
        success: true,
        message: "Workspace skill deleted".to_string(),
    }))
}
