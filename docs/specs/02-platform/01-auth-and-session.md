---
id: SPEC-0201
title: Auth, Session & Permission Boundary
status: draft
created: 2026-11-20
updated: 2026-12-02
depends_on: [SPEC-0102, SPEC-0103]
---

# SPEC-0201: Auth, Session & Permission Boundary

## Goal
Define how Supabase user identity, JSON Web Tokens (JWTs), Cloud Row-Level Security (RLS), and local `daemon` (`:8765`) authentication sync across CLI, Web Console, and Desktop app.

## Implemented
- Host UI and Supabase Auth: `apps/shell` authenticates users via Supabase GoTrue (`/auth/*` in [`core.ts`](../../../console/apps/shell/src/router/routes/core.ts)) and exposes reactive session state through `useKernel().auth`.
- Cloud RLS: Supabase migrations enforce `workspace_id` membership via JWT claims and RLS policies (`SPEC-0102`).
- Local `daemon` bearer auth ([`SPEC-0103`](../01-foundations/03-daemon-gateway.md)): `/api/v1/*` and `/api/v1/events` on `127.0.0.1:8765` require the per-boot `daemon.token` (`Authorization: Bearer` or `?token=` on `GET /events`). `OPTIONS`, `GET /api/v1/health`, and `GET /api/v1/auth/callback` stay open for health probes and OAuth returns ([`middleware.rs`](../../../crates/cli/src/api/middleware.rs)). `POST /api/v1/auth/callback` is not exempted and requires `Authorization: Bearer <daemon_token>` when enabled.
- Desktop Loopback Pairing:
  1. CLI or Desktop app requests an auth URL from `POST /api/v1/system/cloud/auth/start` ([`cloud.rs`](../../../crates/cli/src/api/handlers/system/cloud.rs#L265-L302)), which creates a 10-minute Cross-Site Request Forgery (CSRF) one-time token.
  2. Web Console opens `/auth/desktop` ([`desktop-bridge.vue`](../../../console/apps/shell/src/views/_core/authentication/desktop-bridge.vue)) and posts the user token back to `POST /api/v1/auth/callback` on `127.0.0.1:8765` (with `GET` redirect support).
  3. `daemon` validates the token against Supabase Auth, saves credentials in `~/.operon/system/.identity.json`, and emits `auth_state_changed` over `/api/v1/events`.
- CLI Direct Sign-In and Sign-Out: `opn auth login|logout|whoami` and `/api/v1/system/cloud/{login,logout,status}` share the same `.identity.json` store.

## Planned (`draft`)
- Offline Session Cache: A signed local cache stores the last valid user and `workspace` claims. The UI and `daemon` work offline and validate claims again on reconnect.
- Cross-Surface Revocation: Immediate token invalidation broadcast across CLI, Desktop app, and `daemon` on sign-out or membership removal (`CONSTRAINTS.md` Z2).
