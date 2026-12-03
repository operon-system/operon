# Plan 001: Unify `daemon.token` and `daemon.pid` storage path across daemon, CLI, Vite, and Tauri

> **Executor instructions**: Follow this plan step by step. Run every
> verification command and confirm the expected result before moving to
> the next step. If anything in the "STOP conditions" section occurs, stop and
> report — do not improvise. When done, update the status row for this plan
> in `plans/README.md` — unless a reviewer dispatched you and told you they
> maintain the index.
>
> **Drift check (run first)**:
> - `git diff --stat 7c7a3dd8..HEAD -- crates/cli/src/core/daemon_auth.rs crates/cli/src/commands/daemon/supervisor.rs`
> - `git -C console diff --stat 4cd6415..HEAD -- apps/shell/vite.config.ts apps/shell/src-tauri/src/lib.rs`
> If any in-scope file changed since this plan was written, compare the
> "Current state" excerpts against the live code before proceeding; on a
> mismatch, treat it as a STOP condition.

## Status

- **Priority**: P1
- **Effort**: S
- **Risk**: LOW
- **Depends on**: none
- **Category**: bug
- **Planned at**: commit `7c7a3dd8` (`console` `4cd6415`), 2026-12-03

## Why this matters

When `DATA_DIR` is unset (the default, and `.env` has `DATA_DIR=`), the Rust daemon resolves `config.data_dir` to `~/.operon/data` and writes `daemon.token` and `daemon.pid` to `~/.operon/data/daemon/`. Meanwhile, CLI's `read_local_daemon_token()`, Console's Vite dev bridge, and Console's Tauri `get_daemon_token` command all read from `~/.operon/daemon/daemon.token`. Because the file is missing at `~/.operon/daemon/daemon.token`, Console and CLI requests omit `Authorization: Bearer <token>` and every protected `/api/v1/*` call (such as `GET /api/v1/browsers` and `GET /api/v1/tasks`) fails with `401 Unauthorized`.

## Current state

- `crates/cli/src/config/mod.rs:60-65` — sets `data_dir` to `canonical_ssot_dir().join("data")` (`~/.operon/data`) when `DATA_DIR` is unset:
  ```rust
  let data_dir = env::var(crate::constants::ENV_DATA_DIR).unwrap_or_else(|_| {
      canonical_ssot_dir()
          .join(crate::constants::DIR_DATA)
          .to_string_lossy()
          .to_string()
  });
  ```
- `crates/cli/src/commands/daemon/supervisor.rs:423-425` — writes `daemon.token` using `&config.data_dir` (`~/.operon/data/daemon/daemon.token`):
  ```rust
  let daemon_token = crate::core::daemon_auth::generate_daemon_token();
  let token_file_path =
      crate::core::daemon_auth::write_daemon_token_file(&config.data_dir, &daemon_token)?;
  ```
- `crates/cli/src/core/daemon_auth.rs:50-61` — `read_local_daemon_token()` falls back to `canonical_ssot_dir().join("daemon").join("daemon.token")` (`~/.operon/daemon/daemon.token`), missing `~/.operon/data/daemon/daemon.token`.
- `console/apps/shell/vite.config.ts:14-16` — reads `path.join(dataDir || path.join(os.homedir(), '.operon'), 'daemon', 'daemon.token')`.
- `console/apps/shell/src-tauri/src/lib.rs:96-106` — `get_daemon_token` reads `base.join("daemon").join("daemon.token")` where `base` defaults to `~/.operon`.
- **Constraint (`CONSTRAINTS.md` Invariant S1 & S2)**: Store local state under `~/.operon/` (or `$DATA_DIR/`) using standard directories; do not add fallback chains to hide missing config. The canonical fix is a single deterministic path: when `DATA_DIR` is unset, `daemon.token` lives at `~/.operon/daemon/daemon.token` (or `~/.operon/data/daemon/daemon.token` everywhere — **use `~/.operon/daemon/daemon.token` via `canonical_ssot_dir()` for `daemon.token` and `daemon.pid`, or check `DATA_DIR` -> `canonical_ssot_dir()` consistently**). Actually, because `supervisor.rs` also uses `get_pid_file_path(&config.data_dir)` (`~/.operon/data/daemon/daemon.pid`) and `CONSTRAINTS.md` P3 says PID lock files live in `~/.operon/`, updating `read_local_daemon_token()`, `vite.config.ts`, and `src-tauri/src/lib.rs` to check `DATA_DIR/daemon/daemon.token` when `DATA_DIR` is set and `~/.operon/data/daemon/daemon.token` when unset—OR having `supervisor.rs` write `daemon.token` to `canonical_ssot_dir().join("daemon")`—both work. **Choose having `daemon_auth.rs` resolve `canonical_ssot_dir()` (or `DATA_DIR` if non-empty) so `daemon.token` is always at `<SSOT_ROOT>/daemon/daemon.token` (`~/.operon/daemon/daemon.token`)**, matching `vite.config.ts`, `src-tauri/src/lib.rs`, `read_local_daemon_token()`, and `CONSTRAINTS.md` P3.

## Commands you will need

