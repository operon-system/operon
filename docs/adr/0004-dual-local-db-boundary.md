---
id: ADR-0004
title: Single Local SQLite Ownership
status: superseded
date: 2026-11-30
apps: [core, console]
---

# ADR-0004: Single Local SQLite Ownership (`crates/cli` SSOT)

## Context
Previously, two local SQLite layers existed against `~/.operon/data/operon.sqlite`:
- `crates/cli` (`rusqlite`: `browsers`, `tasks.browser_id`, `jobs`, `logs`, `system_settings`, dropping legacy `workflows`).
- `console/packages/local-db` (Drizzle offline mirror with separate `workflows` and `browser_profiles` tables), which had zero active consumers in `console/apps/*`.

## Decision
Remove `@operon/local-db` and establish **`crates/cli` (`rusqlite`) as the sole owner** of `~/.operon/data/operon.sqlite`:
1. **Runtime Owner (`crates/cli` SQLite):** Always enables `PRAGMA foreign_keys = ON`, `ON DELETE SET NULL` (`tasks.browser_id` → `browsers.id`, `jobs.browser_id` → `browsers.id`, `jobs.task_id` → `tasks.id`), and `ON DELETE CASCADE` (`logs.job_id` → `jobs.id`).
2. **Same-Workspace Isolation:** Linking `tasks.browser_id` requires matching `workspace_id` (`409 Conflict` on mismatch); moving a browser unlinks tasks in other workspaces (`browser_id = NULL`).
3. **Single Access Path:** `console` reads/mutates local state exclusively via Daemon HTTP/SSE API (`127.0.0.1:8765`, e.g. `/api/v1/browsers`, `/api/v1/tasks`) and syncs cloud entities via Supabase (`public.*` RPCs per [DATA-SYNC-001](../specs/004-data-sync/001-erd-sync.md)).
