use super::models::{
    ActionBlockDto, ActionStep, ActionStepKind, ApproveRunRequest, AutomationRunDto,
    AutomationRunLogDto, PendingGateInfo, RecordedEventDto, RecordingSessionResponse,
    RunSecretMasker, RunWorkflowRequest, RunWorkflowResponse, StartRecordingRequest,
    StopRecordingRequest, WorkflowDefinitionDto, gate_payload_json, render_template,
    resolve_step_input_value,
};
use super::self_heal::{convert_recorded_events_to_block, recover_selector_from_snapshot};
use crate::AppState;
use crate::core::browser::launch::{
    LaunchSessionParams, find_live_session, launch_browser_session,
};
use crate::core::error::ApiError;
use crate::core::secrets::SecretStore;
use crate::infrastructure::db::{AutomationRunRecord, UpsertActionBlockRecord};
use browser::cdp::CdpSession;
use browser::cdp::element::ElementEngine;
use browser::cdp::recorder::RecordedActionEvent;
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::sync::{Mutex, RwLock, Semaphore, oneshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalDecision {
    Allow,
    Block,
}

#[derive(Debug, Clone)]
struct ActiveRecording {
    session_id: String,
    workspace_id: String,
    debugging_port: Option<u16>,
    user_data_dir: Option<String>,
    events: Vec<RecordedActionEvent>,
}

/// Process-wide coordinator for live CDP recordings, batch workflow queues, and approval gates.
pub struct AutomationCoordinator {
    recordings: RwLock<HashMap<String, ActiveRecording>>,
    pending_gates: Mutex<HashMap<String, oneshot::Sender<ApprovalDecision>>>,
}

impl AutomationCoordinator {
    pub fn global() -> &'static Self {
        static COORDINATOR: OnceLock<AutomationCoordinator> = OnceLock::new();
        COORDINATOR.get_or_init(|| Self {
            recordings: RwLock::new(HashMap::new()),
            pending_gates: Mutex::new(HashMap::new()),
        })
    }

    pub async fn register_gate(&self, job_id: &str) -> oneshot::Receiver<ApprovalDecision> {
        let (tx, rx) = oneshot::channel();
        self.pending_gates
            .lock()
            .await
            .insert(job_id.to_string(), tx);
        rx
    }

    pub async fn resolve_gate(&self, job_id: &str, decision: ApprovalDecision) -> bool {
        if let Some(tx) = self.pending_gates.lock().await.remove(job_id) {
            tx.send(decision).is_ok()
        } else {
            false
        }
    }
}

fn emit_automation_event(state: &AppState, event_type: &str, payload: serde_json::Value) {
    let mut obj = match payload {
        serde_json::Value::Object(map) => map,
        _ => serde_json::Map::new(),
    };
    obj.insert(
        "type".to_string(),
        serde_json::Value::String(event_type.to_string()),
    );
    let _ = state.tx.send(serde_json::Value::Object(obj).to_string());
}

async fn connect_profile_cdp(
    state: &AppState,
    browser_id: &str,
    workspace_id: &str,
    auto_launch: bool,
    headless: Option<bool>,
    start_url: Option<String>,
) -> Result<(CdpSession, Option<u16>, Option<String>), ApiError> {
    let bid = browser_id.to_string();
    let profile = state
        .db
        .read(move |db| Ok(db.browsers().get_browser(&bid)?))
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Browser profile '{browser_id}' not found")))?;

    if profile.workspace_id != workspace_id {
        return Err(ApiError::Conflict(format!(
            "WORKSPACE_MISMATCH: Browser profile '{}' belongs to workspace '{}', not '{}'.",
            browser_id, profile.workspace_id, workspace_id
        )));
    }

    let session_info = if let Some(live) = find_live_session(browser_id).await {
        live
    } else if auto_launch {
        launch_browser_session(
            state,
            browser_id,
            LaunchSessionParams {
                headless,
                start_url,
                ..Default::default()
            },
        )
        .await?
    } else {
        return Err(ApiError::Conflict(format!(
            "Browser profile '{browser_id}' is not running."
        )));
    };

    let cdp = CdpSession::connect_auto(
        session_info.debugging_port,
        session_info
            .user_data_dir
            .as_deref()
            .map(std::path::Path::new),
    )
    .await
    .map_err(|e| {
        ApiError::ExecutionFailed(format!("CDP connect failed for '{browser_id}': {e}"))
    })?;

    Ok((cdp, session_info.debugging_port, session_info.user_data_dir))
}

