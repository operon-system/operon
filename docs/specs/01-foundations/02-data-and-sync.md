---
id: SPEC-0102
title: Local SQLite, Cloud RPCs & Secret Store
status: implemented
updated: 2026-12-02
depends_on: []
---

# SPEC-0102: Local SQLite, Cloud RPCs & Secret Store

## Goal
Enforce clear ownership between device-local SQLite (`rusqlite`), Cloud Postgres (`supabase/migrations/`), `public.*` RPCs, and encrypted `secret` stores.

## Contracts
- Local SQLite (`~/.operon/data/operon.sqlite`): `crates/cli` is the sole owner of `~/.operon/data/operon.sqlite` through `OperonDbPool` (1 writer and 4 read-only Write-Ahead Logging (WAL) connections on `spawn_blocking`, `synchronous = NORMAL`, `busy_timeout = 5000`, `foreign_keys = ON`, see [`SPEC-0103`](../01-foundations/03-daemon-gateway.md)). `console` reads and writes local state only through `daemon` (`127.0.0.1:8765`).
- Cloud Postgres (`supabase/migrations/`, local API `:55321`):
  - `20261101000001_identity.sql`: `public` RBAC, `workspaces`, invitations, audit logs, JWT claims hook, RLS.
  - `20261101000002_operon.sql`: private `operon` schema (`devices`, `browser_profiles` with Trash/lock/startup URLs, `active_sessions`, `workflows`, `jobs`, `execution_logs`, `proxies`, `releases`, `fingerprint_templates`, `assets`), `browser-profiles` Storage bucket RLS, and `list_browsers` / `acquire_browser` / `force_unlock_browser` / Trash RPCs ([SPEC-0301](../03-core-product/01-browsers.md)).
  - `20261101000003_secrets.sql`: private `secrets` schema (`workspace_keys`, `credentials`, `devices`).
- Public RPCs only (`CONSTRAINTS.md` D1): Clients never query `operon.*` or `secrets.*` directly. User calls use `SECURITY INVOKER` and RLS. Device calls (`enroll_device`, `heartbeat`, `report_browser_inventory`, `*_browser*`, `secret_*`) authenticate via SHA-256 `device_token_hash`. Cloud `workflow` and `job` execution remains out of scope until a dedicated execution spec defines it.
- Client-side encrypted secrets: Vault Key Encryption Key (KEK, `operon_secrets_kek`) wraps one Data Encryption Key (DEK) per `workspace`. Each `device` encrypts and decrypts the DEK with `~/.operon/system/.device_key` (X25519). Local fallback secrets are stored at `~/.operon/system/secrets.json` (AES-256-GCM via `.secret_key` or `SECRET_KEY`).

## Verification
- `node scripts/local-ci.mjs all` (runtime `supabase db reset` pending Docker check)
