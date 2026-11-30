---
id: ADR-0004
title: Single Local SQLite Ownership
status: superseded
date: 2026-11-30
apps: [core, console]
---

# ADR-0004: Single Local SQLite Ownership (`crates/cli`)

## Context
Two SQLite schemas previously targeted `~/.operon/data/operon.sqlite`. The duplicate TypeScript package had zero callers in `console/apps/*`, creating split-brain schema risk.

## Decision
Keep **`crates/cli` (`rusqlite`) as the sole owner** of `~/.operon/data/operon.sqlite`:
1. **Local Tables:** `crates/cli` owns `browsers`, `tasks`, `jobs`, `logs`, and `system_settings` with `PRAGMA foreign_keys = ON`, `ON DELETE SET NULL` (`tasks.browser_id`, `jobs.browser_id`, `jobs.task_id`), and `ON DELETE CASCADE` (`logs.job_id`).
2. **Workspace Rules:** Assigning `tasks.browser_id` requires the same `workspace_id` (`409 Conflict` otherwise); moving a `browser profile` unlinks tasks in other workspaces (`browser_id = NULL`).
3. **UI Boundary:** `console` reads and updates local data only through the `daemon` HTTP API (`127.0.0.1:8765`), and talks to Supabase Cloud via `public.*` RPCs ([DATA-SYNC-001](../specs/004-data-sync/001-erd-sync.md)).
