---
id: SPEC-0103
title: Daemon HTTP Gateway, SQLite WAL Pool & Loopback Auth
status: implemented
updated: 2026-12-02
depends_on: [SPEC-0102]
---

# SPEC-0103: Daemon HTTP Gateway, SQLite WAL Pool & Loopback Auth

## Goal

Keep the local `:8765` `daemon` fast under parallel reads/writes and block unauthenticated local calls to protected APIs.

## Contracts

- **Gateway & OpenAPI SSOT:** [`routes.rs`](../../../crates/cli/src/api/routes.rs) serves `/api/v1/*`, `/api/v1/events` (SSE), and exports the schema to [`openapi.json`](../../../crates/cli/openapi.json). Browser handlers live in [`browsers/`](../../../crates/cli/src/api/handlers/browsers/mod.rs) (`types`, `crud`, `session`, `extras`, `tests`).
- **SQLite WAL pool (`OperonDbPool`):** [`db/mod.rs`](../../../crates/cli/src/infrastructure/db/mod.rs) wraps 1 writer + 4 read-only connections on `tokio::task::spawn_blocking` using `journal_mode = WAL`, `synchronous = NORMAL`, `busy_timeout = 5000`, and `foreign_keys = ON` ([`schema.rs`](../../../crates/cli/src/infrastructure/db/schema.rs)). In-memory test pools share the writer connection.
- **Loopback bearer token (`daemon.token`):**
  - On start, [`daemon_auth.rs`](../../../crates/cli/src/core/daemon_auth.rs) reads `OPERON_DAEMON_TOKEN` or creates a 256-bit hex token, writes `<DATA_DIR>/daemon/daemon.token` (`0600` on Unix), and [`supervisor.rs`](../../../crates/cli/src/commands/daemon/supervisor.rs) deletes it on shutdown.
  - When set, [`middleware.rs`](../../../crates/cli/src/api/middleware.rs) makes sure that `Authorization: Bearer <token>` matches either the loopback `daemon.token` or an active, unrevoked, unexpired SHA-256 hashed row (`opn_tok_*`) in SQLite `access_tokens` (`/api/v1/access-tokens*`), and returns `401` otherwise.
  - **Public routes:** `OPTIONS`, `GET /api/v1/health` (`CONSTRAINTS.md` P1), and `GET /api/v1/auth/callback` (OAuth loopback return).
  - **Local readers:** `opn` CLI (`read_local_daemon_token()`), Desktop app Tauri `get_daemon_token` ([`lib.rs`](../../../console/apps/shell/src-tauri/src/lib.rs)), Vite dev `/__operon/daemon-token` for loopback hosts only ([`vite.config.ts`](../../../console/apps/shell/vite.config.ts)), and VS Code extension (`SPEC-0403`).

## Verification

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --lib --tests -- -D warnings`
- `cargo test --workspace --lib`