pub async fn start_recording(
    state: &AppState,
    req: StartRecordingRequest,
) -> Result<RecordingSessionResponse, ApiError> {
    let (cdp, port, dir) = connect_profile_cdp(
        state,
        &req.browser_id,
        &req.workspace_id,
        true,
        Some(false),
        req.start_url.clone(),
    )
    .await?;

    if let Some(url) = req
        .start_url
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
    {
        cdp.navigate(url)
            .await
            .map_err(|e| ApiError::ExecutionFailed(format!("Navigate failed: {e}")))?;
    }

    cdp.recorder_engine()
        .install_recorder()
        .await
        .map_err(|e| ApiError::ExecutionFailed(format!("Recorder install failed: {e}")))?;

    let session_id = format!("rec_{}", uuid::Uuid::new_v4().simple());
    let active = ActiveRecording {
        session_id: session_id.clone(),
        workspace_id: req.workspace_id.clone(),
        debugging_port: port,
        user_data_dir: dir,
        events: Vec::new(),
    };
    AutomationCoordinator::global()
        .recordings
        .write()
        .await
        .insert(req.browser_id.clone(), active);

    Ok(RecordingSessionResponse {
        session_id,
        workspace_id: req.workspace_id,
        browser_id: req.browser_id,
        active: true,
        events: Vec::new(),
    })
}

pub async fn poll_recording(
    workspace_id: &str,
    browser_id: &str,
) -> Result<RecordingSessionResponse, ApiError> {
    const MAX_RECORDED_EVENTS: usize = 500;

    let (session_id, debugging_port, user_data_dir) = {
        let guard = AutomationCoordinator::global().recordings.read().await;
        let rec = guard.get(browser_id).ok_or_else(|| {
            ApiError::NotFound(format!("No active recording on browser '{browser_id}'"))
        })?;
        if rec.workspace_id != workspace_id {
            return Err(ApiError::Conflict(format!(
                "WORKSPACE_MISMATCH: Recording on '{browser_id}' belongs to another workspace."
            )));
        }
        (
            rec.session_id.clone(),
            rec.debugging_port,
            rec.user_data_dir.clone(),
        )
    };

    // Perform CDP network I/O without holding the global recordings write lock.
    let mut drained = if let Ok(cdp) = CdpSession::connect_auto(
        debugging_port,
        user_data_dir.as_deref().map(std::path::Path::new),
    )
    .await
        && let Ok(events) = cdp.recorder_engine().poll_recorded_events().await
    {
        events
    } else {
        Vec::new()
    };

    let mut guard = AutomationCoordinator::global().recordings.write().await;
    let rec = guard.get_mut(browser_id).ok_or_else(|| {
        ApiError::NotFound(format!("No active recording on browser '{browser_id}'"))
    })?;
    if rec.session_id != session_id {
        return Err(ApiError::Conflict(format!(
            "Recording session changed on browser '{browser_id}'."
        )));
    }
    if !drained.is_empty() {
        let remaining = MAX_RECORDED_EVENTS.saturating_sub(rec.events.len());
        if remaining > 0 {
            drained.truncate(remaining);
            rec.events.append(&mut drained);
        }
    }

    Ok(RecordingSessionResponse {
        session_id: rec.session_id.clone(),
        workspace_id: rec.workspace_id.clone(),
        browser_id: browser_id.to_string(),
        active: true,
        events: rec
            .events
            .iter()
            .cloned()
            .map(RecordedEventDto::from)
            .collect(),
    })
}

pub async fn stop_recording_and_save(
    state: &AppState,
    req: StopRecordingRequest,
) -> Result<ActionBlockDto, ApiError> {
    if req.unique_id.trim().is_empty() || req.name.trim().is_empty() {
        return Err(ApiError::BadRequest(
            "uniqueId and name are required to save a recorded block".to_string(),
        ));
    }

    let mut rec = {
        let mut guard = AutomationCoordinator::global().recordings.write().await;
        let existing = guard.get(&req.browser_id).ok_or_else(|| {
            ApiError::NotFound(format!(
                "No active recording on browser '{}'",
                req.browser_id
            ))
        })?;
        if existing.workspace_id != req.workspace_id {
            return Err(ApiError::Conflict(format!(
                "WORKSPACE_MISMATCH: Recording on '{}' belongs to another workspace.",
                req.browser_id
            )));
        }
        guard.remove(&req.browser_id).ok_or_else(|| {
            ApiError::NotFound(format!(
                "No active recording on browser '{}'",
                req.browser_id
            ))
        })?
    };

    if let Ok(cdp) = CdpSession::connect_auto(
        rec.debugging_port,
        rec.user_data_dir.as_deref().map(std::path::Path::new),
    )
    .await
        && let Ok(mut final_events) = cdp.recorder_engine().stop_recorder().await
    {
        rec.events.append(&mut final_events);
    }

    let block_req = convert_recorded_events_to_block(
        &req.workspace_id,
        &req.unique_id,
        &req.name,
        &req.description,
        &rec.events,
    );
    upsert_action_block_record(state, block_req).await
}

