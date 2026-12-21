use super::models::{
    ActionBlockDto, ActionStepKind, ApproveRunRequest, AutomationRunDto, PendingGateInfo,
    RunSecretMasker, RunWorkflowRequest, RunWorkflowResponse, WorkflowDefinitionDto,
    gate_payload_json,
};
use super::recording::connect_profile_cdp;
use super::step_executor::{StepContext, run_single_step};
use super::store::{
    RunLogBuffer, append_masked_log, emit_automation_event, finish_automation_run,
    get_automation_run_dto, record_block_score, update_run_status,
};
use crate::AppState;
use crate::core::error::ApiError;
use crate::core::secrets::SecretStore;
use serde_json::json;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::sync::{Mutex, Semaphore, oneshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalDecision {
    Allow,
    Block,
}

struct GateRegistry {
    pending_gates: Mutex<HashMap<String, oneshot::Sender<ApprovalDecision>>>,
}

impl GateRegistry {
    fn global() -> &'static Self {
        static GATES: OnceLock<GateRegistry> = OnceLock::new();
        GATES.get_or_init(|| Self {
            pending_gates: Mutex::new(HashMap::new()),
        })
    }

    async fn register_gate(&self, job_id: &str) -> oneshot::Receiver<ApprovalDecision> {
        let (tx, rx) = oneshot::channel();
        self.pending_gates
            .lock()
            .await
            .insert(job_id.to_string(), tx);
        rx
    }

    async fn resolve_gate(&self, job_id: &str, decision: ApprovalDecision) -> bool {
        if let Some(tx) = self.pending_gates.lock().await.remove(job_id) {
            tx.send(decision).is_ok()
        } else {
            false
        }
    }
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
                json!({}),
                started.elapsed().as_millis() as i64,
            )
            .await;
            return;
        }
    };

    let mut extracted = json!({});

    // Preload unique stage action blocks once to avoid N+1 DB reads in the pipeline loop.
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
                json!({}),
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
                    json!({}),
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
                if !wait_for_approval_gate(
                    state,
                    run_id,
                    &step.id,
                    &step.label,
                    "approval_gate",
                    &target_preview,
                    &masker,
                )
                .await
                {
                    finish_automation_run(
                        state,
                        run_id,
                        "cancelled",
                        json!({}),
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
                let mut ctx = StepContext {
                    state,
                    run_id,
                    cdp: &cdp,
                    block: &block,
                    params: &merged_params,
                    secret_store: &secret_store,
                    masker: &mut masker,
                    log_buf: &mut log_buf,
                    extracted: &mut extracted,
                };
                let outcome = run_single_step(&mut ctx, step).await;
                if let Some(cand) = outcome.staged_heal {
                    let ws = cand.workspace_id;
                    let bid = cand.block_id;
                    let json = cand.steps_json;
                    let now = chrono::Utc::now().to_rfc3339();
                    if let Err(err) = state
                        .db
                        .write(move |db| {
                            Ok(db
                                .automation()
                                .stage_self_heal_candidate(&ws, &bid, &json, &now)?)
                        })
                        .await
                    {
                        tracing::warn!(
                            "Failed staging self-heal candidate for block '{}': {}",
                            step.label,
                            err
                        );
                    }
                    log_buf
                        .push(
                            state,
                            run_id,
                            "warning",
                            &format!(
                                "Staged self-heal v2 for '{}': {}",
                                step.label, cand.rationale
                            ),
                            &masker,
                        )
                        .await;
                }
                step_result = outcome.result;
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
                    json!({}),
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
    finish_automation_run(
        state,
        run_id,
        "completed",
        extracted,
        started.elapsed().as_millis() as i64,
    )
    .await;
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

    let rx = GateRegistry::global().register_gate(run_id).await;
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

    let delivered = GateRegistry::global().resolve_gate(run_id, decision).await;
    if !delivered {
        let r_id = run_id.to_string();
        state
            .db
            .write(move |db| Ok(db.jobs().set_pending_gate(&r_id, None, "cancelled")?))
            .await?;
    }

    get_automation_run_dto(state, &req.workspace_id, run_id).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn approval_gate_resolves_allow_and_block_decisions() {
        let coord = GateRegistry::global();
        let rx_allow = coord.register_gate("run_gate_allow").await;
        assert!(
            coord
                .resolve_gate("run_gate_allow", ApprovalDecision::Allow)
                .await
        );
        assert_eq!(rx_allow.await.unwrap(), ApprovalDecision::Allow);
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
