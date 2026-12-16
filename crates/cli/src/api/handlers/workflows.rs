use crate::AppState;
use crate::core::automation::{
    ActionBlockDto, ActionBlockListResponse, ApproveRunRequest, AutomationRunDto,
    AutomationRunListResponse, PromptDraftRequest, PromptDraftResponse, RecordingSessionResponse,
    RunWorkflowRequest, RunWorkflowResponse, SelfHealRequest, StartRecordingRequest,
    StopRecordingRequest, UpsertActionBlockRequest, UpsertWorkflowRequest, WorkflowDefinitionDto,
    WorkflowListResponse, WorkspacePathQuery, WorkspaceQuery, build_healed_steps,
    draft_block_from_prompt, get_automation_run_dto, list_automation_runs_dto, poll_recording,
    recover_selector_from_snapshot, resolve_run_approval, start_recording, start_workflow_runs,
    stop_recording_and_save, upsert_action_block_record,
};
use crate::core::browser::launch::find_live_session;
use crate::core::error::{ApiError, SystemResponse};
use crate::infrastructure::db::UpsertWorkflowRecord;
use axum::extract::{Json, Path, Query, State};
use browser::cdp::CdpSession;

#[utoipa::path(
    tag = "Workflows",
    get,
    path = "/api/v1/automation/blocks",
    operation_id = "list_action_blocks",
    params(WorkspacePathQuery),
    summary = "List saved action blocks for a workspace",
    responses(
        (status = 200, description = "Workspace action blocks", body = ActionBlockListResponse),
        (status = 400, description = "Missing workspaceId", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn list_action_blocks(
    State(state): State<AppState>,
    Query(query): Query<WorkspacePathQuery>,
) -> Result<Json<ActionBlockListResponse>, ApiError> {
    let ws = query.workspace_id.trim().to_string();
    if ws.is_empty() {
        return Err(ApiError::BadRequest("workspaceId is required".to_string()));
    }
    let rows = state
        .db
        .read(move |db| Ok(db.automation().list_action_blocks(&ws)?))
        .await?;
    Ok(Json(ActionBlockListResponse {
        blocks: rows.into_iter().map(ActionBlockDto::from).collect(),
    }))
}

#[utoipa::path(
    tag = "Workflows",
    post,
    path = "/api/v1/automation/blocks",
    operation_id = "upsert_action_block",
    request_body = UpsertActionBlockRequest,
    summary = "Create or update an action block by uniqueId",
    responses(
        (status = 200, description = "Saved action block", body = ActionBlockDto),
        (status = 400, description = "Validation failed", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn upsert_action_block(
    State(state): State<AppState>,
    Json(req): Json<UpsertActionBlockRequest>,
) -> Result<Json<ActionBlockDto>, ApiError> {
    let saved = upsert_action_block_record(&state, req).await?;
    Ok(Json(saved))
}

#[utoipa::path(
    tag = "Workflows",
    delete,
    path = "/api/v1/automation/blocks/{id}",
    operation_id = "delete_action_block",
    params(
        ("id" = String, Path, description = "Block ID or uniqueId"),
        WorkspacePathQuery
    ),
    summary = "Delete an action block from a workspace",
    responses(
        (status = 200, description = "Action block deleted", body = SystemResponse),
        (status = 404, description = "Action block not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn delete_action_block(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<WorkspacePathQuery>,
) -> Result<Json<SystemResponse>, ApiError> {
    let ws = query.workspace_id.trim().to_string();
    let blk_id = id.clone();
    let deleted = state
        .db
        .write(move |db| Ok(db.automation().delete_action_block(&ws, &blk_id)?))
        .await?;
    if !deleted {
        return Err(ApiError::NotFound(format!("Action block '{id}' not found")));
    }
    Ok(Json(SystemResponse {
        success: true,
        message: format!("Deleted action block '{id}'"),
    }))
}

#[utoipa::path(
    tag = "Workflows",
    post,
    path = "/api/v1/automation/blocks/draft-from-prompt",
    operation_id = "draft_action_block_prompt",
    request_body = PromptDraftRequest,
    summary = "Generate a starter action block from a plain-language prompt",
    responses(
        (status = 200, description = "Generated action block draft", body = PromptDraftResponse),
        (status = 400, description = "Invalid prompt request", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn draft_action_block_prompt(
    Json(req): Json<PromptDraftRequest>,
) -> Result<Json<PromptDraftResponse>, ApiError> {
    if req.workspace_id.trim().is_empty() || req.prompt.trim().is_empty() {
        return Err(ApiError::BadRequest(
            "workspaceId and prompt are required".to_string(),
        ));
    }
    Ok(Json(draft_block_from_prompt(&req)))
}

#[utoipa::path(
    tag = "Workflows",
    post,
    path = "/api/v1/automation/blocks/record/start",
    operation_id = "start_block_recording",
    request_body = StartRecordingRequest,
    summary = "Attach an Isolated World recorder to a profile",
    responses(
        (status = 200, description = "Recording active", body = RecordingSessionResponse),
        (status = 409, description = "Workspace mismatch or proxy fail-closed", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn start_block_recording(
    State(state): State<AppState>,
    Json(req): Json<StartRecordingRequest>,
) -> Result<Json<RecordingSessionResponse>, ApiError> {
    let rec = start_recording(&state, req).await?;
    Ok(Json(rec))
}

#[utoipa::path(
    tag = "Workflows",
    get,
    path = "/api/v1/automation/blocks/record/{browser_id}",
    operation_id = "poll_block_recording",
    params(
        ("browser_id" = String, Path, description = "Profile ID being recorded"),
        WorkspacePathQuery
    ),
    summary = "Poll captured events from an active browser recorder",
    responses(
        (status = 200, description = "Current recorded event list", body = RecordingSessionResponse),
        (status = 404, description = "Recording session not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn poll_block_recording(
    Path(browser_id): Path<String>,
    Query(query): Query<WorkspacePathQuery>,
) -> Result<Json<RecordingSessionResponse>, ApiError> {
    let rec = poll_recording(&query.workspace_id, &browser_id).await?;
    Ok(Json(rec))
}

#[utoipa::path(
    tag = "Workflows",
    post,
    path = "/api/v1/automation/blocks/record/stop",
    operation_id = "stop_block_recording",
    request_body = StopRecordingRequest,
    summary = "Stop CDP recording and save captured steps as a parameterized action block",
    responses(
        (status = 200, description = "Saved recorded action block", body = ActionBlockDto),
        (status = 404, description = "Recording session not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn stop_block_recording(
    State(state): State<AppState>,
    Json(req): Json<StopRecordingRequest>,
) -> Result<Json<ActionBlockDto>, ApiError> {
    let saved = stop_recording_and_save(&state, req).await?;
    Ok(Json(saved))
}

#[utoipa::path(
    tag = "Workflows",
    post,
    path = "/api/v1/automation/blocks/{id}/self-heal",
    operation_id = "self_heal_action_block",
    params(("id" = String, Path, description = "Block ID or uniqueId")),
    request_body = SelfHealRequest,
    summary = "Stage a v2 self-heal candidate selector for an action block step",
    responses(
        (status = 200, description = "Block with staged candidate v2", body = ActionBlockDto),
        (status = 404, description = "Action block or step not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn self_heal_action_block(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<SelfHealRequest>,
) -> Result<Json<ActionBlockDto>, ApiError> {
    let ws = req.workspace_id.trim().to_string();
    let blk_key = id.clone();
    let rec_opt = state
        .db
        .read(move |db| Ok(db.automation().get_action_block(&ws, &blk_key)?))
        .await?;
    let rec =
        rec_opt.ok_or_else(|| ApiError::NotFound(format!("Action block '{id}' not found")))?;
    let block = ActionBlockDto::from(rec);
    let step = block
        .steps
        .iter()
        .find(|s| s.id == req.step_id)
        .ok_or_else(|| ApiError::NotFound(format!("Step '{}' not found", req.step_id)))?;

    let (new_selector, new_fallbacks) = if let Some(sel) = req
        .proposed_selector
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        (
            sel.to_string(),
            req.proposed_fallbacks.clone().unwrap_or_default(),
        )
    } else if let Some(bid) = req
        .browser_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let live = find_live_session(bid)
            .await
            .ok_or_else(|| ApiError::Conflict(format!("Browser profile '{bid}' is not running")))?;
        let cdp = CdpSession::connect_auto(
            live.debugging_port,
            live.user_data_dir.as_deref().map(std::path::Path::new),
        )
        .await
        .map_err(|e| ApiError::ExecutionFailed(format!("CDP connect failed: {e}")))?;
        let snap = cdp
            .recorder_engine()
            .extract_accessible_dom_snippet(60)
            .await
            .map_err(ApiError::ExecutionFailed)?;
        let (sel, fb, _) = recover_selector_from_snapshot(step, &snap, req.hint.as_deref())
            .ok_or_else(|| {
                ApiError::NotFound(
                    "No matching recovery selector found in current page snapshot".to_string(),
                )
            })?;
        (sel, fb)
    } else {
        return Err(ApiError::BadRequest(
            "Provide either proposedSelector or a running browserId".to_string(),
        ));
    };

    let cand_steps = build_healed_steps(&block, &req.step_id, new_selector, new_fallbacks)
        .ok_or_else(|| ApiError::NotFound(format!("Step '{}' not found", req.step_id)))?;
    let cand_json = serde_json::to_string(&cand_steps)?;
    let now = chrono::Utc::now().to_rfc3339();
    let ws = req.workspace_id.trim().to_string();
    let blk_id = block.id.clone();

    let updated = state
        .db
        .write(move |db| {
            Ok(db
                .automation()
                .stage_self_heal_candidate(&ws, &blk_id, &cand_json, &now)?)
        })
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Action block '{id}' not found")))?;

    Ok(Json(ActionBlockDto::from(updated)))
}

#[utoipa::path(
    tag = "Workflows",
    post,
    path = "/api/v1/automation/blocks/{id}/promote",
    operation_id = "promote_action_block_heal",
    params(("id" = String, Path, description = "Block ID or uniqueId")),
    request_body = WorkspaceQuery,
    summary = "Promote staged v2 candidate selectors to active version",
    responses(
        (status = 200, description = "Updated action block", body = ActionBlockDto),
        (status = 404, description = "Action block not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn promote_action_block_heal(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<WorkspaceQuery>,
) -> Result<Json<ActionBlockDto>, ApiError> {
    let ws = body.workspace_id.trim().to_string();
    let now = chrono::Utc::now().to_rfc3339();
    let blk = id.clone();
    let updated = state
        .db
        .write(move |db| {
            Ok(db
                .automation()
                .promote_self_heal_candidate(&ws, &blk, &now)?)
        })
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Action block '{id}' not found")))?;
    Ok(Json(ActionBlockDto::from(updated)))
}

#[utoipa::path(
    tag = "Workflows",
    post,
    path = "/api/v1/automation/blocks/{id}/rollback",
    operation_id = "discard_action_block_heal",
    params(("id" = String, Path, description = "Block ID or uniqueId")),
    request_body = WorkspaceQuery,
    summary = "Discard staged v2 candidate selectors and keep current v1 active",
    responses(
        (status = 200, description = "Action block with candidate discarded", body = ActionBlockDto),
        (status = 404, description = "Action block not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn discard_action_block_heal(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<WorkspaceQuery>,
) -> Result<Json<ActionBlockDto>, ApiError> {
    let ws = body.workspace_id.trim().to_string();
    let now = chrono::Utc::now().to_rfc3339();
    let blk = id.clone();
    let updated = state
        .db
        .write(move |db| {
            Ok(db
                .automation()
                .discard_self_heal_candidate(&ws, &blk, &now)?)
        })
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Action block '{id}' not found")))?;
    Ok(Json(ActionBlockDto::from(updated)))
}

#[utoipa::path(
    tag = "Workflows",
    get,
    path = "/api/v1/automation/workflows",
    operation_id = "list_workflows",
    params(WorkspacePathQuery),
    summary = "List workflow pipelines for a workspace",
    responses(
        (status = 200, description = "Workflow list", body = WorkflowListResponse),
        (status = 400, description = "Missing workspaceId", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn list_workflows(
    State(state): State<AppState>,
    Query(query): Query<WorkspacePathQuery>,
) -> Result<Json<WorkflowListResponse>, ApiError> {
    let ws = query.workspace_id.trim().to_string();
    if ws.is_empty() {
        return Err(ApiError::BadRequest("workspaceId is required".to_string()));
    }
    let rows = state
        .db
        .read(move |db| Ok(db.automation().list_workflows(&ws)?))
        .await?;
    Ok(Json(WorkflowListResponse {
        workflows: rows.into_iter().map(WorkflowDefinitionDto::from).collect(),
    }))
}

#[utoipa::path(
    tag = "Workflows",
    post,
    path = "/api/v1/automation/workflows",
    operation_id = "upsert_workflow",
    request_body = UpsertWorkflowRequest,
    summary = "Create or update a workflow pipeline",
    responses(
        (status = 200, description = "Saved workflow definition", body = WorkflowDefinitionDto),
        (status = 400, description = "Validation failed", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn upsert_workflow(
    State(state): State<AppState>,
    Json(req): Json<UpsertWorkflowRequest>,
) -> Result<Json<WorkflowDefinitionDto>, ApiError> {
    if req.workspace_id.trim().is_empty()
        || req.slug.trim().is_empty()
        || req.name.trim().is_empty()
    {
        return Err(ApiError::BadRequest(
            "workspaceId, slug, and name are required".to_string(),
        ));
    }
    let now = chrono::Utc::now().to_rfc3339();
    let input = UpsertWorkflowRecord {
        id: format!("wf_{}", uuid::Uuid::new_v4().simple()),
        workspace_id: req.workspace_id.trim().to_string(),
        slug: req.slug.trim().to_string(),
        name: req.name.trim().to_string(),
        description: req.description.trim().to_string(),
        params_schema_json: serde_json::to_string(&req.params_schema)?,
        pipeline_json: serde_json::to_string(&req.pipeline)?,
        max_concurrency: req.max_concurrency.clamp(1, 32),
        fail_closed: req.fail_closed,
    };
    let saved = state
        .db
        .write(move |db| Ok(db.automation().upsert_workflow(&input, &now)?))
        .await?;
    Ok(Json(WorkflowDefinitionDto::from(saved)))
}

#[utoipa::path(
    tag = "Workflows",
    delete,
    path = "/api/v1/automation/workflows/{id}",
    operation_id = "delete_workflow",
    params(
        ("id" = String, Path, description = "Workflow ID or slug"),
        WorkspacePathQuery
    ),
    summary = "Delete a workflow definition",
    responses(
        (status = 200, description = "Workflow deleted", body = SystemResponse),
        (status = 404, description = "Workflow not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn delete_workflow(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<WorkspacePathQuery>,
) -> Result<Json<SystemResponse>, ApiError> {
    let ws = query.workspace_id.trim().to_string();
    let wf_id = id.clone();
    let deleted = state
        .db
        .write(move |db| Ok(db.automation().delete_workflow(&ws, &wf_id)?))
        .await?;
    if !deleted {
        return Err(ApiError::NotFound(format!("Workflow '{id}' not found")));
    }
    Ok(Json(SystemResponse {
        success: true,
        message: format!("Deleted workflow '{id}'"),
    }))
}

#[utoipa::path(
    tag = "Workflows",
    post,
    path = "/api/v1/automation/workflows/{id}/run",
    operation_id = "run_workflow",
    params(("id" = String, Path, description = "Workflow ID or slug")),
    request_body = RunWorkflowRequest,
    summary = "Queue a workflow across one or more same-workspace browser profiles",
    responses(
        (status = 200, description = "Workflow runs queued", body = RunWorkflowResponse),
        (status = 409, description = "Cross-workspace ownership conflict", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn run_workflow(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<RunWorkflowRequest>,
) -> Result<Json<RunWorkflowResponse>, ApiError> {
    let res = start_workflow_runs(&state, &id, req).await?;
    Ok(Json(res))
}

#[utoipa::path(
    tag = "Workflows",
    get,
    path = "/api/v1/automation/runs",
    operation_id = "list_workflow_runs",
    params(WorkspacePathQuery),
    summary = "List workflow execution runs for a workspace",
    responses(
        (status = 200, description = "Workflow run list", body = AutomationRunListResponse)
    )
)]
pub async fn list_workflow_runs(
    State(state): State<AppState>,
    Query(query): Query<WorkspacePathQuery>,
) -> Result<Json<AutomationRunListResponse>, ApiError> {
    if query.workspace_id.trim().is_empty() {
        return Err(ApiError::BadRequest("workspaceId is required".to_string()));
    }
    let runs =
        list_automation_runs_dto(&state, &query.workspace_id, query.limit.unwrap_or(50)).await?;
    Ok(Json(AutomationRunListResponse { runs }))
}

#[utoipa::path(
    tag = "Workflows",
    get,
    path = "/api/v1/automation/runs/{id}",
    operation_id = "get_workflow_run",
    params(
        ("id" = String, Path, description = "Run job ID"),
        WorkspacePathQuery
    ),
    summary = "Inspect a single workflow run with logs and any pending approval gate",
    responses(
        (status = 200, description = "Workflow run detail", body = AutomationRunDto),
        (status = 404, description = "Run not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn get_workflow_run(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<WorkspacePathQuery>,
) -> Result<Json<AutomationRunDto>, ApiError> {
    let run = get_automation_run_dto(&state, &query.workspace_id, &id).await?;
    Ok(Json(run))
}

#[utoipa::path(
    tag = "Workflows",
    post,
    path = "/api/v1/automation/runs/{id}/approve",
    operation_id = "approve_workflow_run",
    params(("id" = String, Path, description = "Run job ID")),
    request_body = ApproveRunRequest,
    summary = "Approve or block a paused approval gate on a running workflow job",
    responses(
        (status = 200, description = "Updated run status", body = AutomationRunDto),
        (status = 409, description = "Run is not awaiting approval", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn approve_workflow_run(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ApproveRunRequest>,
) -> Result<Json<AutomationRunDto>, ApiError> {
    let run = resolve_run_approval(&state, &id, req).await?;
    Ok(Json(run))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::core::automation::{ActionStep, ActionStepKind, WorkflowStage};
    use crate::infrastructure::db::{CreateBrowserRecord, CreateWorkspaceRecord, OperonDbPool};
    use std::sync::Arc;

    fn test_state_in_memory() -> AppState {
        let pool = OperonDbPool::new_in_memory().unwrap();
        let (tx, _) = tokio::sync::broadcast::channel(16);
        AppState {
            db: pool,
            config: Arc::new(AppConfig::load()),
            tx,
            gateway_token: None,
        }
    }

    #[tokio::test]
    async fn run_workflow_rejects_cross_workspace_profile_with_409() {
        let state = test_state_in_memory();

        let now = "2026-12-16T00:00:00Z";
        state
            .db
            .write(|db| {
                db.workspaces().create_workspace(&CreateWorkspaceRecord {
                    id: Some("ws_a"),
                    name: "Workspace A",
                    slug: "ws-a",
                    status: None,
                    avatar_url: None,
                    created_by: None,
                })?;
                db.workspaces().create_workspace(&CreateWorkspaceRecord {
                    id: Some("ws_b"),
                    name: "Workspace B",
                    slug: "ws-b",
                    status: None,
                    avatar_url: None,
                    created_by: None,
                })?;
                db.browsers().create_browser_record(&CreateBrowserRecord {
                    id: "prf_b_1",
                    workspace_id: "ws_b",
                    name: "Profile B",
                    ..Default::default()
                })?;
                db.automation().upsert_action_block(
                    &crate::infrastructure::db::UpsertActionBlockRecord {
                        id: "blk_1".to_string(),
                        workspace_id: "ws_a".to_string(),
                        unique_id: "demo.click.v1".to_string(),
                        name: "Demo".to_string(),
                        description: "".to_string(),
                        domain_pattern: "example.com".to_string(),
                        params_schema_json: "[]".to_string(),
                        steps_json: serde_json::to_string(&vec![ActionStep {
                            id: "s1".to_string(),
                            kind: ActionStepKind::Wait,
                            label: "Wait".to_string(),
                            url: None,
                            selector: None,
                            fallbacks: vec![],
                            value: None,
                            timeout_ms: Some(100),
                            extract_key: None,
                            is_sensitive: false,
                        }])
                        .unwrap(),
                        is_sensitive: false,
                    },
                    now,
                )?;
                db.automation().upsert_workflow(
                    &UpsertWorkflowRecord {
                        id: "wf_a_1".to_string(),
                        workspace_id: "ws_a".to_string(),
                        slug: "wf-a".to_string(),
                        name: "WF A".to_string(),
                        description: "".to_string(),
                        params_schema_json: "[]".to_string(),
                        pipeline_json: serde_json::to_string(&vec![WorkflowStage {
                            id: "st_1".to_string(),
                            block_id: "demo.click.v1".to_string(),
                            label: "Stage 1".to_string(),
                            params: Default::default(),
                            require_approval: false,
                        }])
                        .unwrap(),
                        max_concurrency: 1,
                        fail_closed: true,
                    },
                    now,
                )?;
                Ok(())
            })
            .await
            .unwrap();

        let err = start_workflow_runs(
            &state,
            "wf-a",
            RunWorkflowRequest {
                workspace_id: "ws_a".to_string(),
                browser_ids: vec!["prf_b_1".to_string()],
                params: Default::default(),
                headless: Some(true),
            },
        )
        .await
        .unwrap_err();

        match err {
            ApiError::Conflict(msg) => assert!(msg.contains("WORKSPACE_MISMATCH")),
            other => panic!("expected Conflict, got {other:?}"),
        }
    }
}