pub async fn upsert_action_block_record(
    state: &AppState,
    req: super::models::UpsertActionBlockRequest,
) -> Result<ActionBlockDto, ApiError> {
    if req.workspace_id.trim().is_empty()
        || req.unique_id.trim().is_empty()
        || req.name.trim().is_empty()
    {
        return Err(ApiError::BadRequest(
            "workspaceId, uniqueId, and name are required".to_string(),
        ));
    }
    let now = chrono::Utc::now().to_rfc3339();
    let any_sensitive = req.is_sensitive
        || req
            .steps
            .iter()
            .any(|s| s.is_sensitive || s.kind == ActionStepKind::ApprovalGate);
    let params_json = serde_json::to_string(&req.params_schema)?;
    let steps_json = serde_json::to_string(&req.steps)?;
    let input = UpsertActionBlockRecord {
        id: format!("blk_{}", uuid::Uuid::new_v4().simple()),
        workspace_id: req.workspace_id.trim().to_string(),
        unique_id: req.unique_id.trim().to_string(),
        name: req.name.trim().to_string(),
        description: req.description.trim().to_string(),
        domain_pattern: if req.domain_pattern.trim().is_empty() {
            "*".to_string()
        } else {
            req.domain_pattern.trim().to_string()
        },
        params_schema_json: params_json,
        steps_json,
        is_sensitive: any_sensitive,
    };

    let saved = state
        .db
        .write(move |db| Ok(db.automation().upsert_action_block(&input, &now)?))
        .await?;
    Ok(ActionBlockDto::from(saved))
}

pub async fn start_workflow_runs(
    state: &AppState,
    workflow_id_or_slug: &str,
    req: RunWorkflowRequest,
) -> Result<RunWorkflowResponse, ApiError> {
    if req.workspace_id.trim().is_empty() || req.browser_ids.is_empty() {
        return Err(ApiError::BadRequest(
            "workspaceId and at least one browserId are required".to_string(),
        ));
    }

    let ws_id = req.workspace_id.trim().to_string();
    let wf_key = workflow_id_or_slug.trim().to_string();
    let browser_ids = req.browser_ids.clone();

    let (wf_rec, valid_browsers, host_max_sessions) = state
        .db
        .read({
            let ws_id = ws_id.clone();
            let wf_key = wf_key.clone();
            let browser_ids = browser_ids.clone();
            move |db| {
                let wf = db.automation().get_workflow(&ws_id, &wf_key)?;
                let mut profiles = Vec::with_capacity(browser_ids.len());
                for bid in &browser_ids {
                    let p = db.browsers().get_browser(bid)?;
                    profiles.push((bid.clone(), p));
                }
                let settings = db.settings().get_settings().unwrap_or_default();
                let max_cap = settings.resources.max_concurrent_sessions.max(1) as usize;
                Ok((wf, profiles, max_cap))
            }
        })
        .await?;

    let workflow = wf_rec.ok_or_else(|| {
        ApiError::NotFound(format!(
            "Workflow '{workflow_id_or_slug}' not found in workspace '{ws_id}'"
        ))
    })?;
    if workflow.workspace_id != ws_id {
        return Err(ApiError::Conflict(format!(
            "WORKSPACE_MISMATCH: Workflow '{}' belongs to workspace '{}'.",
            workflow.id, workflow.workspace_id
        )));
    }

    for (bid, prof_opt) in valid_browsers {
        let prof = prof_opt
            .ok_or_else(|| ApiError::NotFound(format!("Browser profile '{bid}' not found")))?;
        if prof.workspace_id != ws_id {
            return Err(ApiError::Conflict(format!(
                "WORKSPACE_MISMATCH: Browser profile '{}' belongs to workspace '{}', not '{}'.",
                bid, prof.workspace_id, ws_id
            )));
        }
    }

    let wf_dto = WorkflowDefinitionDto::from(workflow);
    let concurrency = (wf_dto.max_concurrency.max(1) as usize).min(host_max_sessions.max(1));

    let mut run_ids = Vec::with_capacity(browser_ids.len());
    let queued_entries: Vec<(String, String, String)> = browser_ids
        .iter()
        .map(|bid| {
            let run_id = format!("run_{}", uuid::Uuid::new_v4().simple());
            let name = format!("{} · {}", wf_dto.name, bid);
            run_ids.push(run_id.clone());
            (run_id, bid.clone(), name)
        })
        .collect();
    let r_ws = ws_id.clone();
    let r_wf = wf_dto.id.clone();
    state
        .db
        .write(move |db| {
            Ok(db.jobs().create_automation_runs_batch(
                &r_ws,
                &r_wf,
                &queued_entries,
                &json!({ "workflowId": &r_wf }),
                &json!({}),
                "queued",
            )?)
        })
        .await?;

    let state_bg = state.clone();
    let params_bg = req.params;
    let headless_bg = req.headless;
    let paired_runs: Vec<(String, String)> = run_ids.iter().cloned().zip(browser_ids).collect();

    tokio::spawn(async move {
        let semaphore = Arc::new(Semaphore::new(concurrency));
        let mut handles = Vec::with_capacity(paired_runs.len());
        for (run_id, bid) in paired_runs {
            let permit = semaphore.clone().acquire_owned().await;
            let Ok(permit) = permit else { break };
            let st = state_bg.clone();
            let wf = wf_dto.clone();
            let prms = params_bg.clone();
            handles.push(tokio::spawn(async move {
                let _permit = permit;
                run_single_profile_workflow(&st, &run_id, &bid, &wf, &prms, headless_bg).await;
            }));
        }
        for handle in handles {
            let _ = handle.await;
        }
    });

    Ok(RunWorkflowResponse {
        run_ids,
        status: "queued".to_string(),
    })
}

