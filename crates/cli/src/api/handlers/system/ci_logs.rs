use crate::core::error::ApiError;
use crate::core::process::{ProcessEngine, ProcessSpawnSpec};
pub use crate::core::system::ci_logs::{
    CiCacheEntry, CiLogFileEntry, CiLogsResponse, CiRunHistoryEntry, collect_ci_logs,
    collect_ci_logs_with_options, format_modified_iso, is_safe_log_filename, is_whitelisted_ci_log,
    read_run_history, resolve_ci_logs_dir, resolve_ci_repo_root, resolve_daemon_log_path,
};
use crate::core::workflows::{WorkflowCategory, scan_github_workflows};
use axum::Json;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use utoipa::{IntoParams, ToSchema};

const ALLOWED_CI_SUITES: &[&str] = &[
    "all",
    "secrets",
    "glossary",
    "core",
    "console",
    "vscode",
    "docker",
];

#[derive(Debug, Default, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
pub struct CiLogsQuery {
    pub include_content: Option<bool>,
}

struct HistoryLockGuard(PathBuf);

impl Drop for HistoryLockGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn acquire_history_lock(runs_dir: &Path) -> Result<HistoryLockGuard, ApiError> {
    std::fs::create_dir_all(runs_dir)
        .map_err(|e| ApiError::ExecutionFailed(format!("Failed to prepare runs dir: {e}")))?;
    let lock_path = runs_dir.join(".history.lock");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&lock_path)
        {
            Ok(_) => return Ok(HistoryLockGuard(lock_path)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if let Ok(meta) = std::fs::metadata(&lock_path)
                    && let Ok(modified) = meta.modified()
                    && modified
                        .elapsed()
                        .is_ok_and(|age| age > std::time::Duration::from_secs(30))
                {
                    let _ = std::fs::remove_file(&lock_path);
                    continue;
                }
                if std::time::Instant::now() >= deadline {
                    return Err(ApiError::ExecutionFailed(
                        "Timed out waiting for CI history lock".to_string(),
                    ));
                }
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Err(e) => {
                return Err(ApiError::ExecutionFailed(format!(
                    "Failed to lock CI history: {e}"
                )));
            }
        }
    }
}

fn write_json_atomic(path: &Path, body: &str) -> Result<(), ApiError> {
    let tmp = path.with_extension(format!("json.tmp.{}", std::process::id()));
    std::fs::write(&tmp, body)
        .map_err(|e| ApiError::ExecutionFailed(format!("Failed to write temp CI history: {e}")))?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        ApiError::ExecutionFailed(format!("Failed to replace CI history: {e}"))
    })
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CiRunRequest {
    pub suite: Option<String>,
    pub workflow_id: Option<String>,
    pub job_id: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CiRunResponse {
    pub started: bool,
    pub suite: String,
    pub run_id: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CiLogsDeleteResponse {
    pub deleted: usize,
}

#[utoipa::path(
    tag = "System",
    get,
    path = "/api/v1/system/ci-logs",
    operation_id = "get_ci_logs",
    summary = "Read local CI logs and cache metadata",
    params(CiLogsQuery),
    responses(
        (status = 200, description = "Whitelisted ci-*.log files and .ci-cache.json", body = CiLogsResponse)
    )
)]
pub async fn get_ci_logs(Query(query): Query<CiLogsQuery>) -> Json<CiLogsResponse> {
    let include_content = query.include_content.unwrap_or(false);
    let dir = resolve_ci_logs_dir();
    let mut response = tokio::task::spawn_blocking(move || {
        collect_ci_logs_with_options(Some(&dir), include_content)
    })
    .await
    .unwrap_or_else(|_| {
        collect_ci_logs_with_options(Some(&resolve_ci_logs_dir()), include_content)
    });
    let engine = ProcessEngine::global();
    response.running_suites = engine.running_labels("ci").await;
    response.running_run_ids = engine.running_ids("ci").await;
    for entry in &mut response.runs_history {
        if entry.status == "running" && !response.running_run_ids.contains(&entry.run_id) {
            entry.status = "stopped".to_string();
        }
    }
    Json(response)
}

