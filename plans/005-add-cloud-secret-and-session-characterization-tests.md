# Plan 005: Add characterization and router tests for Cloud auth, secret store, and browser sync

> **Executor instructions**: Follow this plan step by step. Run every
> verification command and confirm the expected result before moving to
> the next step. If anything in the "STOP conditions" section occurs, stop and
> report — do not improvise. When done, update the status row for this plan
> in `plans/README.md` — unless a reviewer dispatched you and told you they
> maintain the index.
>
> **Drift check (run first)**:
> `git diff --stat 7c7a3dd8..HEAD -- crates/cli/src/api/handlers/system/cloud.rs crates/cli/src/api/handlers/secrets.rs crates/cli/src/infrastructure/cloud/secret_sync.rs crates/cli/src/infrastructure/cloud/browser_sync.rs`
> If any in-scope file changed since this plan was written, compare the
> "Current state" excerpts against the live code before proceeding; on a
> mismatch, treat it as a STOP condition.

## Status

- **Priority**: P2
- **Effort**: M
- **Risk**: LOW
- **Depends on**: plans/002-harden-gateway-auth-callback-and-session-inputs.md
- **Category**: tests
- **Planned at**: commit `7c7a3dd8`, 2026-12-03

## Why this matters

`crates/cli/src/api/handlers/system/cloud.rs` (495 lines), `crates/cli/src/api/handlers/secrets.rs` (331 lines), `crates/cli/src/infrastructure/cloud/secret_sync.rs` (185 lines), and `crates/cli/src/infrastructure/cloud/browser_sync.rs` (229 lines) currently have **zero** automated tests. These modules handle desktop OAuth callbacks, X25519 sealed-box DEK unsealing, XChaCha20-Poly1305 secret encryption/rotation, and remote browser lock acquire/release. Adding characterization tests now prevents silent regressions and unblocks safe refactoring of duplicated Supabase RPC callers.

## Current state

- `crates/cli/src/api/routes.rs:376-600` — provides the repo's exemplar `create_test_state()` + `axum::Router::oneshot` test pattern using `OperonDbPool::new_in_memory()`.
- `crates/cli/src/api/handlers/system/cloud.rs:1-495` — 0 `#[test]` / `#[tokio::test]` functions.
- `crates/cli/src/api/handlers/secrets.rs:1-331` — 0 `#[test]` / `#[tokio::test]` functions.
- `crates/cli/src/infrastructure/cloud/secret_sync.rs:1-185` — 0 `#[test]` / `#[tokio::test]` functions.
- `crates/cli/src/infrastructure/cloud/browser_sync.rs:1-229` — 0 `#[test]` / `#[tokio::test]` functions.

## Commands you will need

| Purpose | Command | Expected on success |
|---|---|---|
| Rust quick check | `cargo check --workspace --all-targets` | exit 0 |
| Rust local CI | `node scripts/local-ci.mjs core` | exit 0 (fmt, clippy, tests pass) |

## Scope

**In scope** (the only files you should modify):
- `crates/cli/src/api/handlers/secrets.rs` (add `#[cfg(test)] mod tests`)
- `crates/cli/src/api/handlers/system/cloud.rs` (add `#[cfg(test)] mod tests`)
- `crates/cli/src/infrastructure/cloud/secret_sync.rs` (add `#[cfg(test)] mod tests`)
- `crates/cli/src/infrastructure/cloud/browser_sync.rs` (add `#[cfg(test)] mod tests`)

**Out of scope** (do NOT touch):
- Production behavior of `cloud.rs`, `secrets.rs`, `secret_sync.rs`, or `browser_sync.rs` (except minimal `pub(crate)` visibility or constructor helper for injecting a mock `cloud_url` in tests if needed).
- `crates/cli/Cargo.toml` — do not add new test dependencies (`axum` + `tokio::net::TcpListener` are already available to spin up an in-process mock HTTP server).

## Git workflow

- Branch: `advisor/005-add-cloud-secret-and-session-characterization-tests`
- Commit message style: `test(cloud,secrets): add handler and sync characterization tests`
- Do NOT push unless instructed.

## Steps

