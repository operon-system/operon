---
id: SPEC-0202
title: Workspace Isolation & Context Switching
status: implemented
updated: 2026-12-08
depends_on: [SPEC-0102, SPEC-0103, SPEC-0201]
---

# SPEC-0202: Workspace Isolation & Context Switching

## 1. Purpose

Let operators split `browser profiles`, `proxy pool` entries, and `tasks` into clean project or client boundaries on the same machine while sharing global drivers and safety rules.

## 2. Scope

- **In-Scope:**
  - Workspace list, creation, rename, status updates, switching, and safe deletion across UI, API, and `opn workspace` CLI.
  - Seeded, locked default `Local Workspace` (`slug: "local"`).
  - Live synchronization across `host shell` (`WorkspaceSelector`), micro-apps, and AI Chat tools via `SSE workspace_switched`.
- **Out-of-Scope:**
  - Workspace quotas, billing tiers, cloud workspace syncing, or multi-user invites.

## 3. Business Rules

- **BR-1 (Scoped vs Machine-Global Data):** Switching the active `workspace` filters `browser profiles`, Trash, `proxy pool`, `tasks`, and per-workspace defaults. Machine-global modules (`browser drivers`, `secrets`, `browser settings`, `actions`, background `browser sessions`) stay shared and unaffected.
- **BR-2 (Default Workspace Hard Lock):** The seeded default `workspace` cannot be deleted (`409 Conflict`), archived, disabled, or renamed (`slug` stays locked).
- **BR-3 (Safe Workspace Deletion):** Deleting a non-default workspace requires typing its exact `slug` (or `--yes` in CLI), rejects deletion of the final remaining workspace or any workspace owning active `browser session` processes (`409 Conflict`), and deletes owned profiles, proxies, tasks, logs, and disk folders together.
- **BR-4 (Fail-Fast Switching):** When the local `daemon` is unreachable, Console holds zero fake fallback workspace IDs and blocks workspace edits.

## 4. Acceptance Scenarios

- **Non-Disruptive Switch:** With a `browser session` running in Workspace A, switching to Workspace B reloads `/browsers` and `/tasks` for Workspace B without closing Workspace A's open browser window.
- **Default Lock Check:** Attempting to delete or rename the default `Local Workspace` returns `409 Conflict`.

## 5. Technical Anchors

- **Backend & CLI:** `crates/cli/src/infrastructure/db/workspaces.rs`, `crates/cli/src/api/handlers/system/workspace.rs`, `crates/cli/src/commands/workspace.rs`.
- **Console UI:** `console/apps/shell/src/store/workspace.ts`, `console/apps/workspaces/`.
- **Verification:** `node scripts/local-ci.mjs core && node scripts/local-ci.mjs console`.
