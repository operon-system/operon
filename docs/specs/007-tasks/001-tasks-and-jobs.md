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
- **Same-workspace isolation:** Linking `tasks.browser_id` (create/patch/bulk) enforces `task.workspace_id == browser.workspace_id` (`409 Conflict` otherwise). Moving a browser profile (`POST /api/v1/browsers/{id}/move`) unlinks tasks in other workspaces (`browser_id = NULL`).
- **Execution safety (`CONSTRAINTS.md` M2, S2):** At most one active `Job` may execute against a `browser_id` at a time (`SingletonLock` isolation), and triggering a `Task` with `browser_id IS NULL` must fail fast instead of falling back to a default profile.
- **Sync ownership:** `tasks`, `jobs`, and `logs` live in local SQLite today; Cloud reporting updates `operon.jobs` / `operon.execution_logs` for claimed cloud jobs (`DATA-SYNC-001`), while Cloud `task` sync is planned.

## SSOT & Verification
- **REST & UI:** `/api/v1/tasks*` + SSE `task_changed` in [`tasks.rs`](../../../crates/cli/src/api/handlers/tasks.rs); UI in [`console/apps/tasks/`](../../../console/apps/tasks/).
- **Checks:** `node scripts/local-ci.mjs core` (`tasks` + `routes` FK tests) & `node scripts/local-ci.mjs console`
