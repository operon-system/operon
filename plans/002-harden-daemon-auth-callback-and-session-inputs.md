# Plan 002: Harden `/api/v1/auth/callback` CSRF state, session launch inputs, and remote extension hash checks

> **Executor instructions**: Follow this plan step by step. Run every
> verification command and confirm the expected result before moving to
> the next step. If anything in the "STOP conditions" section occurs, stop and
> report — do not improvise. When done, update the status row for this plan
> in `plans/README.md` — unless a reviewer dispatched you and told you they
> maintain the index.
>
> **Drift check (run first)**:
> `git diff --stat 7c7a3dd8..HEAD -- crates/cli/src/api/handlers/system/cloud.rs crates/cli/src/api/handlers/browsers/session.rs crates/browser/src/extension/remote.rs`
> If any in-scope file changed since this plan was written, compare the
> "Current state" excerpts against the live code before proceeding; on a
> mismatch, treat it as a STOP condition.

## Status

- **Priority**: P1
- **Effort**: S
- **Risk**: LOW
- **Depends on**: none
- **Category**: security
- **Planned at**: commit `7c7a3dd8`, 2026-12-03

## Why this matters

Three independent S-effort security gaps exist in the Rust gateway and browser crate:
1. `GET /api/v1/auth/callback` is exempt from `require_gateway_auth` and accepts requests with `state: None` (or mutex lock failure), allowing any external page to overwrite the local `~/.operon/system/.identity.json` credential store.
2. `POST /api/v1/browsers/{id}/session` appends `req.args`, `req.proxy`, `req.startup_urls`, and `req.start_url` without `sanitize_startup_flags` / `validate_proxy_uri` and silently ignores invalid JSON (`unwrap_or_default()`), bypassing profile-creation guardrails.
3. `install_remote_extension` downloads remote Scoop extension archives and calls `ZipArchive::extract` without verifying `manifest.hash` (SHA-256).

## Current state

- `crates/cli/src/api/handlers/system/cloud.rs:304-326`:
  ```rust
  async fn process_desktop_auth_payload(
      state: &crate::AppState,
      params: &DesktopAuthCallbackParams,
  ) -> Result<(Option<String>, Option<String>), (StatusCode, String)> {
      // 1. Validate CSRF state nonce if provided
      let is_valid_state = if let Some(ref st) = params.state {
          if let Ok(mut map) = PENDING_AUTH_NONCES.lock() {
              let now = Instant::now();
              map.retain(|_, created_at| now.duration_since(*created_at) < Duration::from_secs(600));
              map.remove(st).is_some()
          } else {
              true
          }
      } else {
          true
      };
  ```
- `crates/cli/src/api/handlers/browsers/session.rs:76-80` — `serde_json::from_slice(&body).unwrap_or_default()` silently ignores malformed JSON.
- `crates/cli/src/api/handlers/browsers/session.rs:264-310` — appends `req.proxy`, `req.args`, `req.startup_urls`, and `req.start_url` directly to `custom_args`. Existing validators `sanitize_startup_flags` and `validate_proxy_uri` live in `crates/cli/src/core/browser/profile_config.rs` (used by `browsers/crud.rs`).
- `crates/browser/src/extension/remote.rs:18-20,205-225` — `RemoteExtensionManifest` has `pub hash: Option<String>`, but `install_remote_extension` writes `bytes` to `temp_zip` and extracts without verifying SHA-256 against `manifest.hash`.

## Commands you will need

| Purpose | Command | Expected on success |
|---|---|---|
| Rust quick check | `cargo check --workspace --all-targets` | exit 0 |
| Rust local CI | `node scripts/local-ci.mjs core` | exit 0 (fmt, clippy, tests pass) |

## Scope

**In scope** (the only files you should modify):
- `crates/cli/src/api/handlers/system/cloud.rs`
- `crates/cli/src/api/handlers/browsers/session.rs`
- `crates/browser/src/extension/remote.rs`
- `crates/cli/src/api/routes.rs` (only if adding router-level `oneshot` tests for `/api/v1/auth/callback` or `/api/v1/browsers/{id}/session`)

**Out of scope** (do NOT touch):
- `crates/cli/src/api/middleware.rs` — `GET /auth/callback` must remain reachable by the browser OAuth redirect, protected by the required CSRF `state` nonce.
- `crates/cli/src/core/browser/profile_config.rs` — reuse existing `sanitize_startup_flags` and `validate_proxy_uri`; do not weaken them.

## Git workflow

- Branch: `advisor/002-harden-gateway-auth-callback-and-session-inputs`
- Commit message style: `fix(security): enforce auth callback CSRF state, session arg validation, and extension SHA-256`
- Do NOT push unless instructed.

