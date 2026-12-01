---
id: TASKS-001
title: Tasks, Browser Profiles & Jobs Contract
status: implemented
updated: 2026-11-30
depends_on: [KERNEL-001, WORKSPACE-001, DATA-SYNC-001, BROWSERS-001]
related_adrs: [ADR-0001, ADR-0004]
---

# TASKS-001: Tasks, Browser Profiles & Jobs Contract

## Goal
Define ownership, FK invariants, and execution isolation across `task`s, `browser profile`s, and `job`s in `~/.operon/data/operon.sqlite` and `/tasks/index`.

## Relational & Execution Invariants
- **`Task` vs `Job`:** `Task` is a durable workspace definition optionally linked to one `browser profile` (`N:1`); `Job` is a point-in-time run referencing `task_id` and `browser_id`.
- **SQLite FKs (`PRAGMA foreign_keys = ON`):** `tasks.browser_id`, `jobs.browser_id`, and `jobs.task_id` use `ON DELETE SET NULL`; `logs.job_id` uses `ON DELETE CASCADE` (`crates/cli/src/infrastructure/db/`).
- **Same-workspace isolation:** Linking `tasks.browser_id` (create/patch/bulk) requires `task.workspace_id == browser_profile.workspace_id` (`409 Conflict` otherwise). Moving a `browser profile` (`POST /api/v1/browsers/{id}/move`) unlinks tasks in other workspaces (`browser_id = NULL`).
- **Execution safety (`CONSTRAINTS.md` M2, S2):** Automated workflow execution (`AutomaDriver`, `cdp/workflow`, `jobs` API) is deferred until a dedicated execution spec is finalized; `jobs` / `logs` SQLite FK constraints remain verified at the storage layer, while active `Task` management runs cleanly over `/api/v1/tasks*`.
- **Sync ownership:** `tasks`, `jobs`, and `logs` schema lives in local SQLite today (`DATA-SYNC-001`), while Cloud `task` sync and workflow execution are planned in a future phase.

## SSOT & Verification
- **REST & UI:** `/api/v1/tasks*` + SSE `task_changed` in [`tasks.rs`](../../../crates/cli/src/api/handlers/tasks.rs); UI in [`console/apps/tasks/`](../../../console/apps/tasks/).
- **Checks:** `node scripts/local-ci.mjs core` (`tasks` + `routes` FK tests) & `node scripts/local-ci.mjs console`
