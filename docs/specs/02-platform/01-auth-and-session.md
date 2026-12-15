---
id: SPEC-0201
title: Local Operator Auth & Loopback Session Boundary
status: implemented
updated: 2026-12-10
depends_on: [SPEC-0102, SPEC-0103]
---

# SPEC-0201: Local Operator Auth & Loopback Session Boundary

## 1. Purpose

Keep CLI, Web Console, Desktop, and editor tools authenticated against the local `gateway` (`:8765`) for one local operator without cloud accounts, user tables, or remote sign-in flows.

## 2. Scope

- **In-Scope:**
  - Single local operator identity (`local_operator`) inside `host shell`.
  - Per-boot `gateway token` enforcement on loopback and verification of local personal access tokens (`opn_tok_*`).
  - Automatic token reload on local dev/Desktop clients and local token prompt fallback on standalone Web Console.
- **Out-of-Scope:**
  - Remote sign-in, OAuth callbacks, password accounts, or multi-user RBAC management.
  - Access token CRUD screens and secret storage management (covered by `SPEC-0204`).

## 3. Business Rules

- **BR-1 (100% Local Operator Model):** Operon serves one operator on the local machine. Navigation never exposes cloud user lists, multi-tenant role editors, or remote login screens.
- **BR-2 (Loopback Bearer Enforcement):** Every protected `gateway` endpoint requires a valid `gateway token` or active `opn_tok_*` key (`401 Unauthorized` otherwise).
- **BR-3 (Local Token Rotation & Permissions):** Session tokens live under `~/.operon/gateway/` with restrictive OS file permissions, rotate across gateway restarts, and clear on clean foreground exit.

## 4. Acceptance Scenarios

- **Console Token Recovery:** Given a restarted `gateway` with a rotated `gateway.token`, when an open Desktop or local dev Console receives `401`, then it reloads the token automatically and resumes without a remote login prompt (standalone Web Console prompts only for the local token).

## 5. Technical Anchors

- **Auth Guard & Token Store:** `crates/cli/src/core/`, `crates/cli/src/api/`.
- **Console Kernel Auth:** `console/apps/workbench/src/kernel/`, `console/apps/system/`.
- **Verification:** `node scripts/local-ci.mjs core && node scripts/local-ci.mjs console`.
