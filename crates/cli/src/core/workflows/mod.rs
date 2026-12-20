//! GitHub Actions Workflow Schema Scanner.
//!
//! Proactively scans `.github/workflows/*.yml` (and `.yaml`) files into a
//! structured schema so Operon Actions can display triggers, jobs, working
//! directories, CI-only actions, and safely runnable local verification steps.

use serde::{Deserialize, Serialize};
use std::path::Path;
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowStepKind {
    Run,
    Uses,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum WorkflowCategory {
    Ci,
    Deploy,
    Preview,
    Release,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowStepSchema {
    pub id: String,
    pub name: String,
    pub kind: WorkflowStepKind,
    pub run: Option<String>,
    pub uses: Option<String>,
    pub working_directory: Option<String>,
    pub local_runnable: bool,
    pub skip_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowJobSchema {
    pub id: String,
    pub name: String,
    pub runs_on: String,
    pub needs: Vec<String>,
    pub working_directory: Option<String>,
    pub local_suite: Option<String>,
    pub steps: Vec<WorkflowStepSchema>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowSchema {
    pub id: String,
    pub file: String,
    pub name: String,
    pub triggers: Vec<String>,
    pub category: WorkflowCategory,
    pub jobs: Vec<WorkflowJobSchema>,
}

/// Scans `<repo_root>/.github/workflows/*.{yml,yaml}` and returns parsed workflow schemas.
pub fn scan_github_workflows(repo_root: &Path) -> Vec<WorkflowSchema> {
    let workflows_dir = repo_root.join(".github").join("workflows");
    if !workflows_dir.is_dir() {
        return Vec::new();
    }

    // Console CI lives in the console repo, which is mounted as the `console`
    // submodule, so its workflows are scanned from there too (working-directory
    // defaults to `console` relative to the operon root).
    let console_workflows_dir = repo_root.join("console").join(".github").join("workflows");
    let mut sources: Vec<(std::path::PathBuf, bool)> = Vec::new();
    for (dir, is_console) in [(&workflows_dir, false), (&console_workflows_dir, true)] {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let is_yaml = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("yml") || e.eq_ignore_ascii_case("yaml"));
            if is_yaml {
                sources.push((path, is_console));
            }
        }
    }
    sources.sort();

    let mut schemas = Vec::new();
    for (path, is_console) in sources {
        let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        let rel_file = path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|n| format!(".github/workflows/{n}"))
            .unwrap_or_else(|| id.to_string());
        let mut schema = parse_workflow_yaml(id, &rel_file, &content);
        if is_console {
            for job in &mut schema.jobs {
                if job.working_directory.is_none() {
                    job.working_directory = Some("console".to_string());
                }
            }
        }
        schemas.push(schema);
    }

    schemas.sort_by_key(|w| {
        let rank = match w.category {
            WorkflowCategory::Ci => 0,
            WorkflowCategory::Preview => 1,
            WorkflowCategory::Release => 2,
            WorkflowCategory::Deploy => 3,
        };
        (rank, w.id.clone())
    });

    if repo_root
        .join("scripts")
        .join("check-glossary.mjs")
        .is_file()
    {
        schemas.insert(
            0,
            WorkflowSchema {
                id: "glossary".to_string(),
                file: "scripts/check-glossary.mjs".to_string(),
                name: "CI: glossary & naming".to_string(),
                triggers: vec!["local".to_string(), "workflow_dispatch".to_string()],
                category: WorkflowCategory::Ci,
                jobs: vec![WorkflowJobSchema {
                    id: "check-glossary".to_string(),
                    name: "Glossary & Naming Check".to_string(),
                    runs_on: "local".to_string(),
                    needs: Vec::new(),
                    working_directory: None,
                    local_suite: Some("glossary".to_string()),
                    steps: vec![WorkflowStepSchema {
                        id: "step-1".to_string(),
                        name: "check:glossary".to_string(),
                        kind: WorkflowStepKind::Run,
                        run: Some("node scripts/check-glossary.mjs".to_string()),
                        uses: None,
                        working_directory: None,
                        local_runnable: true,
                        skip_reason: None,
                    }],
                }],
            },
        );
    }

    schemas
}

pub fn parse_workflow_yaml(id: &str, rel_file: &str, content: &str) -> WorkflowSchema {
    let lines: Vec<&str> = content.lines().collect();
    let mut name = id.to_string();
    let mut triggers = Vec::new();
    let mut jobs = Vec::new();

    #[derive(PartialEq)]
    enum Section {
        None,
        On,
        Jobs,
    }

    let mut section = Section::None;
    let mut i = 0;
    while i < lines.len() {
        let raw = lines[i];
        let trimmed = strip_inline_comment(raw).trim_end();
        if trimmed.trim().is_empty() || trimmed.trim_start().starts_with('#') {
            i += 1;
            continue;
        }

        let indent = leading_spaces(raw);
        let t = trimmed.trim();

        if indent == 0 {
            if let Some(val) = t.strip_prefix("name:") {
                name = unquote(val.trim());
                section = Section::None;
                i += 1;
                continue;
            }
            if let Some(rest) = t.strip_prefix("on:") {
                section = Section::On;
                let inline = rest.trim();
                if !inline.is_empty() {
                    for part in inline.trim_matches(|c| c == '[' || c == ']').split(',') {
                        let k = unquote(part.trim());
                        if !k.is_empty() && !triggers.contains(&k) {
                            triggers.push(k);
                        }
                    }
                    section = Section::None;
                }
                i += 1;
                continue;
            }
            if t == "jobs:" {
                section = Section::Jobs;
                i += 1;
                continue;
            }
            section = Section::None;
            i += 1;
            continue;
        }

        match section {
            Section::On if indent == 2 => {
                if let Some((key, _)) = t.split_once(':') {
                    let trigger = unquote(key.trim().trim_start_matches('-').trim());
                    if !trigger.is_empty() && !triggers.contains(&trigger) {
                        triggers.push(trigger);
                    }
                }
                i += 1;
            }
            Section::Jobs if indent == 2 && t.ends_with(':') => {
                let job_id = unquote(t.trim_end_matches(':').trim());
                let (job, next_idx) = parse_job_block(id, &job_id, &lines, i + 1);
                jobs.push(job);
                i = next_idx;
            }
            _ => {
                i += 1;
            }
        }
    }

    WorkflowSchema {
        id: id.to_string(),
        file: rel_file.to_string(),
        name,
        triggers,
        category: classify_workflow_category(id, &jobs),
        jobs,
    }
}

fn parse_job_block(
    workflow_id: &str,
    job_id: &str,
    lines: &[&str],
    start: usize,
) -> (WorkflowJobSchema, usize) {
    let mut name = job_id.to_string();
    let mut runs_on = "ubuntu-latest".to_string();
    let mut needs = Vec::new();
    let mut default_wd: Option<String> = None;
    let mut steps = Vec::new();

    let mut in_defaults_run = false;
    let mut in_steps = false;
    let mut i = start;

    while i < lines.len() {
        let raw = lines[i];
        let trimmed = strip_inline_comment(raw).trim_end();
        if trimmed.trim().is_empty() || trimmed.trim_start().starts_with('#') {
            i += 1;
            continue;
        }

        let indent = leading_spaces(raw);
        if indent <= 2 {
            break;
        }

        let t = trimmed.trim();
        if indent == 4 {
            in_defaults_run = t == "defaults:";
            in_steps = t == "steps:";
            if let Some(val) = t.strip_prefix("name:") {
                name = unquote(val.trim());
            } else if let Some(val) = t.strip_prefix("runs-on:") {
                runs_on = unquote(val.trim());
            } else if let Some(val) = t.strip_prefix("needs:") {
                for part in val.trim().trim_matches(|c| c == '[' || c == ']').split(',') {
                    let dep = unquote(part.trim());
                    if !dep.is_empty() {
                        needs.push(dep);
                    }
                }
            }
            i += 1;
            continue;
        }

        if in_defaults_run
            && indent >= 6
            && let Some(wd) = t.strip_prefix("working-directory:")
        {
            default_wd = Some(unquote(wd.trim()));
            i += 1;
            continue;
        }

        if in_steps && indent == 6 && t.starts_with('-') {
            let (step, next_idx) =
                parse_step_block(lines, i, steps.len() + 1, default_wd.as_deref());
            steps.push(step);
            i = next_idx;
            continue;
        }

        i += 1;
    }

    let local_suite = map_job_to_local_suite(workflow_id, job_id);
    (
        WorkflowJobSchema {
            id: job_id.to_string(),
            name,
            runs_on,
            needs,
            working_directory: default_wd,
            local_suite,
            steps,
        },
        i,
    )
}

fn parse_step_block(
    lines: &[&str],
    start: usize,
    ordinal: usize,
    default_wd: Option<&str>,
) -> (WorkflowStepSchema, usize) {
    let mut name: Option<String> = None;
    let mut uses: Option<String> = None;
    let mut run: Option<String> = None;
    let mut working_directory = default_wd.map(str::to_string);

    let first_trimmed = strip_inline_comment(lines[start]).trim();
    let first_body = first_trimmed.trim_start_matches('-').trim();
    let mut i = start;

    let mut parse_kv = |line: &str, line_idx: usize| -> usize {
        if let Some(val) = line.strip_prefix("name:") {
            name = Some(unquote(val.trim()));
        } else if let Some(val) = line.strip_prefix("uses:") {
            uses = Some(unquote(val.trim()));
        } else if let Some(val) = line.strip_prefix("working-directory:") {
            working_directory = Some(unquote(val.trim()));
        } else if let Some(val) = line.strip_prefix("run:") {
            let v = val.trim();
            if v == "|" || v == ">" || v == "|-" || v == ">-" {
                let (block, end_idx) = read_multiline_block(lines, line_idx + 1, 8);
                run = Some(block);
                return end_idx;
            }
            run = Some(unquote(v));
        }
        line_idx + 1
    };

    if !first_body.is_empty() {
        i = parse_kv(first_body, start);
    } else {
        i += 1;
    }

    while i < lines.len() {
        let raw = lines[i];
        let trimmed = strip_inline_comment(raw).trim_end();
        if trimmed.trim().is_empty() || trimmed.trim_start().starts_with('#') {
            i += 1;
            continue;
        }
        let indent = leading_spaces(raw);
        let t = trimmed.trim();
        if indent < 8 || (indent == 6 && t.starts_with('-')) {
            break;
        }
        if indent == 8 {
            if let Some(val) = t.strip_prefix("name:") {
                name = Some(unquote(val.trim()));
            } else if let Some(val) = t.strip_prefix("uses:") {
                uses = Some(unquote(val.trim()));
            } else if let Some(val) = t.strip_prefix("working-directory:") {
                working_directory = Some(unquote(val.trim()));
            } else if let Some(val) = t.strip_prefix("run:") {
                let v = val.trim();
                if v == "|" || v == ">" || v == "|-" || v == ">-" {
                    let (block, end_idx) = read_multiline_block(lines, i + 1, indent);
                    run = Some(block);
                    i = end_idx;
                    continue;
                }
                run = Some(unquote(v));
            }
        }
        i += 1;
    }

    let kind = if run.is_some() {
        WorkflowStepKind::Run
    } else {
        WorkflowStepKind::Uses
    };
    let display_name = name.unwrap_or_else(|| {
        uses.as_deref()
            .map(|u| u.split('@').next().unwrap_or(u).to_string())
            .or_else(|| {
                run.as_deref()
                    .and_then(|r| r.lines().next())
                    .map(|l| l.trim().to_string())
            })
            .unwrap_or_else(|| format!("step-{ordinal}"))
    });

    let (local_runnable, skip_reason) =
        classify_step_runnable(kind, run.as_deref(), uses.as_deref());

    (
        WorkflowStepSchema {
            id: format!("step-{ordinal}"),
            name: display_name,
            kind,
            run,
            uses,
            working_directory,
            local_runnable,
            skip_reason,
        },
        i,
    )
}

fn read_multiline_block(lines: &[&str], mut idx: usize, key_indent: usize) -> (String, usize) {
    let mut collected = Vec::new();
    let mut base_indent: Option<usize> = None;

    while idx < lines.len() {
        let raw = lines[idx];
        if raw.trim().is_empty() {
            collected.push(String::new());
            idx += 1;
            continue;
        }
        let indent = leading_spaces(raw);
        if indent <= key_indent {
            break;
        }
        let content_indent = *base_indent.get_or_insert(indent);
        let sliced = if raw.len() >= content_indent {
            &raw[content_indent..]
        } else {
            raw.trim_start()
        };
        collected.push(sliced.trim_end().to_string());
        idx += 1;
    }

    while collected.last().is_some_and(String::is_empty) {
        collected.pop();
    }
    (collected.join("\n"), idx)
}

fn classify_step_runnable(
    kind: WorkflowStepKind,
    run: Option<&str>,
    _uses: Option<&str>,
) -> (bool, Option<String>) {
    if kind == WorkflowStepKind::Uses {
        return (false, Some("github-action".to_string()));
    }
    let Some(cmd) = run else {
        return (false, Some("empty-command".to_string()));
    };
    let lower = cmd.to_ascii_lowercase();
    if cmd.contains("${{ secrets.")
        || lower.contains("wrangler")
        || lower.contains("tauri build")
        || lower.contains("cargo build --release")
        || lower.contains("gh release")
        || lower.contains("gitleaks")
        || lower.contains("pnpm install --frozen-lockfile")
        || lower.contains("touch -c")
    {
        return (false, Some("ci-or-release-only".to_string()));
    }
    (true, None)
}

fn classify_workflow_category(id: &str, jobs: &[WorkflowJobSchema]) -> WorkflowCategory {
    let lower = id.to_ascii_lowercase();
    if lower.contains("deploy") {
        return WorkflowCategory::Deploy;
    }
    if lower.contains("preview") {
        return WorkflowCategory::Preview;
    }
    if lower.contains("release") || jobs.iter().any(|j| j.id == "release") {
        return WorkflowCategory::Release;
    }
    WorkflowCategory::Ci
}

fn map_job_to_local_suite(workflow_id: &str, job_id: &str) -> Option<String> {
    match (workflow_id, job_id) {
        ("ci", "rust-check") => Some("core".to_string()),
        ("ci", "docker-check") => Some("docker".to_string()),
        ("ci", "secret-scan") => Some("secrets".to_string()),
        ("ci-console", "frontend") => Some("console".to_string()),
        _ => None,
    }
}

fn leading_spaces(s: &str) -> usize {
    s.bytes().take_while(|b| *b == b' ').count()
}

fn strip_inline_comment(line: &str) -> &str {
    let mut in_single = false;
    let mut in_double = false;
    let bytes = line.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        match b {
            b'\'' if !in_double => in_single = !in_single,
            b'"' if !in_single => in_double = !in_double,
            b'#' if !in_single
                && !in_double
                && (idx == 0 || bytes[idx - 1].is_ascii_whitespace()) =>
            {
                return &line[..idx];
            }
            _ => {}
        }
    }
    line
}

