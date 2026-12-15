# Plan 001: Unify `gateway.token` and `gateway.pid` storage path across gateway, CLI, Vite, and Tauri

> **Executor instructions**: Follow this plan step by step. Run every
> verification command and confirm the expected result before moving to
> the next step. If anything in the "STOP conditions" section occurs, stop and
> report — do not improvise. When done, update the status row for this plan
> in `plans/README.md` — unless a reviewer dispatched you and told you they
> maintain the index.
>
> **Drift check (run first)**:
> - `git diff --stat 7c7a3dd8..HEAD -- crates/cli/src/core/gateway_auth.rs crates/cli/src/commands/gateway/supervisor.rs`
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

When `DATA_DIR` is unset (the default, and `.env` has `DATA_DIR=`), the Rust gateway resolves `config.data_dir` to `~/.operon/data` and writes `gateway.token` and `gateway.pid` to `~/.operon/data/gateway/`. Meanwhile, CLI's `read_local_gateway_token()`, Console's Vite dev bridge, and Console's Tauri `get_gateway_token` command all read from `~/.operon/gateway/gateway.token`. Because the file is missing at `~/.operon/gateway/gateway.token`, Console and CLI requests omit `Authorization: Bearer <token>` and every protected `/api/v1/*` call (such as `GET /api/v1/browsers` and `GET /api/v1/tasks`) fails with `401 Unauthorized`.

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
- `crates/cli/src/commands/gateway/supervisor.rs:423-425` — writes `gateway.token` using `&config.data_dir` (`~/.operon/data/gateway/gateway.token`):
  ```rust
  let gateway_token = crate::core::gateway_auth::generate_gateway_token();
  let token_file_path =
      crate::core::gateway_auth::write_gateway_token_file(&config.data_dir, &gateway_token)?;
  ```
- `crates/cli/src/core/gateway_auth.rs:50-61` — `read_local_gateway_token()` falls back to `canonical_ssot_dir().join("gateway").join("gateway.token")` (`~/.operon/gateway/gateway.token`), missing `~/.operon/data/gateway/gateway.token`.
- `console/apps/shell/vite.config.ts:14-16` — reads `path.join(dataDir || path.join(os.homedir(), '.operon'), 'gateway', 'gateway.token')`.
- `console/apps/shell/src-tauri/src/lib.rs:96-106` — `get_gateway_token` reads `base.join("gateway").join("gateway.token")` where `base` defaults to `~/.operon`.
- **Constraint (`CONSTRAINTS.md` Invariant S1 & S2)**: Store local state under `~/.operon/` (or `$DATA_DIR/`) using standard directories; do not add fallback chains to hide missing config. The canonical fix is a single deterministic path: when `DATA_DIR` is unset, `gateway.token` lives at `~/.operon/gateway/gateway.token` (or `~/.operon/data/gateway/gateway.token` everywhere — **use `~/.operon/gateway/gateway.token` via `canonical_ssot_dir()` for `gateway.token` and `gateway.pid`, or check `DATA_DIR` -> `canonical_ssot_dir()` consistently**). Actually, because `supervisor.rs` also uses `get_pid_file_path(&config.data_dir)` (`~/.operon/data/gateway/gateway.pid`) and `CONSTRAINTS.md` P3 says PID lock files live in `~/.operon/`, updating `read_local_gateway_token()`, `vite.config.ts`, and `src-tauri/src/lib.rs` to check `DATA_DIR/gateway/gateway.token` when `DATA_DIR` is set and `~/.operon/data/gateway/gateway.token` when unset—OR having `supervisor.rs` write `gateway.token` to `canonical_ssot_dir().join("gateway")`—both work. **Choose having `gateway_auth.rs` resolve `canonical_ssot_dir()` (or `DATA_DIR` if non-empty) so `gateway.token` is always at `<SSOT_ROOT>/gateway/gateway.token` (`~/.operon/gateway/gateway.token`)**, matching `vite.config.ts`, `src-tauri/src/lib.rs`, `read_local_gateway_token()`, and `CONSTRAINTS.md` P3.

## Commands you will need

| Purpose | Command | Expected on success |
|---|---|---|
| Rust quick check | `cargo check --workspace --all-targets` | exit 0 |
| Rust local CI | `node scripts/local-ci.mjs core` | exit 0 (fmt, clippy, tests pass) |
| Console typecheck | `pnpm --dir console check:type` | exit 0 |
| Console local CI | `node scripts/local-ci.mjs console` | exit 0 |

## Scope