const LOG_BATCH_FLUSH_SIZE: usize = 10;

/// Buffers step logs in memory and writes them in SQLite transactions while keeping SSE telemetry immediate.
struct RunLogBuffer {
    entries: Vec<(String, String)>,
}

impl RunLogBuffer {
    fn new() -> Self {
        Self {
            entries: Vec::with_capacity(LOG_BATCH_FLUSH_SIZE),
        }
    }

    async fn push(
        &mut self,
        state: &AppState,
        run_id: &str,
        log_type: &str,
        message: &str,
        masker: &RunSecretMasker,
    ) {
        let safe_msg = masker.mask(message);
        emit_automation_event(
            state,
            "automation_run_log",
            json!({
                "runId": run_id,
                "logType": log_type,
                "message": safe_msg,
            }),
        );
        self.entries.push((log_type.to_string(), safe_msg));
        if self.entries.len() >= LOG_BATCH_FLUSH_SIZE {
            self.flush(state, run_id).await;
        }
    }

    async fn flush(&mut self, state: &AppState, run_id: &str) {
        if self.entries.is_empty() {
            return;
        }
        let batch = std::mem::take(&mut self.entries);
        let r_id = run_id.to_string();
        let _ = state
            .db
            .write(move |db| Ok(db.jobs().insert_logs_batch(&r_id, &batch)?))
            .await;
    }
}

async fn append_masked_log(
    state: &AppState,
    run_id: &str,
    log_type: &str,
    message: &str,
    masker: &RunSecretMasker,
) {
    let mut buf = RunLogBuffer::new();
    buf.push(state, run_id, log_type, message, masker).await;
    buf.flush(state, run_id).await;
}

async fn update_run_status(state: &AppState, run_id: &str, status: &str) {
    let r_id = run_id.to_string();
    let st = status.to_string();
    let _ = state
        .db
        .write(move |db| Ok(db.jobs().update_job_status(&r_id, &st)?))
        .await;
    emit_automation_event(
        state,
        "automation_run_updated",
        json!({
            "runId": run_id,
            "status": status,
        }),
    );
}

async fn record_block_score(state: &AppState, workspace_id: &str, block_id: &str, passed: bool) {
    let ws = workspace_id.to_string();
    let bid = block_id.to_string();
    let now = chrono::Utc::now().to_rfc3339();
    let _ = state
        .db
        .write(move |db| {
            Ok(db
                .automation()
                .record_action_block_outcome(&ws, &bid, passed, &now)?)
        })
        .await;
}

