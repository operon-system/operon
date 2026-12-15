---
id: SPEC-0202
title: Workspace Isolation & Context Switching
status: implemented
updated: 2026-12-10
depends_on: [SPEC-0102, SPEC-0103, SPEC-0201]
---

# SPEC-0202: Workspace Isolation & Context Switching

## 1. Purpose

Let operators organize `browser profiles`, `proxy pool` entries, and `tasks` into separate local project boundaries while sharing machine-global drivers and safety rules.

## 2. Scope

- **In-Scope:**
  - Workspace listing, creation, rename, status updates, switching, and cascade deletion across UI, API, and CLI.
  - Seeded, locked default `Local Workspace` (`slug: "local"`).
  - Live workspace context broadcast across `host shell`, micro-apps, and AI Chat tools.
- **Out-of-Scope:**
  - Workspace quotas, billing tiers, cloud workspace syncing, or multi-user invites.

## 3. Business Rules

- **BR-1 (Scoped vs Machine-Global Data):** Switching the active `workspace` filters `browser profiles`, Trash, `proxy pool`, `tasks`, and per-workspace defaults. Machine-global modules (`browser drivers`, `secrets`, `browser settings`, `actions`, background `browser sessions`) remain shared across workspaces.
- **BR-2 (Default Workspace Hard Lock):** The seeded default `workspace` cannot be deleted (`409 Conflict`), archived, disabled, or renamed (`slug` stays locked).
- **BR-3 (Safe Workspace Deletion):** Deleting a non-default workspace requires typing its exact `slug` (or `--yes` in CLI), rejects deleting the final remaining workspace (`400 Bad Request`) or any workspace owning running `browser sessions` (`409 Conflict`), and cascades owned profiles, proxies, tasks, logs, and profile folders.
- **BR-4 (Fail-Fast Switching):** When the local `gateway` is unreachable, Console holds zero fallback workspace IDs and blocks workspace writes.

## 4. Acceptance Scenarios

- **Non-Disruptive Switch:** Given a `browser session` running in Workspace A, when the user switches to Workspace B, then `/browsers` and `/tasks` reload for Workspace B while Workspace A's browser window stays open.
- **Default Lock Check:** Given the default `Local Workspace`, when a client requests rename or delete, then the API returns `409 Conflict`.

## 5. Technical Anchors

- **Backend & CLI:** `crates/cli/src/infrastructure/db/`, `crates/cli/src/api/handlers/system/`, `crates/cli/src/commands/workspace.rs`.
- **Console UI:** `console/apps/workbench/src/store/`, `console/apps/workspaces/`.
- **Verification:** `node scripts/local-ci.mjs core && node scripts/local-ci.mjs console`.