## Steps

### Step 1: Fail closed on missing/invalid CSRF `state` in `cloud.rs`
In `crates/cli/src/api/handlers/system/cloud.rs:308-326`:
- Change `is_valid_state` so `None` `params.state` (or empty/whitespace-only `st`) evaluates to `false`, and a poisoned `PENDING_AUTH_NONCES.lock()` evaluates to `false` (fail closed).
- Keep returning `(StatusCode::BAD_REQUEST, "CSRF state nonce is invalid or expired".to_string())`.

**Verify**: `cargo check --workspace --all-targets` → exit 0.

### Step 2: Validate JSON, `args`, `proxy`, and `startUrl`/`startupUrls` in `session.rs`
In `crates/cli/src/api/handlers/browsers/session.rs`:
- When `!body.is_empty()`, parse `body` with `serde_json::from_slice::<StartBrowserRequest>(&body).map_err(|e| ApiError::BadRequest(format!("Invalid JSON payload: {e}")))?` instead of `unwrap_or_default()`.
- Validate `req.proxy` (if `Some` and non-empty) with `validate_proxy_uri`.
- Filter/sanitize `req.args` with `sanitize_startup_flags` (matching `browsers/crud.rs`).
- Reject any `start_url` or `startup_urls` entry that starts with `-` (flag injection) or fails URL scheme validation (`http://`, `https://`, `about:`), returning `ApiError::BadRequest`.

**Verify**: `cargo check --workspace --all-targets` → exit 0.

### Step 3: Verify SHA-256 `manifest.hash` in `remote.rs`
In `crates/browser/src/extension/remote.rs`:
- Add a helper `verify_sha256_hash(bytes: &[u8], expected_hash: Option<&str>) -> Result<()>`:
  - Require `expected_hash` to be `Some` and non-empty (return `Err` if missing).
  - Strip optional `"sha256:"` prefix (case-insensitive) and compare lowercase hex `sha2::Sha256::digest(bytes)` against the expected hex string.
  - Return `Err(anyhow!("Extension hash mismatch..."))` on mismatch before writing or extracting `temp_zip`.
- Call `verify_sha256_hash(&bytes, manifest.hash.as_deref())?` right after `let bytes = response.bytes().await?;` (line 205).

**Verify**: `cargo check --workspace --all-targets` → exit 0.

### Step 4: Add unit and router tests
- In `crates/cli/src/api/handlers/system/cloud.rs` (or `routes.rs`): add `#[tokio::test]` verifying `GET /api/v1/auth/callback?token=dummy` (without `state`) and `GET /api/v1/auth/callback?token=dummy&state=unknown` both return `400 Bad Request`.
- In `crates/cli/src/api/handlers/browsers/session.rs`: add unit tests verifying malformed JSON returns `400`, `--no-sandbox` in `args` is stripped/rejected, and `start_url` starting with `--` returns `400`.
- In `crates/browser/src/extension/remote.rs`: add unit tests for `verify_sha256_hash` (valid hash, `sha256:` prefixed hash, mismatch, missing hash).

**Verify**: `node scripts/local-ci.mjs core` → exit 0, all tests pass.

## Test plan

- Router test for `/api/v1/auth/callback` missing/invalid `state`.
- Unit/handler tests for `session.rs` input validation (`args`, `proxy`, `start_url`, invalid JSON).
- Unit tests for `verify_sha256_hash` in `crates/browser/src/extension/remote.rs`.
- Verification: `node scripts/local-ci.mjs core` → exit 0.

## Done criteria

- [ ] `GET /api/v1/auth/callback` rejects missing `state` and lock failure with `400 Bad Request`.
- [ ] `POST /api/v1/browsers/{id}/session` rejects invalid JSON and flag-like `startUrl`/`startupUrls`, and applies `sanitize_startup_flags` + `validate_proxy_uri`.
- [ ] `install_remote_extension` verifies SHA-256 `manifest.hash` before unpacking.
- [ ] `node scripts/local-ci.mjs core` exits 0.
- [ ] `plans/README.md` status row updated to `DONE`.

## STOP conditions

Stop and report back (do not improvise) if:
- Any excerpt in "Current state" does not match the live file.
- `sha2` crate is not already a dependency of `crates/browser` (check `crates/browser/Cargo.toml` first; if absent, stop and report before adding dependencies).
- Existing `e2e/` or unit tests fail because a legitimate caller sends `/auth/callback` without `state`.

## Maintenance notes

- If remote extension manifests in the catalog ever omit `hash`, `verify_sha256_hash` will intentionally fail closed; update the catalog manifest with its SHA-256 rather than relaxing the check.
