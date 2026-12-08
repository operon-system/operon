---
id: SPEC-0201
title: Local Operator Auth & Loopback Session Boundary
status: implemented
updated: 2026-12-08
depends_on: [SPEC-0102, SPEC-0103]
---

# SPEC-0201: Local Operator Auth & Loopback Session Boundary

## 1. Purpose

Keep CLI, Web Console, Desktop, and editor tools authenticated safely against the local `daemon` (`:8765`) for one local operator without cloud accounts, user tables, or remote sign-in flows.

## 2. Scope

- **In-Scope:**
  - Single local operator identity (`local_operator`) inside `host shell`.
  - Per-boot `daemon token` protecting all `/api/v1/*` routes on loopback.
  - Personal local API keys (`opn_tok_*`) issued via Access Tokens (`SPEC-0204`) for local scripts and tools.
  - Public `GET /api/v1/health` liveness check (`CONSTRAINTS.md` P1).
- **Out-of-Scope:**
  - Remote sign-in, OAuth callbacks, password accounts, or session sync servers.
  - Multi-user account management, RBAC role editors, or cloud audit logs inside `@operon/system`.

## 3. Business Rules

- **BR-1 (100% Local Operator Model):** Operon serves one operator on the local machine. UI navigation must not expose cloud user lists, multi-tenant role editors, or remote login screens.
- **BR-2 (Loopback Bearer Enforcement):** Every protected `daemon` endpoint requires a valid `daemon token` or active local access token (`opn_tok_*`). Unauthenticated local calls receive `401 Unauthorized`.
- **BR-3 (Zero Plaintext Secrets or Fake Cloud Shims):** Session tokens live under `~/.operon/daemon/` with restrictive OS file permissions and are removed on graceful `daemon` stop.

## 4. Acceptance Scenarios

- **Unauthorized Call Rejected:** Sending a request without `Authorization: Bearer` to `/api/v1/browsers` returns `401`, while `/api/v1/health` still responds `200`.
- **Console Auto-Retry:** When `daemon` restarts and rotates `daemon.token`, the Web Console reloads the local token automatically on `401` and continues working without prompting for a cloud login.

## 5. Technical Anchors

- **Auth Guard & Token Store:** `crates/cli/src/core/daemon_auth.rs`, `crates/cli/src/api/middleware.rs`.
- **Console Kernel Auth:** `console/apps/shell/src/kernel/daemon-token.ts`, `console/apps/system/`.
- **Verification:** `node scripts/local-ci.mjs core && node scripts/local-ci.mjs console`.
