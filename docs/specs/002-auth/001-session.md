---
id: AUTH-001
title: Auth, Session & Permission Boundary
status: draft
created: 2026-11-20
updated: 2026-12-02
depends_on: [KERNEL-001, DAEMON-001]
---

# AUTH-001: Auth, Session & Permission Boundary

## Goal
Define how Supabase user identity, JWTs, Cloud RLS, and local `daemon` (`:8765`) authentication sync across CLI, Web Console, and Desktop app.

## Implemented
- **Host UI ↔ Supabase Auth:** `apps/shell` authenticates users via Supabase GoTrue (`/auth/*` in [`core.ts`](../../../console/apps/shell/src/router/routes/core.ts)) and exposes reactive session state through `useKernel().auth`.
- **Cloud RLS:** Supabase migrations enforce `workspace_id` membership via JWT claims and RLS policies (`DATA-SYNC-001`).
- **Local `daemon` bearer auth ([`DAEMON-001`](../005-cli/002-daemon-gateway.md)):** `/api/v1/*` and `/api/v1/events` on `127.0.0.1:8765` require the per-boot `daemon.token` (`Authorization: Bearer` or `?token=` on `GET /events`), while leaving `OPTIONS`, `GET /api/v1/health`, and `GET /api/v1/auth/callback` open for probes and OAuth returns ([`middleware.rs`](../../../crates/cli/src/api/middleware.rs)).
- **Desktop Loopback Pairing:**
  1. CLI or Desktop app requests an auth URL from `POST /api/v1/system/cloud/auth/start` ([`cloud.rs`](../../../crates/cli/src/api/handlers/system/cloud.rs#L265-L302)), which generates a 10-minute CSRF nonce.
  2. Web Console opens `/auth/desktop` ([`desktop-bridge.vue`](../../../console/apps/shell/src/views/_core/authentication/desktop-bridge.vue)) and posts the user token back to `POST /api/v1/auth/callback` on `127.0.0.1:8765` (with `GET` redirect support).
  3. `daemon` validates the token against Supabase Auth, saves credentials in `~/.operon/system/.identity.json`, and emits `auth_state_changed` over `/api/v1/events`.
- **CLI Direct Login / Logout:** `opn auth login|logout|whoami` and `/api/v1/system/cloud/{login,logout,status}` share the same `.identity.json` store.

## Planned (`draft`)
- **Offline Session Cache:** Signed local cache of last valid user and `workspace` claims so UI and `daemon` still work offline and recheck on reconnect.
- **Cross-Surface Revocation:** Immediate token invalidation broadcast across CLI, Desktop app, and `daemon` on logout or membership removal (`CONSTRAINTS.md` Z2).
