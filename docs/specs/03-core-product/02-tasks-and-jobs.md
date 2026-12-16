---
id: SPEC-0302
title: Tasks & Automation Scope
status: implemented
updated: 2026-12-10
depends_on: [SPEC-0102, SPEC-0202, SPEC-0203, SPEC-0301]
---

# SPEC-0302: Tasks & Automation Scope

## 1. Purpose

Give operators a workspace-scoped `task` board where work items can be tracked, organized, and linked to target `browser profiles` without leaking across workspaces.

## 2. Scope

- **In-Scope:**
  - Creating, listing, filtering, editing, bulk-updating, and deleting `tasks` in local storage.
  - Linking each `task` optionally to one `browser profile` in the same `workspace` (`N:1`).
  - Live UI synchronization across views when tasks change.
  - Reserved local storage schema for future `job` records and logs.
- **Automated Playback Reference:**
  - Hybrid `action_block` capture, batch playback, self-healing, and `ApprovalGate` rules live in [`05-hybrid-workflows.md`](05-hybrid-workflows.md) (`SPEC-0305`); cron `schedule` triggers remain deferred to Phase 2.
- **Out-of-Scope:**
  - Remote task syncing, cloud job queues, or multi-user task assignment servers.

## 3. Business Rules

- **BR-1 (Same-Workspace Ownership):** A `task` and its linked `browser profile` must share the exact same `workspace`. Creating, editing, or bulk-linking across workspaces fails with `409 Conflict`.
- **BR-2 (Safe Unlink on Profile Purge or Move):** Purging a `browser profile` preserves associated `tasks` with their linked profile cleared. Moving a `browser profile` to another `workspace` unlinks tasks in other workspaces automatically.
- **BR-3 (Honest Execution Boundary):** Users run `browser sessions` directly (`SPEC-0301`), connect external `cdp` clients (`wsUrl`), or run Hybrid Action-Block Workflows (`SPEC-0305`); `tasks` rows never simulate fake scheduled runs while cron triggers remain deferred, and offline view resilience follows the host shell boundary (`SPEC-0203`).

## 4. Acceptance Scenarios

- **Valid Profile Link:** Given `Task A` and `Profile 1` in `Local Workspace`, when linked and saved, then the task row displays the linked profile badge.
- **Cross-Workspace Block:** Given `Task A` in `Workspace 1` and `Profile 2` in `Workspace 2`, when an operator attempts to link them, then the request fails immediately with `409 Conflict`.
- **Profile Move Side-Effect:** Given `Task A` linked to `Profile 1` in `Workspace 1`, when `Profile 1` moves to `Workspace 2`, then `Task A` stays in `Workspace 1` with no linked profile.

## 5. Technical Anchors

- **Backend & Storage:** `crates/cli/src/api/handlers/tasks.rs`, `crates/cli/src/infrastructure/db/`.
- **Console UI:** `console/apps/tasks/`.
- **Verification:** `node scripts/local-ci.mjs core && node scripts/local-ci.mjs console`.
