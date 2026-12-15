# Plan 004: Propagate archive errors before profile deletion and enforce single-instance gateway PID lock

> **Executor instructions**: Follow this plan step by step. Run every
> verification command and confirm the expected result before moving to
> the next step. If anything in the "STOP conditions" section occurs, stop and
> report — do not improvise. When done, update the status row for this plan
> in `plans/README.md` — unless a reviewer dispatched you and told you they
> maintain the index.
>
> **Drift check (run first)**:
> `git diff --stat 7c7a3dd8..HEAD -- crates/cli/src/core/browser/archive.rs crates/cli/src/commands/gateway/supervisor.rs`
> If any in-scope file changed since this plan was written, compare the
> "Current state" excerpts against the live code before proceeding; on a
> mismatch, treat it as a STOP condition.

## Status

- **Priority**: P1
- **Effort**: M
- **Risk**: MED
- **Depends on**: plans/001-unify-gateway-token-path.md
- **Category**: bug
- **Planned at**: commit `7c7a3dd8`, 2026-12-03

## Why this matters

Two data-integrity and lifecycle bugs exist in the Rust CLI/gateway:
1. `zip_browser_folder` discards `std::io::copy` and `append_entry_to_zip` errors (`let _ = ...`) and then unconditionally calls `remove_dir_all(user_data_dir)`, silently deleting live browser profiles when archiving fails (e.g., locked file or disk full).
2. `run_server` in `supervisor.rs` overwrites `gateway.pid` and `gateway.token` before `socket.bind` (and sets `SO_REUSEADDR` on Windows), so launching a second gateway clobbers the active gateway's PID/token files and breaks running clients (`CONSTRAINTS.md` Invariants P1–P3).

## Current state

- `crates/cli/src/core/browser/archive.rs:25-33,105-115`:
  ```rust
  if path.is_dir() {
      let _ = zip.add_directory(name, options);
  } else if path.is_file() {
      zip.start_file(name, options)?;
      if let Ok(mut f) = std::fs::File::open(path) {
          let _ = std::io::copy(&mut f, zip);
      }
  }
  ```
  And at lines 105–114:
  ```rust
  let _ = append_entry_to_zip(&mut zip, &path, &name, options);
  ...
  zip.finish()?;
  Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
  ...
  let _ = tokio::fs::remove_dir_all(user_data_dir).await;
  ```
- `crates/cli/src/commands/gateway/supervisor.rs:419-429,539-543`:
  - `run_server` writes `gateway.pid` (line 421) and `gateway.token` (line 425) before `socket.bind` (line 542).
  - Line 540 calls `socket.set_reuse_address(true)?;` unconditionally (even on Windows, where `SO_REUSEADDR` allows dual-binding on the same port).
  - Detached parent (lines 375–376) writes `gateway.pid` without ensuring `<pid_dir>` exists.
- **Constraint (`CONSTRAINTS.md` P1 & P3)**: Only one `gateway` may bind `127.0.0.1:8765`, and PID lock files must verify the target executable against the OS process list before signaling.

## Commands you will need

| Purpose | Command | Expected on success |
|---|---|---|
| Rust quick check | `cargo check --workspace --all-targets` | exit 0 |
| Rust local CI | `node scripts/local-ci.mjs core` | exit 0 (fmt, clippy, tests pass) |

## Scope

**In scope** (the only files you should modify):
- `crates/cli/src/core/browser/archive.rs`
- `crates/cli/src/commands/gateway/supervisor.rs`

**Out of scope** (do NOT touch):
- `crates/cli/src/core/gateway_auth.rs` — handled in Plan 001.
- `crates/browser/` — no changes needed.

## Git workflow

- Branch: `advisor/004-fix-archive-loss-and-gateway-pid-lock`
- Commit message style: `fix(browser,gateway): propagate archive errors and enforce single-instance PID lock`
- Do NOT push unless instructed.

## Steps