#[utoipa::path(
    tag = "System",
    get,
    path = "/api/v1/system/ci-logs/{run_id}",
    operation_id = "get_ci_log_by_id",
    summary = "Read a single local CI run log with full content",
    params(
        ("run_id" = String, Path, description = "Workflow run ID or legacy suite name")
    ),
    responses(
        (status = 200, description = "Single CI run entry with content", body = CiRunHistoryEntry),
        (status = 404, description = "Workflow run not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn get_ci_log_by_id(
    AxumPath(run_id): AxumPath<String>,
) -> Result<Json<CiRunHistoryEntry>, ApiError> {
    let dir = resolve_ci_logs_dir();
    let running_ids = ProcessEngine::global().running_ids("ci").await;
    let run_id_clone = run_id.clone();
    tokio::task::spawn_blocking(move || -> Result<Json<CiRunHistoryEntry>, ApiError> {
        let history = read_run_history(&dir, false);
        if let Some(mut entry) = history.into_iter().find(|e| e.run_id == run_id_clone) {
            if is_safe_log_filename(&entry.log_file) {
                entry.content = std::fs::read_to_string(dir.join("runs").join(&entry.log_file))
                    .unwrap_or_default();
            }
            if entry.status == "running" && !running_ids.contains(&entry.run_id) {
                entry.status = "stopped".to_string();
            }
            return Ok(Json(entry));
        }

        let legacy_name = format!("ci-{run_id_clone}.log");
        if is_whitelisted_ci_log(&legacy_name).is_some() {
            let path = dir.join(&legacy_name);
            if path.is_file() {
                let content = std::fs::read_to_string(&path).unwrap_or_default();
                let updated_at = path
                    .metadata()
                    .ok()
                    .map(|m| format_modified_iso(&m))
                    .unwrap_or_default();
                return Ok(Json(CiRunHistoryEntry {
                    run_number: 1,
                    run_id: run_id_clone.clone(),
                    workflow_id: None,
                    job_id: None,
                    target: run_id_clone.clone(),
                    title: run_id_clone,
                    git_ref: String::new(),
                    status: "stopped".to_string(),
                    started_at: updated_at,
                    finished_at: None,
                    duration_seconds: None,
                    log_file: legacy_name,
                    content,
                    error_count: None,
                    warn_count: None,
                    jobs_count: None,
                }));
            }
        }

        Err(ApiError::NotFound(format!(
            "Workflow run `{run_id_clone}` not found"
        )))
    })
    .await
    .map_err(|e| ApiError::ExecutionFailed(format!("Failed to read CI log task: {e}")))?
}

#[utoipa::path(
    tag = "System",
    post,
    path = "/api/v1/system/ci-run",
    operation_id = "post_ci_run",
    summary = "Trigger local CI suite run via scripts/local-ci.mjs",
    request_body = CiRunRequest,
    responses(
        (status = 202, description = "Local CI suite started", body = CiRunResponse),
        (status = 400, description = "Unsupported suite", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Repo runner script unavailable", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Another CI suite is already running", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn post_ci_run(
    State(state): State<crate::AppState>,
    body: Option<Json<CiRunRequest>>,
) -> Result<(StatusCode, Json<CiRunResponse>), ApiError> {
    let req = body.map(|Json(r)| r);
    let workflow_id = req
        .as_ref()
        .and_then(|r| r.workflow_id.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let job_id = req
        .as_ref()
        .and_then(|r| r.job_id.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let suite = req
        .and_then(|r| r.suite)
        .unwrap_or_else(|| "all".to_string())
        .trim()
        .to_string();

    let repo_root = resolve_ci_repo_root().ok_or_else(|| {
        ApiError::NotFound("scripts/local-ci.mjs not found in repository".to_string())
    })?;
    let script_path = repo_root.join("scripts").join("local-ci.mjs");

    let mut args = vec![script_path.to_string_lossy().to_string()];
    let label = if let Some(ref wf_id) = workflow_id {
        let schemas = scan_github_workflows(&repo_root);
        let wf = schemas
            .iter()
            .find(|w| w.id == *wf_id && w.category == WorkflowCategory::Ci)
            .ok_or_else(|| ApiError::BadRequest(format!("Unknown or CI-only workflow: {wf_id}")))?;
        let has_runnable = wf.jobs.iter().any(|j| {
            job_id.as_deref().is_none_or(|jid| jid == j.id)
                && j.steps.iter().any(|s| s.local_runnable)
        });
        if !has_runnable {
            return Err(ApiError::BadRequest(format!(
                "Workflow `{wf_id}` has no locally runnable jobs"
            )));
        }
        args.push("--workflow".to_string());
        args.push(wf_id.clone());
        if let Some(ref jid) = job_id {
            args.push("--job".to_string());
            args.push(jid.clone());
            format!("{wf_id}:{jid}")
        } else {
            wf_id.clone()
        }
    } else {
        if !ALLOWED_CI_SUITES.contains(&suite.as_str()) {
            return Err(ApiError::BadRequest(format!(
                "Unsupported CI suite: {suite}"
            )));
        }
        args.push(suite.clone());
        suite.clone()
    };
    args.push("--no-cache".to_string());

    let mut spec = ProcessSpawnSpec::new("ci", label.clone(), "node", args);
    spec.cwd = Some(repo_root);
    spec.conflict_key = Some("ci-runner".to_string());

    let summary = ProcessEngine::global()
        .spawn(spec, Some(state.tx.clone()))
        .await?;

    Ok((
        StatusCode::ACCEPTED,
        Json(CiRunResponse {
            started: true,
            suite: label,
            run_id: summary.run_id,
        }),
    ))
}

fn delete_ci_log_in_dir(logs_dir: &Path, run_id: &str) -> Result<usize, ApiError> {
    if !logs_dir.is_dir() {
        return Err(ApiError::NotFound(format!(
            "Workflow run `{run_id}` not found"
        )));
    }

    let runs_dir = logs_dir.join("runs");
    let history_path = runs_dir.join("history.json");

    if history_path.is_file() {
        let _lock = acquire_history_lock(&runs_dir)?;
        if let Ok(raw) = std::fs::read_to_string(&history_path)
            && let Ok(mut doc) = serde_json::from_str::<serde_json::Value>(&raw)
            && let Some(entries) = doc.get_mut("entries").and_then(|v| v.as_array_mut())
        {
            let before = entries.len();
            entries.retain(|entry| {
                let matches = entry.get("runId").and_then(|v| v.as_str()) == Some(run_id);
                if matches
                    && let Some(log_file) = entry.get("logFile").and_then(|v| v.as_str())
                    && is_safe_log_filename(log_file)
                {
                    let _ = std::fs::remove_file(runs_dir.join(log_file));
                }
                !matches
            });
            let removed = before.saturating_sub(entries.len());
            if removed > 0 {
                let serialized = serde_json::to_string_pretty(&doc).map_err(|err| {
                    ApiError::ExecutionFailed(format!("Failed to serialize CI history: {err}"))
                })?;
                write_json_atomic(&history_path, &format!("{serialized}\n"))?;
                return Ok(removed);
            }
        }
    }

    let legacy_name = format!("ci-{run_id}.log");
    if is_whitelisted_ci_log(&legacy_name).is_some() {
        let legacy_path = logs_dir.join(&legacy_name);
        if legacy_path.is_file() {
            std::fs::remove_file(&legacy_path).map_err(|err| {
                ApiError::ExecutionFailed(format!("Failed to delete `{legacy_name}`: {err}"))
            })?;
            return Ok(1);
        }
    }

    Err(ApiError::NotFound(format!(
        "Workflow run `{run_id}` not found"
    )))
}

fn clear_ci_logs_in_dir(logs_dir: &Path) -> Result<usize, ApiError> {
    if !logs_dir.is_dir() {
        return Ok(0);
    }

    let mut deleted = 0usize;
    let runs_dir = logs_dir.join("runs");
    if runs_dir.is_dir() {
        if let Ok(entries) = std::fs::read_dir(&runs_dir) {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with("run-") && name.ends_with(".log") && entry.path().is_file() {
                    if std::fs::remove_file(entry.path()).is_ok() {
                        deleted += 1;
                    }
                }
            }
        }
        let history_path = runs_dir.join("history.json");
        if history_path.is_file() {
            let _lock = acquire_history_lock(&runs_dir)?;
            if let Ok(raw) = std::fs::read_to_string(&history_path)
                && let Ok(mut doc) = serde_json::from_str::<serde_json::Value>(&raw)
            {
                if let Some(entries) = doc.get_mut("entries").and_then(|v| v.as_array_mut()) {
                    deleted = deleted.max(entries.len());
                    entries.clear();
                }
                if let Ok(serialized) = serde_json::to_string_pretty(&doc) {
                    write_json_atomic(&history_path, &format!("{serialized}\n"))?;
                }
            }
        }
    }

    if let Ok(entries) = std::fs::read_dir(logs_dir) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if is_whitelisted_ci_log(&name).is_some()
                && entry.path().is_file()
                && std::fs::remove_file(entry.path()).is_ok()
            {
                deleted += 1;
            }
        }
    }

    Ok(deleted)
}

#[utoipa::path(
    tag = "System",
    delete,
    path = "/api/v1/system/ci-logs",
    operation_id = "delete_all_ci_logs",
    summary = "Clear all local CI log files and run history",
    responses(
        (status = 200, description = "Cleared CI logs", body = CiLogsDeleteResponse),
        (status = 409, description = "A CI run is currently active", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn delete_all_ci_logs() -> Result<Json<CiLogsDeleteResponse>, ApiError> {
    if !ProcessEngine::global().running_ids("ci").await.is_empty() {
        return Err(ApiError::Conflict(
            "Cannot clear CI logs while a workflow run is active".to_string(),
        ));
    }
    let deleted = tokio::task::spawn_blocking(move || clear_ci_logs_in_dir(&resolve_ci_logs_dir()))
        .await
        .map_err(|e| ApiError::ExecutionFailed(format!("Failed to clear CI logs task: {e}")))??;
    Ok(Json(CiLogsDeleteResponse { deleted }))
}

#[utoipa::path(
    tag = "System",
    delete,
    path = "/api/v1/system/ci-logs/{run_id}",
    operation_id = "delete_ci_log_by_id",
    summary = "Delete a specific local CI run log by runId",
    params(
        ("run_id" = String, Path, description = "Workflow run ID or legacy suite name")
    ),
    responses(
        (status = 200, description = "Deleted workflow run log", body = CiLogsDeleteResponse),
        (status = 404, description = "Workflow run not found", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Workflow run is currently active", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn delete_ci_log_by_id(
    AxumPath(run_id): AxumPath<String>,
) -> Result<Json<CiLogsDeleteResponse>, ApiError> {
    if ProcessEngine::global()
        .running_ids("ci")
        .await
        .iter()
        .any(|id| id == &run_id)
    {
        return Err(ApiError::Conflict(format!(
            "Workflow run `{run_id}` is running; stop it first"
        )));
    }
    let deleted =
        tokio::task::spawn_blocking(move || delete_ci_log_in_dir(&resolve_ci_logs_dir(), &run_id))
            .await
            .map_err(|e| {
                ApiError::ExecutionFailed(format!("Failed to delete CI log task: {e}"))
            })??;
    Ok(Json(CiLogsDeleteResponse { deleted }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deletes_single_run_and_clears_all_logs_cleanly() {
        let tmp = std::env::temp_dir().join(format!("operon_ci_del_test_{}", uuid::Uuid::new_v4()));
        let runs_dir = tmp.join("runs");
        std::fs::create_dir_all(&runs_dir).unwrap();
        std::fs::write(runs_dir.join("run-1.log"), "one").unwrap();
        std::fs::write(runs_dir.join("run-2.log"), "two").unwrap();
        std::fs::write(tmp.join("ci-core.log"), "legacy").unwrap();
        std::fs::write(
            runs_dir.join("history.json"),
            r#"{"nextRunNumber":3,"entries":[{"runNumber":2,"runId":"uuid-2","logFile":"run-2.log"},{"runNumber":1,"runId":"uuid-1","logFile":"run-1.log"}]}"#,
        )
        .unwrap();

        let deleted_one = delete_ci_log_in_dir(&tmp, "uuid-1").unwrap();
        assert_eq!(deleted_one, 1);
        assert!(!runs_dir.join("run-1.log").exists());
        assert!(runs_dir.join("run-2.log").exists());

        let cleared = clear_ci_logs_in_dir(&tmp).unwrap();
        assert!(cleared >= 1);
        assert!(!runs_dir.join("run-2.log").exists());
        assert!(!tmp.join("ci-core.log").exists());
        let hist: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(runs_dir.join("history.json")).unwrap())
                .unwrap();
        assert_eq!(hist["nextRunNumber"], 3);
        assert_eq!(hist["entries"].as_array().unwrap().len(), 0);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
