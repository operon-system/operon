---
id: DATA-SYNC-001
title: Local SQLite, Cloud RPCs & Secret Store
status: implemented
created: 2026-11-20
updated: 2026-11-30
depends_on: [AUTH-001, WORKSPACE-001]
---

# DATA-SYNC-001: Local SQLite, Cloud RPCs & Secret Store

## Goal
Define clear data ownership between local SQLite (`rusqlite`), Cloud Postgres (`supabase/migrations/`), `public.*` RPCs, and `secret` storage.

## 1. Storage Ownership

```mermaid
erDiagram
    WORKSPACES ||--o{ BROWSER_PROFILES : owns
    WORKSPACES ||--o{ DEVICES : enrolls
    WORKSPACES ||--o{ WORKFLOWS : owns
    PROXIES ||--o{ BROWSER_PROFILES : routes
    WORKFLOWS ||--o{ JOBS : runs
    BROWSER_PROFILES ||--o{ JOBS : executes_on
    DEVICES ||--o{ JOBS : claims
    JOBS ||--o{ EXECUTION_LOGS : writes
```

- **Local SQLite (`~/.operon/data/operon.sqlite`, owned by `crates/cli`):**
  - Stores local `browsers`, `tasks` (`browser_id` → `browsers.id`), `jobs`, `logs`, and `system_settings` ([ADR-0004](../../adr/0004-dual-local-db-boundary.md)).
  - `console` reads and writes local data only via `daemon` HTTP/SSE (`:8765`).
- **Cloud Postgres (`supabase/migrations/`, local API port `55321`):**
  - `20261101000001_identity.sql`: `public.profiles`, `workspaces`, `workspace_members`, `workspace_invitations`, `roles`, `permissions`, `role_permissions`, `member_roles`, `audit_logs`, `system_plugins`, `user_entitlements`, JWT claims hook, and RLS.
  - `20261101000002_operon.sql`: private `operon` schema (`releases`, `fingerprint_templates`, `proxies`, `devices`, `browser_profiles`, `active_sessions`, `workflows`, `jobs`, `execution_logs`, `assets`) scoped by `workspace_id`.
  - `20261101000003_secrets.sql`: private `secrets` schema (`workspace_keys`, `credentials`, `devices`).

## 2. Public RPC Layer (`CONSTRAINTS.md` D1)
PostgREST exposes only `public`. All domain calls use `public.*` RPCs:
- **Devices:** `enroll_device`, `heartbeat`, `report_browser_inventory` (`operon._verify_device` checks SHA-256 `device_token_hash`).
- **Browser Pool:** `list_browsers`, `acquire_browser` (row lock with `FOR UPDATE`), `release_browser`, `upsert_browser_profile`.
- **Workflows (`SECURITY INVOKER` with user JWT + RLS):** `workflow_list`, `workflow_get`, `workflow_upsert`, `workflow_delete`.
- **Job Queue (`FOR UPDATE OF j SKIP LOCKED`):** `automation_claim_jobs`, `automation_finish_job`, `automation_log_job_events`, `automation_renew_job_lease`.

## 3. Secret Store (`secrets.*` & Local Store)
- **Cloud Secrets:** Supabase Vault KEK (`operon_secrets_kek`) wraps one DEK per `workspace` (`secrets.workspace_keys`). Each enrolled `device` seals/unseals the DEK with its X25519 key via `public.secret_register_device` and `secret_deliver_dek`, and syncs encrypted `secret` values via `secret_put`, `secret_list`, `secret_fetch`, `secret_rotate`.
- **Local Secrets (`crates/daemon/src/core/secrets.rs`):** Stores AES-256-GCM encrypted values at `~/.operon/system/secrets.json` (key at `~/.operon/system/.secret_key` or `SECRET_KEY`); the X25519 device key lives at `~/.operon/system/.device_key`.