### Step 1: Add `browser_sync.rs` mock-HTTP tests
In `crates/cli/src/infrastructure/cloud/browser_sync.rs`:
- Add `#[cfg(test)] mod tests` that binds an ephemeral `tokio::net::TcpListener` (`127.0.0.1:0`) with an `axum::Router` mocking `/rest/v1/rpc/acquire_browser` and `/rest/v1/rpc/release_browser`.
- Test:
  1. `acquire_remote_browser_lock` succeeds when `{ "success": true }`.
  2. `acquire_remote_browser_lock` returns `ApiError::Conflict` when `{ "success": false, "locked_by_device_id": "dev-other" }`.
  3. `release_remote_browser_lock` succeeds on `200` and propagates error on non-success JSON.
  4. `resolve_cloud_storage_key` formats `<workspace_id>/<profile_uuid>.tar.zst`.

**Verify**: `cargo test -p operon-cli browser_sync` (or `cargo test --workspace`) → new tests pass.

### Step 2: Add `secret_sync.rs` and `secrets.rs` tests
- In `crates/cli/src/infrastructure/cloud/secret_sync.rs`:
  - Test `decode_b64_clean` (whitespace/newlines stripped, invalid base64 rejected).
  - Test AEAD + sealed-box round-trip or `SecretClient` push/pull against an ephemeral local `axum` mock server returning a sealed DEK for a test `DeviceKeypair`.
- In `crates/cli/src/api/handlers/secrets.rs`:
  - Using `tempfile::tempdir()` (or `std::env::temp_dir()` unique subdir) for `config.data_dir` and `create_router(state).oneshot(...)` (model after `crates/cli/src/api/routes.rs:384-460`):
    1. `GET /api/v1/secrets` returns `200` with `enrolled: false` when `.identity.json` is absent.
    2. `POST /api/v1/secrets/credentials` + `GET /api/v1/secrets/credentials` stores and lists secret names without ever returning the plaintext value.
    3. `DELETE /api/v1/secrets/credentials/{name}` removes the secret and returns `affected: 1`.

**Verify**: `cargo test --workspace` → new tests pass.

### Step 3: Add `system/cloud.rs` handler tests
In `crates/cli/src/api/handlers/system/cloud.rs`:
- Using `create_router(state).oneshot(...)` with isolated `tempdir` `data_dir`:
  1. `GET /api/v1/system/cloud/status` returns `200` with `enrolled: false` when unauthenticated.
  2. `POST /api/v1/system/cloud/auth/start` returns an `authUrl` containing a generated `state` nonce.
  3. `POST /api/v1/system/cloud/logout` succeeds cleanly when no identity file exists.

**Verify**: `node scripts/local-ci.mjs core` → exit 0, all tests pass.

## Test plan

- `browser_sync.rs`: 4 unit tests against in-process mock `axum` server.
- `secret_sync.rs`: `decode_b64_clean` + mock RPC tests.
- `secrets.rs`: 3 `oneshot` router tests covering status, set/list (zero-knowledge), and delete.
- `system/cloud.rs`: 3 `oneshot` router tests covering status, desktop auth start, and logout.
- Verification: `node scripts/local-ci.mjs core` → exit 0.

## Done criteria

- [ ] All 4 modules (`browser_sync.rs`, `secret_sync.rs`, `secrets.rs`, `system/cloud.rs`) have passing `#[tokio::test]` tests.
- [ ] No test makes real network calls or touches `~/.operon/`.
- [ ] `node scripts/local-ci.mjs core` exits 0.
- [ ] `plans/README.md` status row updated to `DONE`.

## STOP conditions

Stop and report back (do not improvise) if:
- Any excerpt in "Current state" does not match the live file.
- `SecretClient` or `secrets.rs` cannot accept a test `data_dir` without mutating process-wide `HOME`/`USERPROFILE` env vars in parallel tests (if so, add a small `pub(crate)` helper taking `data_dir: &Path` rather than mutating global env vars).
- `node scripts/local-ci.mjs core` fails twice after a reasonable fix attempt.

## Maintenance notes

- These characterization tests are the safety net required before consolidating the duplicated `/rest/v1/rpc/` `reqwest` calls across `commands/browser/cloud.rs`, `browsers/crud.rs`, `secret_sync.rs`, and `cloud_reporter.rs`.
- Never log or assert literal secret values in stdout; use synthetic test strings like `"test-secret-value-not-real"`.
