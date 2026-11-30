---
id: AUTH-001
title: Auth, Session & Permission Boundary
status: draft
created: 2026-11-20
updated: 2026-11-30
depends_on: [KERNEL-001]
---

# AUTH-001: Auth, Session & Permission Boundary

## Goal
Define how Supabase user identity, JWTs, Cloud RLS, and local `daemon` (`:8765`) authentication synchronize across CLI, Web Console, and Desktop.

## Implemented
- **Host UI ↔ Supabase Auth:** `apps/shell` authenticates users via Supabase GoTrue (`/auth/*` in [`core.ts`](../../../console/apps/shell/src/router/routes/core.ts)) and exposes reactive session state through `useKernel().auth`.
- **Cloud RLS:** Supabase migrations enforce `workspace_id` membership via JWT claims and RLS policies (`DATA-SYNC-001`).
- **Desktop Loopback Pairing:**
  1. Client/CLI requests an auth URL from `POST /api/v1/system/cloud/auth/start` ([`cloud.rs`](../../../crates/cli/src/api/handlers/system/cloud.rs#L265-L302)), which generates a 10-minute CSRF nonce.
  2. Host opens `/auth/desktop` ([`desktop-bridge.vue`](../../../console/apps/shell/src/views/_core/authentication/desktop-bridge.vue)) and posts the user token back to `POST /api/v1/auth/callback` on `127.0.0.1:8765` (with `GET` redirect support).
  3. Daemon validates the token against Supabase Auth, saves credentials in `~/.operon/system/.identity.json`, and emits `auth_state_changed` over `/api/v1/events`.
- **CLI Direct Login / Logout:** `opn auth login|logout|whoami` and `/api/v1/system/cloud/{login,logout,status}` share the same `.identity.json` store.

## Planned (`draft`)
- **Offline Session Cache:** Signed local cache of last valid user/workspace claims so UI + daemon degrade cleanly when offline and revalidate on reconnect.
- **Cross-Surface Revocation:** Immediate token invalidation/revocation broadcast across local CLI, Tauri Desktop, and daemon on logout or membership removal (`CONSTRAINTS.md` Z2).
