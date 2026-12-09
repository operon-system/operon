---
id: SPEC-0201
title: Local Operator Auth & Loopback Session Boundary
status: implemented
updated: 2026-12-09
depends_on: [SPEC-0102, SPEC-0103]
---

# SPEC-0201: Local Operator Auth & Loopback Session Boundary

## 1. Purpose

Keep CLI, Web Console, Desktop, and editor tools authenticated safely against the local `daemon` (`:8765`) for one local operator without cloud accounts, user tables, or remote sign-in flows.

## 2. Scope

- **In-Scope:**
  - Single local operator identity (`local_operator`) inside `host shell`.
  - Per-boot `daemon token` protecting all local daemon endpoints on loopback.
  - Personal local access tokens (`opn_tok_*`) issued via Access Tokens (`SPEC-0204`) for local scripts and tools.
  - Public liveness health check (`GET /api/v1/health`).
- **Out-of-Scope:**
  - Remote sign-in, OAuth callbacks, password accounts, or session sync servers.
  - Multi-user account management, RBAC role editors, or cloud audit logs inside `@operon/system`.

## 3. Business Rules

- **BR-1 (100% Local Operator Model):** Operon serves one operator on the local machine. UI navigation never exposes cloud user lists, multi-tenant role editors, or remote login screens.
- **BR-2 (Loopback Bearer Enforcement):** Every protected `daemon` endpoint requires a valid `daemon token` or active local access token (`opn_tok_*`). Unauthenticated local calls receive `401 Unauthorized`.
- **BR-3 (Local Token Storage & Rotation):** Session tokens live under `~/.operon/daemon/` with restrictive OS file permissions and rotate across daemon restarts (cleared when a foreground daemon exits).

## 4. Acceptance Scenarios

- **Unauthorized Call Rejected:** Sending a request without bearer auth to `/api/v1/browsers` returns `401`, while `/api/v1/health` still responds `200`.
- **Console Token Recovery:** When `daemon` restarts and rotates `daemon.token`, Desktop and local dev Console reload the token automatically on `401`, while standalone Web Console prompts only for the local token without any remote sign-in option.

## 5. Technical Anchors

- **Auth Guard & Token Store:** `crates/cli/src/core/`, `crates/cli/src/api/`.
- **Console Kernel Auth:** `console/apps/shell/src/kernel/`, `console/apps/system/`.
- **Verification:** `node scripts/local-ci.mjs core && node scripts/local-ci.mjs console`.
