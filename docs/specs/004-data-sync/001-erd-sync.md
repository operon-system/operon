---
id: DATA-SYNC-001
title: Local SQLite, Supabase Cloud Perimeter & Vault Contract
status: implemented
created: 2026-11-20
updated: 2026-11-30
depends_on: [AUTH-001, WORKSPACE-001]
---

# DATA-SYNC-001: Local SQLite, Supabase Cloud Perimeter & Vault Contract

## Goal
Define strict ownership between local execution storage (`rusqlite`) and Supabase Cloud Postgres (`migrations/` + `public.*` RPC perimeter), plus Zero-Knowledge Vault secret encryption.

## 1. Storage Ownership & Entity Links

```mermaid
erDiagram
    WORKSPACES ||--o{ BROWSER_PROFILES : scopes
    WORKSPACES ||--o{ DEVICES : enrolls
    WORKSPACES ||--o{ WORKFLOWS : owns
    PROXIES ||--o{ BROWSER_PROFILES : routes
    WORKFLOWS ||--o{ JOBS : spawns
    BROWSER_PROFILES ||--o{ JOBS : runs_on
    DEVICES ||--o{ JOBS : claims
    JOBS ||--o{ EXECUTION_LOGS : records
```

- **Device-Local SQLite (`~/.operon/data/operon.sqlite`, owned solely by `crates/cli` `rusqlite`):**
  - Owns runtime tables `browsers`, `tasks` (`browser_id` FK → `browsers(id) ON DELETE SET NULL`), `jobs`, `logs` (`job_id` FK `ON DELETE CASCADE`), and `system_settings` ([ADR-0004](../../adr/0004-dual-local-db-boundary.md)).
  - `console` accesses local state strictly over Daemon HTTP/SSE (`:8765`), never directly via filesystem SQLite drivers.
- **Cloud Control Plane (`supabase/migrations/`, local API port `55321`):**
  - `20261101000001_identity.sql`: `public.profiles`, `workspaces`, `workspace_members`, `workspace_invitations`, `roles`, `permissions`, `role_permissions`, `member_roles`, `audit_logs`, `system_plugins`, `user_entitlements`, `custom_access_token_hook`, RBAC owner guards, and RLS.
  - `20261101000002_operon.sql`: isolated `operon` schema (`releases`, `fingerprint_templates`, `proxies`, `devices`, `browser_profiles`, `active_sessions`, `workflows`, `jobs`, `execution_logs`, `assets`) scoped by `workspace_id`.
  - `20261101000003_secrets.sql`: isolated `secrets` schema (`workspace_keys`, `credentials`, `devices`).

## 2. Public RPC Perimeter (`CONSTRAINTS.md` D1)
PostgREST exposes `public` only; domain mutations route through `public.*` RPCs:
- **Devices & Telemetry:** `enroll_device`, `heartbeat`, `report_browser_inventory` (`operon._verify_device` verifies SHA-256 `device_token_hash`).
- **Browser Pool:** `list_browsers`, `acquire_browser` (`FOR UPDATE` device lock), `release_browser`, `upsert_browser_profile`.
- **Workflows (`SECURITY INVOKER`, JWT + RLS):** `workflow_list`, `workflow_get`, `workflow_upsert`, `workflow_delete`.
- **Job Mesh (`FOR UPDATE OF j SKIP LOCKED`):** `automation_claim_jobs`, `automation_finish_job`, `automation_log_job_events`, `automation_renew_job_lease`.

## 3. Zero-Knowledge Vault (`secrets.*`)
- **Cloud Envelope:** Supabase Vault KEK (`operon_secrets_kek`) wraps each workspace DEK (`secrets.workspace_keys`); enrolled devices seal/unseal DEKs via X25519 (`public.secret_register_device`, `secret_deliver_dek`) and sync client-encrypted ciphertext via `secret_put`, `secret_list`, `secret_fetch`, `secret_rotate`.
- **Local Store (`crates/daemon/src/core/secrets.rs`):** Encrypts local credentials with AES-256-GCM at `~/.operon/system/secrets.json` (key in `~/.operon/system/.secret_key` / `SECRET_KEY`); device keypair lives at `~/.operon/system/.device_key`.