### Step 1: Propagate errors and write atomically in `archive.rs`
In `crates/cli/src/core/browser/archive.rs`:
- In `append_entry_to_zip`: propagate `zip.add_directory(name, options)?`, `std::fs::File::open(path)?`, and `std::io::copy(&mut f, zip)?` instead of `let _ = ...` / ignoring open errors.
- In `zip_browser_folder`:
  - Propagate `append_entry_to_zip(&mut zip, &path, &name, options)?` and `std::fs::read_dir(&dir)?`.
  - Write to a temporary file (`<id>.zip.tmp`), call `zip.finish()?` + `sync_all()`/drop, then atomically rename to `<id>.zip` (cleaning up `.zip.tmp` on error).
  - Only call `tokio::fs::remove_dir_all(user_data_dir).await?` after the atomic rename succeeds.

**Verify**: `cargo check --workspace --all-targets` → exit 0.

### Step 2: Enforce single-instance check & bind before writing PID/token in `supervisor.rs`
In `crates/cli/src/commands/gateway/supervisor.rs`:
- Before generating/writing `gateway.token` or `gateway.pid` in `run_server`, check whether `gateway.pid` exists and corresponds to a live `operon`/`opn` process (using `sysinfo`, matching `CONSTRAINTS.md` P3). If a live gateway is already running, return an explicit error (`"Gateway is already running (PID ...)"`) without touching `gateway.pid` or `gateway.token`.
- Bind the listening socket (`socket.bind`) **before** writing `gateway.pid` and `gateway.token`.
- Guard `socket.set_reuse_address(true)` with `#[cfg(not(windows))]` so Windows fails fast with `AddrInUse` instead of dual-binding.
- In the detached spawn path (lines 375–376), ensure `std::fs::create_dir_all(pid_file_path.parent())` before writing `gateway.pid`, and only write if `gateway.pid` is not already held by a live gateway.

**Verify**: `cargo check --workspace --all-targets` → exit 0.

### Step 3: Add unit tests for `archive.rs` and PID guard in `supervisor.rs`
- In `crates/cli/src/core/browser/archive.rs`: add tests verifying:
  1. Happy path: `zip_browser_folder` creates `<id>.zip` and removes `user_data_dir`.
  2. Failure path: when a file is unreadable/missing or `append_entry_to_zip` errors, `zip_browser_folder` returns `Err`, leaves no partial `<id>.zip`, and preserves `user_data_dir`.
- In `crates/cli/src/commands/gateway/supervisor.rs`: add a unit test verifying stale PID files (non-existent PID) are recoverable while live-process checks fail fast.

**Verify**: `node scripts/local-ci.mjs core` → exit 0, all tests pass.

## Test plan

- Unit tests in `crates/cli/src/core/browser/archive.rs` (happy path + error preserves `user_data_dir`).
- Unit test in `crates/cli/src/commands/gateway/supervisor.rs` for stale vs active PID detection.
- Verification: `node scripts/local-ci.mjs core` → exit 0.

## Done criteria

- [ ] `zip_browser_folder` propagates all I/O and zip errors and never deletes `user_data_dir` on failure.
- [ ] `run_server` binds `:8765` and checks active PID before writing `gateway.pid` and `gateway.token`.
- [ ] `SO_REUSEADDR` is disabled on Windows in `supervisor.rs`.
- [ ] `node scripts/local-ci.mjs core` exits 0.
- [ ] `plans/README.md` status row updated to `DONE`.

## STOP conditions

Stop and report back (do not improvise) if:
- Any excerpt in "Current state" does not match the live file.
- `opn gateway stop` or `opn gateway status` expects `gateway.pid` in a different location than `supervisor.rs` uses (check `get_pid_file_path` callers first).
- `node scripts/local-ci.mjs core` fails twice after a reasonable fix attempt.

## Maintenance notes

- Keep `gateway.pid` and `gateway.token` directory creation consistent with Plan 001.
- On Unix, `SO_REUSEADDR` remains enabled for fast `TIME_WAIT` restarts; on Windows, `SO_EXCLUSIVEADDRUSE` or omitting `SO_REUSEADDR` prevents dual-bind.
