---
id: SPEC-0302
title: Tasks, Browser Profiles & Jobs Contract
status: implemented
updated: 2026-11-30
depends_on: [SPEC-0102, SPEC-0202, SPEC-0203, SPEC-0301]
---

# SPEC-0302: Tasks, Browser Profiles & Jobs Contract

## Goal
Define ownership, foreign key (FK) rules, and execution isolation across `tasks`, `browser profiles`, and `jobs` in `~/.operon/data/operon.sqlite` and `/tasks/index`.

## Relational and Execution Invariants
- `Task` vs `Job`: `Task` is a durable workspace definition optionally linked to one `browser profile` (`N:1`). `Job` is a point-in-time run referencing `task_id` and `browser_id`.
- SQLite FKs (`PRAGMA foreign_keys = ON`): `tasks.browser_id`, `jobs.browser_id`, and `jobs.task_id` use `ON DELETE SET NULL`. `logs.job_id` uses `ON DELETE CASCADE` (`crates/cli/src/infrastructure/db/`).
- Same-workspace isolation: Linking `tasks.browser_id` (create, patch, or bulk) requires `task.workspace_id == browser_profile.workspace_id` (`409 Conflict` otherwise). Moving a `browser profile` (`POST /api/v1/browsers/{id}/move`) unlinks tasks in other workspaces (`browser_id = NULL`).
- Execution safety (`CONSTRAINTS.md` M2, S2): Automated `workflow` execution (`AutomaDriver`, `cdp/workflow`, `jobs` API) waits for a dedicated execution spec. SQLite FK constraints on `jobs` and `logs` pass storage-layer tests, and `/api/v1/tasks*` serves active `task` management.
- Sync ownership: `tasks`, `jobs`, and `logs` schema lives in local SQLite today (`SPEC-0102`), while Cloud `task` sync and workflow execution belong to a future phase.

## SSOT & Verification
- **REST & UI:** `/api/v1/tasks*` + SSE `task_changed` in [`tasks.rs`](../../../crates/cli/src/api/handlers/tasks.rs); UI in [`console/apps/tasks/`](../../../console/apps/tasks/).
- **Checks:** `node scripts/local-ci.mjs core` (`tasks` + `routes` FK tests) & `node scripts/local-ci.mjs console`
