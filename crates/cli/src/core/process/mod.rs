//! Reusable Core Process & Stdout Streaming Engine.
//!
//! Spawns managed child processes, captures real-time stdout/stderr chunks with
//! carriage-return normalization and partial-line idle flush, stores bounded
//! indexed output for cursor-based replay, and broadcasts incremental SSE events
//! onto the gateway event bus.

use crate::core::error::ApiError;
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;
use tokio::sync::{RwLock, broadcast, mpsc};
use tokio_util::sync::CancellationToken;
use utoipa::ToSchema;

const DEFAULT_MAX_LINES: usize = 20_000;
const MAX_RETAINED_RUNS: usize = 32;
const PARTIAL_FLUSH_DELAY: Duration = Duration::from_millis(120);
const SSE_BATCH_INTERVAL: Duration = Duration::from_millis(50);
const SSE_BATCH_MAX_LINES: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ProcessStatus {
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum OutputStream {
    Stdout,
    Stderr,
    System,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct OutputLine {
    pub seq: u64,
    pub ts: String,
    pub stream: OutputStream,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProcessSummary {
    pub run_id: String,
    pub pid: Option<u32>,
    pub kind: String,
    pub label: String,
    pub command: String,
    pub status: ProcessStatus,
    pub started_at: String,
    pub finished_at: Option<String>,
    pub exit_code: Option<i32>,
    pub line_count: u64,
    pub latest_seq: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProcessOutputPage {
    pub summary: ProcessSummary,
    pub lines: Vec<OutputLine>,
    pub truncated: bool,
    pub next_seq: u64,
}

#[derive(Debug, Clone)]
pub struct ProcessSpawnSpec {
    pub kind: String,
    pub label: String,
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub env: Vec<(String, String)>,
    pub conflict_key: Option<String>,
    pub max_lines: usize,
}

impl ProcessSpawnSpec {
    pub fn new(
        kind: impl Into<String>,
        label: impl Into<String>,
        program: impl Into<String>,
        args: Vec<String>,
    ) -> Self {
        Self {
            kind: kind.into(),
            label: label.into(),
            program: program.into(),
            args,
            cwd: None,
            env: Vec::new(),
            conflict_key: None,
            max_lines: DEFAULT_MAX_LINES,
        }
    }
}

struct RunState {
    summary: ProcessSummary,
    conflict_key: Option<String>,
    cancel: CancellationToken,
    max_lines: usize,
    base_seq: u64,
    lines: VecDeque<OutputLine>,
}

impl RunState {
    fn push_line(&mut self, stream: OutputStream, text: String) -> OutputLine {
        self.summary.latest_seq += 1;
        let line = OutputLine {
            seq: self.summary.latest_seq,
            ts: Utc::now().to_rfc3339(),
            stream,
            text,
        };
        if self.lines.len() >= self.max_lines {
            self.lines.pop_front();
            self.base_seq = self.lines.front().map(|l| l.seq).unwrap_or(line.seq);
        }
        self.lines.push_back(line.clone());
        self.summary.line_count = self.summary.latest_seq;
        line
    }
}

pub struct ProcessEngine {
    runs: RwLock<VecDeque<Arc<RwLock<RunState>>>>,
}

impl Default for ProcessEngine {
    fn default() -> Self {
        Self::new()
    }
}

static GLOBAL_ENGINE: OnceLock<ProcessEngine> = OnceLock::new();

impl ProcessEngine {
    pub fn new() -> Self {
        Self {
            runs: RwLock::new(VecDeque::new()),
        }
    }

    pub fn global() -> &'static Self {
        GLOBAL_ENGINE.get_or_init(Self::new)
    }

    /// Normalize `\r` progress overwrites within a single line while preserving the final visible text.
    pub fn normalize_cr_line(raw: &str) -> String {
        let stripped = raw.strip_suffix('\r').unwrap_or(raw);
        if !stripped.contains('\r') {
            return stripped.to_string();
        }
        stripped
            .rsplit('\r')
            .find(|segment| !segment.is_empty())
            .unwrap_or("")
            .to_string()
    }

    pub async fn spawn(
        &self,
        spec: ProcessSpawnSpec,
        event_tx: Option<broadcast::Sender<String>>,
    ) -> Result<ProcessSummary, ApiError> {
        let runs_snapshot: Vec<Arc<RwLock<RunState>>> = {
            let guard = self.runs.read().await;
            guard.iter().cloned().collect()
        };

        if let Some(ref key) = spec.conflict_key {
            for handle in runs_snapshot {
                let state = handle.read().await;
                if state.summary.status == ProcessStatus::Running
                    && state.conflict_key.as_deref() == Some(key.as_str())
                {
                    return Err(ApiError::Conflict(format!(
                        "{} \"{}\" is already running",
                        state.summary.kind, state.summary.label
                    )));
                }
            }
        }

        let run_id = uuid::Uuid::new_v4().to_string();

        let mut cmd = Command::new(&spec.program);
        cmd.args(&spec.args)
            .env("OPERON_RUN_ID", &run_id)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());

        if let Some(ref cwd) = spec.cwd {
            cmd.current_dir(cwd);
        }
        for (k, v) in &spec.env {
            cmd.env(k, v);
        }

        #[cfg(windows)]
        {
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        #[cfg(unix)]
        {
            cmd.process_group(0);
        }

        let mut child = cmd.spawn().map_err(|err| {
            ApiError::ExecutionFailed(format!("Failed to spawn `{}`: {err}", spec.program))
        })?;

        let pid = child.id();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let started_at = Utc::now().to_rfc3339();
        let command_str = if spec.args.is_empty() {
            spec.program.clone()
        } else {
            format!("{} {}", spec.program, spec.args.join(" "))
        };

        let summary = ProcessSummary {
            run_id: run_id.clone(),
            pid,
            kind: spec.kind,
            label: spec.label,
            command: command_str,
            status: ProcessStatus::Running,
            started_at,
            finished_at: None,
            exit_code: None,
            line_count: 0,
            latest_seq: 0,
        };

        let cancel = CancellationToken::new();
        let max_lines = spec.max_lines.max(100);
        let run_handle = Arc::new(RwLock::new(RunState {
            summary: summary.clone(),
            conflict_key: spec.conflict_key,
            cancel: cancel.clone(),
            max_lines,
            base_seq: 1,
            lines: VecDeque::new(),
        }));

        {
            let mut guard = self.runs.write().await;
            guard.push_back(run_handle.clone());
            // Keep all active runs plus at most MAX_RETAINED_RUNS completed runs.
            if guard.len() > MAX_RETAINED_RUNS {
                let mut idx = 0;
                while guard.len() > MAX_RETAINED_RUNS && idx < guard.len() {
                    let is_running = guard
                        .get(idx)
                        .and_then(|h| {
                            h.try_read()
                                .ok()
                                .map(|s| s.summary.status == ProcessStatus::Running)
                        })
                        .unwrap_or(true);
                    if !is_running {
                        guard.remove(idx);
                    } else {
                        idx += 1;
                    }
                }
            }
        }

        emit_event(
            &event_tx,
            serde_json::json!({
                "type": "process_started",
                "summary": summary,
            }),
        );

        let (line_tx, mut line_rx) = mpsc::channel::<(OutputStream, String)>(1024);
        let mut readers = Vec::new();
        if let Some(out) = stdout {
            let tx = line_tx.clone();
            readers.push(tokio::spawn(pump_stream(out, OutputStream::Stdout, tx)));
        }
        if let Some(err) = stderr {
            let tx = line_tx.clone();
            readers.push(tokio::spawn(pump_stream(err, OutputStream::Stderr, tx)));
        }
        drop(line_tx);

        tokio::spawn(async move {
            let mut batch = Vec::<OutputLine>::with_capacity(SSE_BATCH_MAX_LINES);
            let mut batch_tick = tokio::time::interval(SSE_BATCH_INTERVAL);
            batch_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

            let (kind, label, id) = {
                let s = run_handle.read().await;
                (
                    s.summary.kind.clone(),
                    s.summary.label.clone(),
                    s.summary.run_id.clone(),
                )
            };

            let mut channel_open = true;
            let mut cancelled_now = false;
            while channel_open {
                tokio::select! {
                    _ = cancel.cancelled(), if !cancelled_now => {
                        cancelled_now = true;
                        kill_process_tree(pid).await;
                        let _ = child.kill().await;
                        break;
                    }
                    maybe_msg = line_rx.recv() => {
                        match maybe_msg {
                            Some((stream, text)) => {
                                let line = {
                                    let mut guard = run_handle.write().await;
                                    guard.push_line(stream, text)
                                };
                                batch.push(line);
                                if batch.len() >= SSE_BATCH_MAX_LINES {
                                    flush_output_batch(&event_tx, &id, &kind, &label, &mut batch);
                                }
                            }
                            None => {
                                channel_open = false;
                            }
                        }
                    }
                    _ = batch_tick.tick() => {
                        if !batch.is_empty() {
                            flush_output_batch(&event_tx, &id, &kind, &label, &mut batch);
                        }
                    }
                }
            }

            if cancelled_now {
                for handle in readers {
                    handle.abort();
                }
            } else {
                for handle in readers {
                    let _ = handle.await;
                }
            }
            if !batch.is_empty() {
                flush_output_batch(&event_tx, &id, &kind, &label, &mut batch);
            }

            let exit_status = if cancelled_now {
                let _ = child.wait().await;
                None
            } else {
                tokio::select! {
                    _ = cancel.cancelled() => {
                        kill_process_tree(pid).await;
                        let _ = child.kill().await;
                        let _ = child.wait().await;
                        None
                    }
                    res = child.wait() => res.ok(),
                }
            };

            let final_summary = {
                let mut guard = run_handle.write().await;
                if cancel.is_cancelled() {
                    guard.summary.status = ProcessStatus::Cancelled;
                    let line = guard.push_line(
                        OutputStream::System,
                        "Process stopped by operator.".to_string(),
                    );
                    let mut single = vec![line];
                    flush_output_batch(&event_tx, &id, &kind, &label, &mut single);
                } else {
                    let code = exit_status.and_then(|s| s.code());
                    guard.summary.exit_code = code;
                    guard.summary.status = if code == Some(0) {
                        ProcessStatus::Succeeded
                    } else {
                        ProcessStatus::Failed
                    };
                }
                guard.summary.finished_at = Some(Utc::now().to_rfc3339());
                guard.summary.clone()
            };

            emit_event(
                &event_tx,
                serde_json::json!({
                    "type": "process_exited",
                    "summary": final_summary,
                }),
            );
        });

        Ok(summary)
    }

    pub async fn list(&self, kind: Option<&str>) -> Vec<ProcessSummary> {
        let handles: Vec<Arc<RwLock<RunState>>> = {
            let guard = self.runs.read().await;
            guard.iter().rev().cloned().collect()
        };
        let mut out = Vec::with_capacity(handles.len());
        for handle in handles {
            let state = handle.read().await;
            if let Some(k) = kind
                && state.summary.kind != k
            {
                continue;
            }
            out.push(state.summary.clone());
        }
        out
    }

    pub async fn running_labels(&self, kind: &str) -> Vec<String> {
        let handles: Vec<Arc<RwLock<RunState>>> = {
            let guard = self.runs.read().await;
            guard.iter().cloned().collect()
        };
        let mut labels = Vec::new();
        for handle in handles {
            let state = handle.read().await;
            if state.summary.kind == kind && state.summary.status == ProcessStatus::Running {
                labels.push(state.summary.label.clone());
            }
        }
        labels
    }

    pub async fn running_ids(&self, kind: &str) -> Vec<String> {
        let handles: Vec<Arc<RwLock<RunState>>> = {
            let guard = self.runs.read().await;
            guard.iter().cloned().collect()
        };
        let mut ids = Vec::new();
        for handle in handles {
            let state = handle.read().await;
            if state.summary.kind == kind && state.summary.status == ProcessStatus::Running {
                ids.push(state.summary.run_id.clone());
            }
        }
        ids
    }

    pub async fn read_output(&self, run_id: &str, after_seq: u64) -> Option<ProcessOutputPage> {
        let handle = self.find_run(run_id).await?;
        let state = handle.read().await;
        let truncated = after_seq > 0 && state.base_seq > after_seq + 1;
        let lines: Vec<OutputLine> = state
            .lines
            .iter()
            .filter(|line| line.seq > after_seq)
            .cloned()
            .collect();
        let next_seq = state.summary.latest_seq;
        Some(ProcessOutputPage {
            summary: state.summary.clone(),
            lines,
            truncated,
            next_seq,
        })
    }

    pub async fn stop(&self, run_id: &str) -> Result<ProcessSummary, ApiError> {
        let handle = self
            .find_run(run_id)
            .await
            .ok_or_else(|| ApiError::NotFound(format!("Process run `{run_id}` not found")))?;
        let summary = {
            let state = handle.read().await;
            if state.summary.status == ProcessStatus::Running {
                state.cancel.cancel();
                return Ok(state.summary.clone());
            }
            state.summary.clone()
        };
        let mut guard = self.runs.write().await;
        guard.retain(|entry| !Arc::ptr_eq(entry, &handle));
        Ok(summary)
    }

    pub async fn clear_finished(&self) -> usize {
        let handles: Vec<Arc<RwLock<RunState>>> = {
            let guard = self.runs.read().await;
            guard.iter().cloned().collect()
        };
        let mut keep = VecDeque::new();
        let mut removed = 0usize;
        for handle in handles {
            let is_running = handle.read().await.summary.status == ProcessStatus::Running;
            if is_running {
                keep.push_back(handle);
            } else {
                removed += 1;
            }
        }
        let mut guard = self.runs.write().await;
        *guard = keep;
        removed
    }

    async fn find_run(&self, run_id: &str) -> Option<Arc<RwLock<RunState>>> {
        let handles: Vec<Arc<RwLock<RunState>>> = {
            let guard = self.runs.read().await;
            guard.iter().cloned().collect()
        };
        for handle in handles {
            let state = handle.read().await;
            if state.summary.run_id == run_id {
                return Some(handle.clone());
            }
        }
        None
    }
}

async fn pump_stream<R: AsyncRead + Unpin>(
    mut reader: R,
    stream: OutputStream,
    tx: mpsc::Sender<(OutputStream, String)>,
) {
    let mut buf = [0_u8; 4096];
    let mut pending = Vec::<u8>::new();
    let sleep = tokio::time::sleep(PARTIAL_FLUSH_DELAY);
    tokio::pin!(sleep);

    loop {
        tokio::select! {
            read_res = reader.read(&mut buf) => {
                match read_res {
                    Ok(0) => {
                        if !pending.is_empty() {
                            let line = ProcessEngine::normalize_cr_line(&String::from_utf8_lossy(&pending));
                            let _ = tx.send((stream, line)).await;
                        }
                        break;
                    }
                    Ok(n) => {
                        pending.extend_from_slice(&buf[..n]);
                        while let Some(pos) = pending.iter().position(|b| *b == b'\n') {
                            let raw_slice: Vec<u8> = pending.drain(..=pos).collect();
                            let without_nl = &raw_slice[..raw_slice.len() - 1];
                            let line = ProcessEngine::normalize_cr_line(&String::from_utf8_lossy(without_nl));
                            if tx.send((stream, line)).await.is_err() {
                                return;
                            }
                        }
                        sleep.as_mut().reset(tokio::time::Instant::now() + PARTIAL_FLUSH_DELAY);
                    }
                    Err(_) => break,
                }
            }
            () = &mut sleep, if !pending.is_empty() => {
                // Flush un-terminated prompt/progress chunks so interactive tools stream promptly.
                let drained = std::mem::take(&mut pending);
                let partial = ProcessEngine::normalize_cr_line(&String::from_utf8_lossy(&drained));
                if !partial.is_empty() && tx.send((stream, partial)).await.is_err() {
                    return;
                }
                sleep.as_mut().reset(tokio::time::Instant::now() + PARTIAL_FLUSH_DELAY);
            }
        }
    }
}

async fn kill_process_tree(pid: Option<u32>) {
    let Some(pid) = pid else {
        return;
    };
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = Command::new("taskkill")
            .args(["/F", "/T", "/PID", &pid.to_string()])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-KILL", &format!("-{pid}")])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
}

fn emit_event(tx: &Option<broadcast::Sender<String>>, payload: serde_json::Value) {
    if let Some(sender) = tx {
        let _ = sender.send(payload.to_string());
    }
}

fn flush_output_batch(
    tx: &Option<broadcast::Sender<String>>,
    run_id: &str,
    kind: &str,
    label: &str,
    batch: &mut Vec<OutputLine>,
) {
    if batch.is_empty() {
        return;
    }
    let lines = std::mem::take(batch);
    emit_event(
        tx,
        serde_json::json!({
            "type": "process_output",
            "runId": run_id,
            "kind": kind,
            "label": label,
            "lines": lines,
        }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_cr_overwrites_without_wiping_text() {
        assert_eq!(ProcessEngine::normalize_cr_line("hello\r"), "hello");
        assert_eq!(
            ProcessEngine::normalize_cr_line("step 1\rstep 2\rstep 3"),
            "step 3"
        );
        assert_eq!(ProcessEngine::normalize_cr_line("plain line"), "plain line");
    }

    #[tokio::test]
    async fn streams_full_stdout_and_supports_after_seq_cursor() {
        let engine = ProcessEngine::new();
        let (tx, mut rx) = broadcast::channel(128);

        #[cfg(windows)]
        let spec = ProcessSpawnSpec::new(
            "test",
            "echo-multi",
            "cmd",
            vec![
                "/C".into(),
                "echo alpha && echo beta 1>&2 && echo gamma".into(),
            ],
        );
        #[cfg(not(windows))]
        let spec = ProcessSpawnSpec::new(
            "test",
            "echo-multi",
            "sh",
            vec!["-c".into(), "echo alpha; echo beta >&2; echo gamma".into()],
        );

        let summary = engine.spawn(spec, Some(tx)).await.unwrap();
        let mut saw_exit = false;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
        while !saw_exit && tokio::time::Instant::now() < deadline {
            if let Ok(Ok(msg)) = tokio::time::timeout(Duration::from_millis(200), rx.recv()).await {
                let parsed: serde_json::Value = serde_json::from_str(&msg).unwrap();
                if parsed["type"] == "process_exited"
                    && parsed["summary"]["runId"] == summary.run_id
                {
                    saw_exit = true;
                }
            }
        }
        assert!(saw_exit, "process should emit process_exited event");

        let full = engine.read_output(&summary.run_id, 0).await.unwrap();
        assert_eq!(full.summary.status, ProcessStatus::Succeeded);
        let texts: Vec<&str> = full.lines.iter().map(|l| l.text.trim()).collect();
        assert!(texts.contains(&"alpha"));
        assert!(texts.contains(&"beta"));
        assert!(texts.contains(&"gamma"));

        let delta = engine.read_output(&summary.run_id, 1).await.unwrap();
        assert!(delta.lines.iter().all(|l| l.seq > 1));

        let _ = engine.stop(&summary.run_id).await.unwrap();
        assert!(engine.list(None).await.is_empty());
    }

    #[tokio::test]
    async fn rejects_duplicate_conflict_key_while_running() {
        let engine = ProcessEngine::new();
        #[cfg(windows)]
        let mk_spec = || {
            let mut s = ProcessSpawnSpec::new(
                "test",
                "sleeper",
                "cmd",
                vec!["/C".into(), "ping -n 3 127.0.0.1 >nul".into()],
            );
            s.conflict_key = Some("singleton".into());
            s
        };
        #[cfg(not(windows))]
        let mk_spec = || {
            let mut s =
                ProcessSpawnSpec::new("test", "sleeper", "sh", vec!["-c".into(), "sleep 2".into()]);
            s.conflict_key = Some("singleton".into());
            s
        };

        let first = engine.spawn(mk_spec(), None).await.unwrap();
        assert!(first.pid.is_some(), "spawned process should expose OS PID");
        let dup = engine.spawn(mk_spec(), None).await;
        assert!(matches!(dup, Err(ApiError::Conflict(_))));
        let _ = engine.stop(&first.run_id).await;

        let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
        loop {
            let page = engine.read_output(&first.run_id, 0).await.unwrap();
            if page.summary.status == ProcessStatus::Cancelled {
                break;
            }
            assert!(
                tokio::time::Instant::now() < deadline,
                "cancelled process should transition to Cancelled promptly"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}