async fn run_single_profile_workflow(
    state: &AppState,
    run_id: &str,
    browser_id: &str,
    workflow: &WorkflowDefinitionDto,
    runtime_params: &BTreeMap<String, String>,
    headless: Option<bool>,
) {
    let started = std::time::Instant::now();
    let mut masker = RunSecretMasker::default();
    let mut log_buf = RunLogBuffer::new();
    let secret_store = SecretStore::for_data_dir(&state.config.data_dir);

    update_run_status(state, run_id, "running").await;
    log_buf
        .push(
            state,
            run_id,
            "info",
            &format!(
                "Starting workflow '{}' on profile '{}'",
                workflow.name, browser_id
            ),
            &masker,
        )
        .await;

    let (cdp, _, _) = match connect_profile_cdp(
        state,
        browser_id,
        &workflow.workspace_id,
        true,
        headless,
        None,
    )
    .await
    {
        Ok(ok) => ok,
        Err(err) => {
            log_buf
                .push(state, run_id, "error", &err.to_string(), &masker)
                .await;
            log_buf.flush(state, run_id).await;
            finish_automation_run(
                state,
                run_id,
                "failed",
                started.elapsed().as_millis() as i64,
            )
            .await;
            return;
        }
    };

    let mut extracted = json!({});

    // Preload all unique stage action blocks once to avoid N+1 DB reads in the pipeline loop.
    let preloaded_blocks = {
        let ws = workflow.workspace_id.clone();
        let block_ids: Vec<String> = workflow
            .pipeline
            .iter()
            .map(|s| s.block_id.clone())
            .collect();
        state
            .db
            .read(move |db| {
                let mut map = std::collections::HashMap::with_capacity(block_ids.len());
                for bid in block_ids {
                    if let std::collections::hash_map::Entry::Vacant(e) = map.entry(bid)
                        && let Some(rec) = db.automation().get_action_block(&ws, e.key())?
                    {
                        e.insert(rec);
                    }
                }
                Ok(map)
            })
            .await
            .unwrap_or_default()
    };

    for stage in &workflow.pipeline {
        let Some(block_rec) = preloaded_blocks.get(&stage.block_id).cloned() else {
            log_buf
                .push(
                    state,
                    run_id,
                    "error",
                    &format!("Action block '{}' not found", stage.block_id),
                    &masker,
                )
                .await;
            log_buf.flush(state, run_id).await;
            finish_automation_run(
                state,
                run_id,
                "failed",
                started.elapsed().as_millis() as i64,
            )
            .await;
            return;
        };

        let block = ActionBlockDto::from(block_rec);
        let mut merged_params = stage.params.clone();
        for (k, v) in runtime_params {
            merged_params.insert(k.clone(), v.clone());
        }
        if let Some(obj) = extracted.as_object() {
            for (ek, ev) in obj {
                let val_str = ev
                    .as_str()
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| ev.to_string());
                merged_params.insert(format!("prev.{ek}"), val_str);
            }
        }

        if stage.require_approval {
            log_buf.flush(state, run_id).await;
            if !wait_for_approval_gate(
                state,
                run_id,
                &stage.id,
                &format!("Approve stage '{}'", block.name),
                "stage_gate",
                &block.unique_id,
                &masker,
            )
            .await
            {
                finish_automation_run(
                    state,
                    run_id,
                    "cancelled",
                    started.elapsed().as_millis() as i64,
                )
                .await;
                return;
            }
        }

        for step in &block.steps {
            if step.kind == ActionStepKind::ApprovalGate {
                log_buf.flush(state, run_id).await;
                let target_preview = masker.mask(step.selector.as_deref().unwrap_or(&step.label));
                let allowed = wait_for_approval_gate(
                    state,
                    run_id,
                    &step.id,
                    &step.label,
                    "approval_gate",
                    &target_preview,
                    &masker,
                )
                .await;
                if !allowed {
                    finish_automation_run(
                        state,
                        run_id,
                        "cancelled",
                        started.elapsed().as_millis() as i64,
                    )
                    .await;
                    return;
                }
                continue;
            }

            let mut step_result = Ok(());
            let max_step_retries = step.max_retries.unwrap_or(stage.max_retries).min(3);
            for attempt in 0..=max_step_retries {
                if attempt > 0 {
                    log_buf
                        .push(
                            state,
                            run_id,
                            "warning",
                            &format!(
                                "Retrying step '{}' (attempt {}/{})",
                                step.label,
                                attempt + 1,
                                max_step_retries + 1
                            ),
                            &masker,
                        )
                        .await;
                    tokio::time::sleep(Duration::from_millis(350)).await;
                }
                step_result = run_single_step(
                    state,
                    run_id,
                    &cdp,
                    &block,
                    step,
                    &merged_params,
                    &secret_store,
                    &mut masker,
                    &mut log_buf,
                    &mut extracted,
                )
                .await;
                if step_result.is_ok() {
                    break;
                }
            }

            if let Err(err_msg) = step_result {
                log_buf
                    .push(state, run_id, "error", &err_msg, &masker)
                    .await;
                log_buf.flush(state, run_id).await;
                record_block_score(state, &workflow.workspace_id, &block.id, false).await;
                finish_automation_run(
                    state,
                    run_id,
                    "failed",
                    started.elapsed().as_millis() as i64,
                )
                .await;
                return;
            }
        }

        record_block_score(state, &workflow.workspace_id, &block.id, true).await;
        log_buf.flush(state, run_id).await;
    }

    log_buf.flush(state, run_id).await;

    let r_id = run_id.to_string();
    let duration = started.elapsed().as_millis() as i64;
    let res_val = extracted;
    let _ = state
        .db
        .write(move |db| {
            Ok(db
                .jobs()
                .finish_job(&r_id, "completed", &res_val, duration)?)
        })
        .await;
    emit_automation_event(
        state,
        "automation_run_updated",
        json!({ "runId": run_id, "status": "completed" }),
    );
}

