use crate::core::workflows::{WorkflowCategory, WorkflowSchema, scan_github_workflows};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use utoipa::ToSchema;

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CiCacheEntry {
    pub hash: String,
    pub at: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CiLogFileEntry {
    pub name: String,
    pub suite: String,
    pub size_bytes: u64,
    pub updated_at: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CiRunHistoryEntry {
    pub run_number: u64,
    pub run_id: String,
    pub workflow_id: Option<String>,
    pub job_id: Option<String>,
    pub target: String,
    pub title: String,
    pub git_ref: String,
    pub status: String,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub duration_seconds: Option<f64>,
    pub log_file: String,
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub error_count: Option<usize>,
    #[serde(default)]
    pub warn_count: Option<usize>,
    #[serde(default)]
    pub jobs_count: Option<usize>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RawHistoryFile {
    #[serde(default)]
    pub entries: Vec<CiRunHistoryEntry>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CiLogsResponse {
    pub logs_dir: Option<String>,
    pub cache: HashMap<String, CiCacheEntry>,
    pub files: Vec<CiLogFileEntry>,
    pub runner_available: bool,
    pub running_suites: Vec<String>,
    #[serde(default)]
    pub running_run_ids: Vec<String>,
    #[serde(default)]
    pub workflows: Vec<WorkflowSchema>,
    #[serde(default)]
    pub runs_history: Vec<CiRunHistoryEntry>,
}

pub fn is_safe_log_filename(name: &str) -> bool {
    !name.is_empty() && !name.contains("..") && !name.contains('/') && !name.contains('\\')
}

pub fn is_whitelisted_ci_log(name: &str) -> Option<&str> {
    let inner = name.strip_prefix("ci-")?.strip_suffix(".log")?;
    if !inner.is_empty()
        && inner
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        Some(inner)
    } else {
        None
    }
}

/// Resolves the canonical SSOT CI log directory (`~/.operon/logs/ci/` or `$DATA_DIR/logs/ci/`).
pub fn resolve_ci_logs_dir() -> PathBuf {
    crate::config::canonical_ssot_dir()
        .join(crate::constants::DIR_LOGS)
        .join("ci")
}

/// Resolves the canonical SSOT gateway log file (`~/.operon/logs/gateway.log`).
pub fn resolve_gateway_log_path() -> PathBuf {
    crate::config::canonical_ssot_dir()
        .join(crate::constants::DIR_LOGS)
        .join(crate::constants::FILE_WORKER_LOG)
}

fn read_cache_map(logs_dir: &Path) -> HashMap<String, CiCacheEntry> {
    let cache_path = logs_dir.join(".ci-cache.json");
    std::fs::read_to_string(cache_path)
        .ok()
        .and_then(|raw| serde_json::from_str::<HashMap<String, CiCacheEntry>>(&raw).ok())
        .unwrap_or_default()
}

pub fn format_modified_iso(meta: &std::fs::Metadata) -> String {
    meta.modified()
        .ok()
        .map(|st| chrono::DateTime::<chrono::Utc>::from(st).to_rfc3339())
        .unwrap_or_default()
}

pub fn resolve_ci_repo_root() -> Option<PathBuf> {
    let has_script = |dir: &Path| dir.join("scripts").join("local-ci.mjs").is_file();

    if let Ok(raw) = std::env::var("OPERON_REPO_ROOT") {
        let candidate = PathBuf::from(raw.trim());
        if has_script(&candidate) {
            return Some(candidate);
        }
    }

    if let Ok(cwd) = std::env::current_dir()
        && let Some(found) = cwd.ancestors().find(|p| has_script(p))
    {
        return Some(found.to_path_buf());
    }

    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .find(|p| has_script(p))
        .map(Path::to_path_buf)
}

fn summarize_run_log_metrics(path: &Path) -> (usize, usize, usize) {
    let Ok(file) = std::fs::File::open(path) else {
        return (0, 0, 0);
    };
    let reader = BufReader::new(file);
    let mut jobs = 0usize;
    let mut errors = 0usize;
    let mut warns = 0usize;
    for line in reader.lines().map_while(Result::ok) {
        let t = line.trim_start();
        if t.starts_with("=== local-ci:") {
            jobs += 1;
        } else if t.starts_with("error:")
            || t.starts_with("error[")
            || t.starts_with("FAIL ")
            || t.starts_with("[FAIL ")
            || t.starts_with("TypeError:")
        {
            errors += 1;
        } else if t.starts_with("warning:") || t.starts_with("warning[") {
            warns += 1;
        }
    }
    (jobs.max(1), errors, warns)
}

pub fn read_run_history(ci_dir: &Path, include_content: bool) -> Vec<CiRunHistoryEntry> {
    let runs_dir = ci_dir.join("runs");
    let history_path = runs_dir.join("history.json");
    let Ok(raw) = std::fs::read_to_string(&history_path) else {
        return Vec::new();
    };
    let Ok(parsed) = serde_json::from_str::<RawHistoryFile>(&raw) else {
        return Vec::new();
    };

    parsed
        .entries
        .into_iter()
        .map(|mut entry| {
            if is_safe_log_filename(&entry.log_file) {
                let log_path = runs_dir.join(&entry.log_file);
                if include_content {
                    entry.content = std::fs::read_to_string(&log_path).unwrap_or_default();
                } else if entry.status == "running"
                    || entry.jobs_count.is_none()
                    || entry.error_count.is_none()
                    || entry.warn_count.is_none()
                {
                    let (jobs, errors, warns) = summarize_run_log_metrics(&log_path);
                    entry.jobs_count = Some(jobs);
                    entry.error_count = Some(errors);
                    entry.warn_count = Some(warns);
                }
            }
            entry
        })
        .collect()
}

pub fn collect_ci_logs(logs_dir: Option<&Path>) -> CiLogsResponse {
    collect_ci_logs_with_options(logs_dir, true)
}

pub fn collect_ci_logs_with_options(
    logs_dir: Option<&Path>,
    include_content: bool,
) -> CiLogsResponse {
    let repo_root = resolve_ci_repo_root();
    let runner_available = repo_root.is_some();
    let mut workflows = repo_root
        .as_deref()
        .map(scan_github_workflows)
        .unwrap_or_default();
    workflows.retain(|w| w.category == WorkflowCategory::Ci);

    let Some(dir) = logs_dir.filter(|p| p.is_dir()) else {
        return CiLogsResponse {
            logs_dir: logs_dir.map(|p| p.to_string_lossy().to_string()),
            cache: HashMap::new(),
            files: Vec::new(),
            runner_available,
            running_suites: Vec::new(),
            running_run_ids: Vec::new(),
            workflows,
            runs_history: Vec::new(),
        };
    };

    let cache = read_cache_map(dir);
    let runs_history = read_run_history(dir, include_content);
    let mut files = Vec::new();

    if include_content
        && runs_history.is_empty()
        && let Ok(entries) = std::fs::read_dir(dir)
    {
        for entry in entries.flatten() {
            let file_name = entry.file_name().to_string_lossy().to_string();
            let Some(suite) = is_whitelisted_ci_log(&file_name).map(str::to_string) else {
                continue;
            };
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Ok(content) = std::fs::read_to_string(&path) else {
                continue;
            };
            let meta = entry.metadata().ok();
            let size_bytes = meta.as_ref().map(|m| m.len()).unwrap_or(0);
            let updated_at = meta.as_ref().map(format_modified_iso).unwrap_or_default();

            files.push(CiLogFileEntry {
                name: file_name,
                suite,
                size_bytes,
                updated_at,
                content,
            });
        }
    }

    files.sort_by(|a, b| a.suite.cmp(&b.suite));

    CiLogsResponse {
        logs_dir: Some(dir.to_string_lossy().to_string()),
        cache,
        files,
        runner_available,
        running_suites: Vec::new(),
        running_run_ids: Vec::new(),
        workflows,
        runs_history,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collects_only_whitelisted_ci_logs_and_parses_cache() {
        let tmp =
            std::env::temp_dir().join(format!("operon_ci_logs_test_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(
            tmp.join(".ci-cache.json"),
            r#"{"glossary":{"hash":"abc","at":"2026-11-26T09:00:00Z"}}"#,
        )
        .unwrap();
        std::fs::write(tmp.join("notes.txt"), "ignored").unwrap();
        std::fs::write(tmp.join("ci-core.log"), "=== local-ci: core ===").unwrap();

        let res = collect_ci_logs(Some(&tmp));
        assert_eq!(res.files.len(), 1);
        assert_eq!(res.files[0].suite, "core");
        assert_eq!(res.files[0].name, "ci-core.log");
        assert_eq!(res.cache.get("glossary").unwrap().hash, "abc");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn resolve_ci_logs_dir_points_to_ssot_logs_ci() {
        let dir = resolve_ci_logs_dir();
        let norm = dir.to_string_lossy().replace('\\', "/");
        assert!(norm.ends_with("/logs/ci"));
    }

    #[test]
    fn read_run_history_prefers_cached_metrics_for_finished_runs() {
        let tmp =
            std::env::temp_dir().join(format!("operon_ci_metrics_test_{}", uuid::Uuid::new_v4()));
        let runs_dir = tmp.join("runs");
        std::fs::create_dir_all(&runs_dir).unwrap();
        std::fs::write(
            runs_dir.join("history.json"),
            r#"{"nextRunNumber":2,"entries":[{"runNumber":1,"runId":"uuid-cached","workflowId":null,"jobId":null,"target":"core","title":"Core","gitRef":"main","status":"pass","startedAt":"2026-12-05T10:00:00Z","finishedAt":"2026-12-05T10:01:00Z","durationSeconds":12.3,"logFile":"missing-on-disk.log","jobsCount":3,"errorCount":1,"warnCount":2}]}"#,
        )
        .unwrap();

        let entries = read_run_history(&tmp, false);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].jobs_count, Some(3));
        assert_eq!(entries[0].error_count, Some(1));
        assert_eq!(entries[0].warn_count, Some(2));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