fn unquote(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.len() >= 2
        && ((trimmed.starts_with('"') && trimmed.ends_with('"'))
            || (trimmed.starts_with('\'') && trimmed.ends_with('\'')))
    {
        trimmed[1..trimmed.len() - 1].to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_github_ci_and_console_quality_schemas() {
        let sample = r#"
name: "CI: console quality"

on:
  pull_request:
    paths:
      - 'console/**'
  workflow_dispatch:

jobs:
  frontend:
    name: Frontend quality
    runs-on: ubuntu-latest
    defaults:
      run:
        working-directory: console
    steps:
      - uses: actions/checkout@v4
      - name: Architecture and circular dependencies
        run: |
          pnpm check:architecture
          pnpm check:circular
      - name: Workspace types
        run: pnpm check:type
"#;
        let parsed = parse_workflow_yaml(
            "ci-console",
            ".github/workflows/ci-console.yml",
            sample,
        );
        assert_eq!(parsed.name, "CI: console quality");
        assert_eq!(parsed.category, WorkflowCategory::Ci);
        assert_eq!(parsed.triggers, vec!["pull_request", "workflow_dispatch"]);
        assert_eq!(parsed.jobs.len(), 1);
        let job = &parsed.jobs[0];
        assert_eq!(job.local_suite.as_deref(), Some("console"));
        assert_eq!(job.working_directory.as_deref(), Some("console"));
        assert_eq!(job.steps.len(), 3);
        assert_eq!(job.steps[0].kind, WorkflowStepKind::Uses);
        assert!(!job.steps[0].local_runnable);
        assert_eq!(
            job.steps[1].run.as_deref(),
            Some("pnpm check:architecture\npnpm check:circular")
        );
        assert!(job.steps[1].local_runnable);
        assert!(job.steps[2].local_runnable);
    }
}
