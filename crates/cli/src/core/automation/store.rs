use super::models::{
    ActionBlockDto, ActionStepKind, AutomationRunDto, AutomationRunLogDto, RunSecretMasker,
    UpsertActionBlockRequest,
};
use crate::AppState;
use crate::core::error::ApiError;
use crate::infrastructure::db::{AutomationRunRecord, UpsertActionBlockRecord};
use serde_json::json;

const LOG_BATCH_FLUSH_SIZE: usize = 10;

pub(super) fn emit_automation_event(
    state: &AppState,
    event_type: &str,
    payload: serde_json::Value,
) {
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

/// Buffers step logs in memory and writes them in SQLite transactions while keeping SSE telemetry immediate.
pub(super) struct RunLogBuffer {
    entries: Vec<(String, String)>,
}

impl RunLogBuffer {
    pub(super) fn new() -> Self {
        Self {
            entries: Vec::with_capacity(LOG_BATCH_FLUSH_SIZE),
        }
    }

    pub(super) async fn push(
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

    pub(super) async fn flush(&mut self, state: &AppState, run_id: &str) {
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

pub(super) async fn append_masked_log(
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

pub(super) async fn update_run_status(state: &AppState, run_id: &str, status: &str) {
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

pub(super) async fn record_block_score(
    state: &AppState,
    workspace_id: &str,
    block_id: &str,
    passed: bool,
) {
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

pub(super) async fn finish_automation_run(
    state: &AppState,
    run_id: &str,
    status: &str,
    result: serde_json::Value,
    duration: i64,
) {
    let r_id = run_id.to_string();
    let st = status.to_string();
    let _ = state
        .db
        .write(move |db| Ok(db.jobs().finish_job(&r_id, &st, &result, duration)?))
        .await;
    emit_automation_event(
        state,
        "automation_run_updated",
        json!({ "runId": run_id, "status": status }),
    );
}

pub async fn upsert_action_block_record(
    state: &AppState,
    req: UpsertActionBlockRequest,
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