async fn finish_automation_run(state: &AppState, run_id: &str, status: &str, duration: i64) {
    let r_id = run_id.to_string();
    let st = status.to_string();
    let _ = state
        .db
        .write(move |db| Ok(db.jobs().finish_job(&r_id, &st, &json!({}), duration)?))
        .await;
    emit_automation_event(
        state,
        "automation_run_updated",
        json!({ "runId": run_id, "status": status }),
    );
}

async fn wait_for_approval_gate(
    state: &AppState,
    run_id: &str,
    step_id: &str,
    label: &str,
    kind: &str,
    target_preview: &str,
    masker: &RunSecretMasker,
) -> bool {
    let gate = PendingGateInfo {
        step_id: step_id.to_string(),
        step_label: label.to_string(),
        action_kind: kind.to_string(),
        target_preview: target_preview.to_string(),
        requested_at: chrono::Utc::now().to_rfc3339(),
    };
    let gate_val = gate_payload_json(&gate);
    let r_id = run_id.to_string();
    let g_clone = gate_val.clone();
    let _ = state
        .db
        .write(move |db| {
            Ok(db
                .jobs()
                .set_pending_gate(&r_id, Some(&g_clone), "awaiting_approval")?)
        })
        .await;

    append_masked_log(
        state,
        run_id,
        "warning",
        &format!("Awaiting approval: {label}"),
        masker,
    )
    .await;
    emit_automation_event(
        state,
        "automation_gate_requested",
        json!({
            "runId": run_id,
            "status": "awaiting_approval",
            "pendingGate": gate_val,
        }),
    );

    let rx = AutomationCoordinator::global().register_gate(run_id).await;
    let outcome = tokio::time::timeout(Duration::from_secs(600), rx).await;

    let clear_id = run_id.to_string();
    let _ = state
        .db
        .write(move |db| Ok(db.jobs().set_pending_gate(&clear_id, None, "running")?))
        .await;

    match outcome {
        Ok(Ok(ApprovalDecision::Allow)) => {
            append_masked_log(
                state,
                run_id,
                "info",
                &format!("Approved gate: {label}"),
                masker,
            )
            .await;
            emit_automation_event(
                state,
                "automation_run_updated",
                json!({ "runId": run_id, "status": "running" }),
            );
            true
        }
        _ => {
            append_masked_log(
                state,
                run_id,
                "error",
                &format!("Gate blocked or timed out: {label}"),
                masker,
            )
            .await;
            false
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn run_single_step(
    state: &AppState,
    run_id: &str,
    cdp: &CdpSession,
    block: &ActionBlockDto,
    step: &ActionStep,
    params: &BTreeMap<String, String>,
    secret_store: &SecretStore,
    masker: &mut RunSecretMasker,
    log_buf: &mut RunLogBuffer,
    extracted: &mut serde_json::Value,
) -> Result<(), String> {
    let timeout = Duration::from_millis(step.timeout_ms.unwrap_or(8_000).clamp(500, 60_000));
    match step.kind {
        ActionStepKind::Navigate => {
            let raw_url = step.url.as_deref().unwrap_or("");
            let target = render_template(raw_url, params);
            if target.trim().is_empty() {
                return Err(format!("Navigate step '{}' has empty URL", step.label));
            }
            log_buf
                .push(
                    state,
                    run_id,
                    "info",
                    &format!("Navigating to {target}"),
                    masker,
                )
                .await;
            cdp.navigate(&target).await?;
        }
        ActionStepKind::Wait => {
            let ms = step.timeout_ms.unwrap_or(1_000).clamp(100, 30_000);
            tokio::time::sleep(Duration::from_millis(ms)).await;
        }
        ActionStepKind::VisionClick => {
            let (Some(x), Some(y)) = (
                step.x.filter(|v| v.is_finite() && *v >= 0.0),
                step.y.filter(|v| v.is_finite() && *v >= 0.0),
            ) else {
                return Err(format!(
                    "VisionClick step '{}' requires non-negative viewport coordinates (x, y)",
                    step.label
                ));
            };
            log_buf
                .push(
                    state,
                    run_id,
                    "info",
                    &format!("Vision clicking '{}' at ({x:.0}, {y:.0})", step.label),
                    masker,
                )
                .await;
            cdp.interaction_engine().click_at(x, y).await?;
        }
        ActionStepKind::Click | ActionStepKind::Type | ActionStepKind::Extract => {
            let mut candidates = Vec::new();
            if let Some(primary) = step.selector.as_deref() {
                candidates.push(primary.to_string());
            }
            candidates.extend(step.fallbacks.clone());
            let ordered = ElementEngine::normalize_selector_candidates(&candidates);
            if ordered.is_empty() {
                return Err(format!("Step '{}' has no selector", step.label));
            }

            let resolved = cdp
                .element_engine()
                .resolve_with_fallbacks(&ordered, timeout)
                .await;
            let (matched_sel, bbox) = match resolved {
                Ok(hit) => {
                    if ordered.first().map(String::as_str) != Some(hit.0.as_str()) {
                        log_buf
                            .push(
                                state,
                                run_id,
                                "info",
                                &format!(
                                    "Fallback selector matched for '{}': {}",
                                    step.label, hit.0
                                ),
                                masker,
                            )
                            .await;
                    }
                    hit
                }
                Err(first_err) => {
                    // Stage v2 self-heal candidate from secret-redacted DOM snapshot
                    if let Ok(snap) = cdp
                        .recorder_engine()
                        .extract_accessible_dom_snippet(60)
                        .await
                        && let Some((healed_sel, healed_fb, rationale)) =
                            recover_selector_from_snapshot(step, &snap, None)
                        && let Some(cand_steps) = super::self_heal::build_healed_steps(
                            block,
                            &step.id,
                            healed_sel.clone(),
                            healed_fb,
                        )
                    {
                        let ws = block.workspace_id.clone();
                        let bid = block.id.clone();
                        let cand_json = serde_json::to_string(&cand_steps)
                            .map_err(|e| format!("Failed serializing self-heal candidate: {e}"))?;
                        let now = chrono::Utc::now().to_rfc3339();
                        if let Err(err) = state
                            .db
                            .write(move |db| {
                                Ok(db
                                    .automation()
                                    .stage_self_heal_candidate(&ws, &bid, &cand_json, &now)?)
                            })
                            .await
                        {
                            tracing::warn!(
                                "Failed staging self-heal candidate for block '{}': {}",
                                block.id,
                                err
                            );
                        }
                        log_buf
                            .push(
                                state,
                                run_id,
                                "warning",
                                &format!("Staged self-heal v2 for '{}': {rationale}", step.label),
                                masker,
                            )
                            .await;
                        if !step.is_sensitive {
                            cdp.element_engine()
                                .resolve_with_fallbacks(&[healed_sel], timeout)
                                .await?
                        } else {
                            return Err(format!(
                                "Sensitive step '{}' failed selector lookup; staged v2 for review ({first_err})",
                                step.label
                            ));
                        }
                    } else {
                        return Err(first_err);
                    }
                }
            };

            let cx = bbox.x + bbox.width / 2.0;
            let cy = bbox.y + bbox.height / 2.0;
            match step.kind {
                ActionStepKind::Click => {
                    log_buf
                        .push(
                            state,
                            run_id,
                            "info",
                            &format!("Clicking '{}' ({matched_sel})", step.label),
                            masker,
                        )
                        .await;
                    cdp.interaction_engine().click_at(cx, cy).await?;
                }
                ActionStepKind::Type => {
                    let template = step.value.as_deref().unwrap_or("");
                    let (plaintext, is_secret) =
                        resolve_step_input_value(template, params, secret_store, masker)?;
                    log_buf
                        .push(
                            state,
                            run_id,
                            "info",
                            &format!(
                                "Typing into '{}' ({})",
                                step.label,
                                if is_secret { "vault://***" } else { template }
                            ),
                            masker,
                        )
                        .await;
                    cdp.interaction_engine().click_at(cx, cy).await?;
                    cdp.element_engine()
                        .manipulate_form_element(&matched_sel, 0, "text", "", true, None)
                        .await
                        .map_err(|e| {
                            format!("Failed clearing input '{}' before typing: {e}", step.label)
                        })?;
                    cdp.interaction_engine().type_text(&plaintext).await?;
                }
                ActionStepKind::Extract => {
                    let val = cdp
                        .element_engine()
                        .get_text(&matched_sel, Some(0), false, false)
                        .await?;
                    if let Some(key) = step.extract_key.as_deref()
                        && let Some(obj) = extracted.as_object_mut()
                    {
                        obj.insert(key.to_string(), val);
                    }
                    log_buf
                        .push(
                            state,
                            run_id,
                            "success",
                            &format!("Extracted '{}' from {}", step.label, matched_sel),
                            masker,
                        )
                        .await;
                }
                _ => {}
            }
        }
        ActionStepKind::ApprovalGate => {}
    }

    Ok(())
}

pub async fn resolve_run_approval(
    state: &AppState,
    run_id: &str,
    req: ApproveRunRequest,
) -> Result<AutomationRunDto, ApiError> {
    let ws = req.workspace_id.trim().to_string();
    let r_id = run_id.to_string();
    let run_opt = state
        .db
        .read(move |db| Ok(db.jobs().get_automation_run(&ws, &r_id)?))
        .await?;

    let existing = run_opt.ok_or_else(|| {
        ApiError::NotFound(format!("Automation run '{run_id}' not found in workspace"))
    })?;
    if existing.status != "awaiting_approval" {
        return Err(ApiError::Conflict(format!(
            "Run '{run_id}' is '{}' (expected awaiting_approval)",
            existing.status
        )));
    }

    let decision = match req.decision.trim().to_ascii_lowercase().as_str() {
        "allow" | "approve" => ApprovalDecision::Allow,
        "block" | "deny" | "cancel" => ApprovalDecision::Block,
        other => {
            return Err(ApiError::BadRequest(format!(
                "Invalid approval decision '{other}' (expected 'allow' or 'block')"
            )));
        }
    };

    let delivered = AutomationCoordinator::global()
        .resolve_gate(run_id, decision)
        .await;
    if !delivered {
        // Gate channel was lost (e.g. daemon restarted): fail-closed cancel.
        let r_id = run_id.to_string();
        state
            .db
            .write(move |db| Ok(db.jobs().set_pending_gate(&r_id, None, "cancelled")?))
            .await?;
    }

    get_automation_run_dto(state, &req.workspace_id, run_id).await
}

pub async fn get_automation_run_dto(
    state: &AppState,
    workspace_id: &str,
    run_id: &str,
) -> Result<AutomationRunDto, ApiError> {
    let ws = workspace_id.trim().to_string();
    let r_id = run_id.to_string();
    let (rec_opt, logs) = state
        .db
        .read(move |db| {
            let rec = db.jobs().get_automation_run(&ws, &r_id)?;
            let raw_logs = if rec.is_some() {
                db.jobs().get_job_logs(&r_id)?
            } else {
                Vec::new()
            };
            Ok((rec, raw_logs))
        })
        .await?;

    let rec = rec_opt
        .ok_or_else(|| ApiError::NotFound(format!("Automation run '{run_id}' not found")))?;
    let log_dtos = logs
        .into_iter()
        .map(|l| AutomationRunLogDto {
            id: l.id,
            log_type: l.log_type,
            message: l.message,
            created_at: l.created_at,
        })
        .collect();
    Ok(AutomationRunDto::from_record(rec, log_dtos))
}

pub async fn list_automation_runs_dto(
    state: &AppState,
    workspace_id: &str,
    limit: i64,
) -> Result<Vec<AutomationRunDto>, ApiError> {
    let ws = workspace_id.trim().to_string();
    let rows: Vec<AutomationRunRecord> = state
        .db
        .read(move |db| Ok(db.jobs().list_automation_runs(&ws, limit)?))
        .await?;
    Ok(rows
        .into_iter()
        .map(|r| AutomationRunDto::from_record(r, Vec::new()))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn approval_gate_resolves_allow_and_block_decisions() {
        let coord = AutomationCoordinator::global();
        let rx_allow = coord.register_gate("run_gate_allow").await;
        assert!(
            coord
                .resolve_gate("run_gate_allow", ApprovalDecision::Allow)
                .await
        );
        assert_eq!(rx_allow.await.unwrap(), ApprovalDecision::Allow);
        // Second resolution returns false because channel was consumed
        assert!(
            !coord
                .resolve_gate("run_gate_allow", ApprovalDecision::Block)
                .await
        );

        let rx_block = coord.register_gate("run_gate_block").await;
        assert!(
            coord
                .resolve_gate("run_gate_block", ApprovalDecision::Block)
                .await
        );
        assert_eq!(rx_block.await.unwrap(), ApprovalDecision::Block);
    }
}
