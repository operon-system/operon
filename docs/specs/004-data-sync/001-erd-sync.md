---
id: DATA-SYNC-001
title: Local SQLite, Cloud RPCs & Secret Store
status: implemented
updated: 2026-12-02
depends_on: [AUTH-001, WORKSPACE-001, DAEMON-001]
---

# DATA-SYNC-001: Local SQLite, Cloud RPCs & Secret Store

## Goal
Enforce clear ownership between device-local SQLite (`rusqlite`), Cloud Postgres (`supabase/migrations/`), `public.*` RPCs, and encrypted `secret` stores.

## Contracts
- **Local SQLite (`~/.operon/data/operon.sqlite`):** Owned only by `crates/cli` ([ADR-0004](../../adr/0004-dual-local-db-boundary.md)) via `OperonDbPool` (1 writer + 4 read-only WAL connections on `spawn_blocking`, `synchronous = NORMAL`, `busy_timeout = 5000`, `foreign_keys = ON`, see [`DAEMON-001`](../005-cli/002-daemon-gateway.md)); `console` talks to local state only through `daemon` (`127.0.0.1:8765`).
- **Cloud Postgres (`supabase/migrations/`, local API `:55321`):**
  - `20261101000001_identity.sql`: `public` RBAC, `workspaces`, invitations, audit logs, JWT claims hook, RLS.
  - `20261101000002_operon.sql`: private `operon` schema (`devices`, `browser_profiles` with Trash/lock/startup URLs, `active_sessions`, `workflows`, `jobs`, `execution_logs`, `proxies`, `releases`, `fingerprint_templates`, `assets`), `browser-profiles` Storage bucket RLS, and `list_browsers` / `acquire_browser` / `force_unlock_browser` / Trash RPCs ([BROWSERS-001](../006-browsers/001-browsers.md)).
  - `20261101000003_secrets.sql`: private `secrets` schema (`workspace_keys`, `credentials`, `devices`).
- **Public RPCs only (`CONSTRAINTS.md` D1):** Clients never query `operon.*` or `secrets.*` directly. User calls use `SECURITY INVOKER` + RLS; device calls (`enroll_device`, `heartbeat`, `report_browser_inventory`, `*_browser*`, `secret_*`) authenticate via SHA-256 `device_token_hash`. Cloud workflow/job execution is deferred and out of scope until a dedicated execution spec is defined.
- **Client-side encrypted secrets:** Vault KEK (`operon_secrets_kek`) wraps one DEK per `workspace`; each `device` encrypts and decrypts DEK with `~/.operon/system/.device_key` (X25519). Local fallback secrets live at `~/.operon/system/secrets.json` (AES-256-GCM via `.secret_key` / `SECRET_KEY`).

## Verification
- `node scripts/local-ci.mjs all` (runtime `supabase db reset` pending Docker check)