| Purpose | Command | Expected on success |
|---|---|---|
| Rust quick check | `cargo check --workspace --all-targets` | exit 0 |
| Rust local CI | `node scripts/local-ci.mjs core` | exit 0 (fmt, clippy, tests pass) |
| Console typecheck | `pnpm --dir console check:type` | exit 0 |
| Console local CI | `node scripts/local-ci.mjs console` | exit 0 |

## Scope

**In scope** (the only files you should modify):
- `crates/cli/src/core/daemon_auth.rs`
- `crates/cli/src/commands/daemon/supervisor.rs` (only `write_daemon_token_file` / token path resolution if needed)
- `console/apps/shell/vite.config.ts` (only if aligning empty `DATA_DIR` or keeping as-is; verify)
- `console/apps/shell/src-tauri/src/lib.rs` (verify `get_daemon_token` path matches)

**Out of scope** (do NOT touch):
- `crates/cli/src/config/mod.rs` — `config.data_dir` (`~/.operon/data`) is used for `operon.sqlite` and `browsers/`; changing it would relocate existing databases and browser profiles.
- `console/apps/shell/src/kernel/daemon-token.ts` — client caching/retry logic is separate.

## Git workflow

- Branch: `advisor/001-unify-daemon-token-path` (note: `console/` is a git submodule; commit inside `console/` only if `console/` files are modified, otherwise keep `console/` clean).
- Commit message style: `fix(daemon,auth): unify daemon.token path under canonical SSOT root`
- Do NOT push unless instructed.

## Steps

### Step 1: Resolve `daemon.token` path via `canonical_ssot_dir()` in `daemon_auth.rs`
In `crates/cli/src/core/daemon_auth.rs`:
- Update `get_token_file_path` (or add `canonical_token_file_path()`) so that when `ENV_DATA_DIR` (`DATA_DIR`) is unset or empty, it resolves to `crate::config::canonical_ssot_dir().join(crate::constants::DIR_WORKER).join(crate::constants::FILE_WORKER_TOKEN)` (`~/.operon/daemon/daemon.token`).
- In `read_local_daemon_token()`, ensure `ENV_DATA_DIR` is only used when `!trimmed.is_empty()`, and the canonical path is `canonical_ssot_dir().join("daemon").join("daemon.token")`.

**Verify**: `cargo check --workspace --all-targets` → exit 0.

### Step 2: Write `daemon.token` to the canonical path in `supervisor.rs`
In `crates/cli/src/commands/daemon/supervisor.rs:423-425`:
- Pass the canonical token directory root (i.e. `canonical_ssot_dir()` when `DATA_DIR` is unset/empty, matching `read_local_daemon_token()`, `vite.config.ts`, and `src-tauri/src/lib.rs`) to `write_daemon_token_file(...)` (or use `write_canonical_daemon_token_file(&daemon_token)`).
- Ensure `supervisor.rs` shutdown cleanup (`token_file_clone` around line 556) removes the exact same path.

**Verify**: `cargo check --workspace --all-targets` → exit 0.

### Step 3: Add unit test verifying write + read round-trip with empty/unset `DATA_DIR`
In `crates/cli/src/core/daemon_auth.rs`, add a `#[cfg(test)] mod tests` test that:
1. Uses a tempdir for `USERPROFILE`/`HOME` (or passes root directly to a testable helper) with `DATA_DIR` unset/empty.
2. Writes a token with `write_daemon_token_file` and asserts it exists at `<root>/daemon/daemon.token` (not `<root>/data/daemon/daemon.token`).
3. Asserts `read_local_daemon_token_from(...)` returns the exact token.

**Verify**: `node scripts/local-ci.mjs core` → exit 0, all tests pass.

## Test plan

- New unit test in `crates/cli/src/core/daemon_auth.rs` covering write/read path parity when `DATA_DIR` is unset/empty vs set.
- Verification: `node scripts/local-ci.mjs core` → exit 0.

## Done criteria

- [ ] `crates/cli/src/commands/daemon/supervisor.rs` writes `daemon.token` to `<SSOT_ROOT>/daemon/daemon.token` (`~/.operon/daemon/daemon.token` when `DATA_DIR` is unset/empty).
- [ ] `crates/cli/src/core/daemon_auth.rs` `read_local_daemon_token()` reads from the exact same path.
- [ ] `node scripts/local-ci.mjs core` exits 0.
- [ ] `pnpm --dir console check:type` exits 0.
- [ ] No files outside the in-scope list are modified (`git status`).
- [ ] `plans/README.md` status row updated to `DONE`.

## STOP conditions

Stop and report back (do not improvise) if:
- Any excerpt in "Current state" does not match the live file.
- `node scripts/local-ci.mjs core` fails twice after a reasonable fix attempt.
- Changing `daemon.token` path requires modifying `operon.sqlite` or `browsers/` storage paths.

## Maintenance notes

- `daemon.pid` in `supervisor.rs` still uses `get_pid_file_path(&config.data_dir)` (`~/.operon/data/daemon/daemon.pid`). Plan 004 handles PID lock hardening; keep `daemon.pid` and `daemon.token` paths aligned if Plan 004 moves `daemon.pid` to `~/.operon/daemon/daemon.pid`.
- Never log or print the contents of `daemon.token` in stdout, logs, or tests.