**In scope** (the only files you should modify):
- `crates/cli/src/core/gateway_auth.rs`
- `crates/cli/src/commands/gateway/supervisor.rs` (only `write_gateway_token_file` / token path resolution if needed)
- `console/apps/shell/vite.config.ts` (only if aligning empty `DATA_DIR` or keeping as-is; verify)
- `console/apps/shell/src-tauri/src/lib.rs` (verify `get_gateway_token` path matches)

**Out of scope** (do NOT touch):
- `crates/cli/src/config/mod.rs` — `config.data_dir` (`~/.operon/data`) is used for `operon.sqlite` and `browsers/`; changing it would relocate existing databases and browser profiles.
- `console/apps/shell/src/kernel/gateway-token.ts` — client caching/retry logic is separate.

## Git workflow

- Branch: `advisor/001-unify-gateway-token-path` (note: `console/` is a git submodule; commit inside `console/` only if `console/` files are modified, otherwise keep `console/` clean).
- Commit message style: `fix(gateway,auth): unify gateway.token path under canonical SSOT root`
- Do NOT push unless instructed.

## Steps

### Step 1: Resolve `gateway.token` path via `canonical_ssot_dir()` in `gateway_auth.rs`
In `crates/cli/src/core/gateway_auth.rs`:
- Update `get_token_file_path` (or add `canonical_token_file_path()`) so that when `ENV_DATA_DIR` (`DATA_DIR`) is unset or empty, it resolves to `crate::config::canonical_ssot_dir().join(crate::constants::DIR_WORKER).join(crate::constants::FILE_WORKER_TOKEN)` (`~/.operon/gateway/gateway.token`).
- In `read_local_gateway_token()`, ensure `ENV_DATA_DIR` is only used when `!trimmed.is_empty()`, and the canonical path is `canonical_ssot_dir().join("gateway").join("gateway.token")`.

**Verify**: `cargo check --workspace --all-targets` → exit 0.

### Step 2: Write `gateway.token` to the canonical path in `supervisor.rs`
In `crates/cli/src/commands/gateway/supervisor.rs:423-425`:
- Pass the canonical token directory root (i.e. `canonical_ssot_dir()` when `DATA_DIR` is unset/empty, matching `read_local_gateway_token()`, `vite.config.ts`, and `src-tauri/src/lib.rs`) to `write_gateway_token_file(...)` (or use `write_canonical_gateway_token_file(&gateway_token)`).
- Ensure `supervisor.rs` shutdown cleanup (`token_file_clone` around line 556) removes the exact same path.

**Verify**: `cargo check --workspace --all-targets` → exit 0.

### Step 3: Add unit test verifying write + read round-trip with empty/unset `DATA_DIR`
In `crates/cli/src/core/gateway_auth.rs`, add a `#[cfg(test)] mod tests` test that:
1. Uses a tempdir for `USERPROFILE`/`HOME` (or passes root directly to a testable helper) with `DATA_DIR` unset/empty.
2. Writes a token with `write_gateway_token_file` and asserts it exists at `<root>/gateway/gateway.token` (not `<root>/data/gateway/gateway.token`).
3. Asserts `read_local_gateway_token_from(...)` returns the exact token.

**Verify**: `node scripts/local-ci.mjs core` → exit 0, all tests pass.

## Test plan

- New unit test in `crates/cli/src/core/gateway_auth.rs` covering write/read path parity when `DATA_DIR` is unset/empty vs set.
- Verification: `node scripts/local-ci.mjs core` → exit 0.

## Done criteria

- [ ] `crates/cli/src/commands/gateway/supervisor.rs` writes `gateway.token` to `<SSOT_ROOT>/gateway/gateway.token` (`~/.operon/gateway/gateway.token` when `DATA_DIR` is unset/empty).
- [ ] `crates/cli/src/core/gateway_auth.rs` `read_local_gateway_token()` reads from the exact same path.
- [ ] `node scripts/local-ci.mjs core` exits 0.
- [ ] `pnpm --dir console check:type` exits 0.
- [ ] No files outside the in-scope list are modified (`git status`).
- [ ] `plans/README.md` status row updated to `DONE`.

## STOP conditions

Stop and report back (do not improvise) if:
- Any excerpt in "Current state" does not match the live file.
- `node scripts/local-ci.mjs core` fails twice after a reasonable fix attempt.
- Changing `gateway.token` path requires modifying `operon.sqlite` or `browsers/` storage paths.

## Maintenance notes

- `gateway.pid` in `supervisor.rs` still uses `get_pid_file_path(&config.data_dir)` (`~/.operon/data/gateway/gateway.pid`). Plan 004 handles PID lock hardening; keep `gateway.pid` and `gateway.token` paths aligned if Plan 004 moves `gateway.pid` to `~/.operon/gateway/gateway.pid`.
- Never log or print the contents of `gateway.token` in stdout, logs, or tests.
