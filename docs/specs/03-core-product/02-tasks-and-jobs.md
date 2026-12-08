---
id: SPEC-0302
title: Tasks & Automation Scope
status: implemented
updated: 2026-12-08
depends_on: [SPEC-0102, SPEC-0202, SPEC-0203, SPEC-0301]
---

# SPEC-0302: Tasks & Automation Scope

## 1. Purpose

Give operators a workspace-scoped `task` board where work items can be tracked, organized, and linked to target `browser profiles` without leaking across workspaces.

## 2. Scope

- **In-Scope:**
  - Creating, listing, filtering, editing, bulk-updating, and deleting `tasks` in SQLite (`/api/v1/tasks*` and `/tasks/index`).
  - Linking each `task` optionally to one `browser profile` in the same `workspace` (`N:1`).
  - Live UI sync across views when tasks change (`SSE task_changed`).
  - Local SQLite storage schema for future `job` records and `job` execution logs (`ON DELETE SET NULL` for `browser_id` and `ON DELETE CASCADE` for `logs.job_id`).
- **Deferred (Not Active Yet):**
  - Automated `workflow` graph playback (`AutomaDriver`) and cron `schedule` runners wait for a dedicated future automation spec.
  - UI controls must not claim active scheduled playback while runners stay deferred.
- **Out-of-Scope:**
  - Remote task syncing, cloud job queues, or multi-user task assignment servers.

## 3. Business Rules

- **BR-1 (Same-Workspace Ownership):** A `task` and its linked `browser profile` must share the exact same `workspace`. Creating, editing, or bulk-linking across workspaces fails with `409 Conflict`.
- **BR-2 (Safe Unlink on Profile Purge or Move):** Purging a `browser profile` keeps associated `tasks` alive with `browser_id` reset to `NULL`. Moving a `browser profile` to a different `workspace` unlinks tasks in other workspaces automatically.
- **BR-3 (Honest Execution Boundary):** Users run `browser sessions` directly (`SPEC-0301`) or through external `cdp` clients (`wsUrl`). Operon does not silently fake automated `workflow` execution when automation playback is disabled.

## 4. Acceptance Scenarios

- **Valid Profile Link:** Given `Task A` and `Profile 1` in `Local Workspace`, linking them saves and displays the profile badge on the task row.
- **Cross-Workspace Block:** Attempting to link `Task A` in `Workspace 1` to `Profile 2` in `Workspace 2` fails immediately with `409 Conflict`.
- **Profile Move Side-Effect:** Moving `Profile 1` to `Workspace 2` leaves `Task A` intact in `Workspace 1` with no linked browser.

## 5. Technical Anchors

- **Backend & Storage:** `crates/cli/src/api/handlers/tasks.rs` and `crates/cli/src/infrastructure/db/`.
- **Console UI:** `console/apps/tasks/`.
- **Verification:** `node scripts/local-ci.mjs core && node scripts/local-ci.mjs console`.
