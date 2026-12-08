---
id: SPEC-0202
title: Workspace Management & Selector Widget
status: implemented
updated: 2026-12-07
depends_on: [SPEC-0102, SPEC-0103, SPEC-0201]
---

# SPEC-0202: Workspace Management & Selector Widget

## Goal
Keep active `workspace` and workspace records synchronized across local SQLite (`~/.operon/data/operon.sqlite`), the `opn workspace` CLI, local `daemon` (`:8765`), `kernel.workspace`, `CommandCenter`, `TitlebarMenubar`, `/workspaces`, and workspace-scoped micro-apps.

## Contracts and Guardrails
- SQLite SSOT and UUID v4: `workspaces` and `system_settings['active_workspace_id']` in `operon.sqlite` are the Single Source of Truth. First startup seeds one default `workspace` (`id` = random UUID v4, `name` = `"Local Workspace"`, `slug` = `"local"`, `status` = `"active"`, `is_default` = `1`). Every new `workspace` also uses UUID v4. Slugs must match `[a-z0-9-]{2,48}` and stay unique (case-insensitive).
- Local-only Fail-Fast: No fake fallback ID exists in Console. When local `daemon` is local-only, Console keeps `activeWorkspaceId = ''`, `workspaces = []`, and rejects workspace edits.
- Hard Lock on Default Workspace: Both CLI and `daemon` lock the `is_default` `workspace` completely. It cannot be deleted (`409 Conflict`), cannot change `status` (locked `'active'`), and cannot change `name` or `slug`.
- Delete Safety: Deleting any non-default `workspace` blocks the last `workspace` and any `workspace` with running `browser session` processes (`409 Conflict`). Deletion requires exact slug in UI (or `--yes` in CLI) and removes owned `browsers`, `proxies`, `tasks`, `browser_activity_logs`, disk folders, and per-workspace `default_profiles`. Workspaces are 100% free and local-first.
- Two-Way Sync and Scope: Switching calls `POST /api/v1/system/workspaces/switch`, emits SSE `workspace_switched`, updates `kernel.workspace` and `opn:workspace-changed`, closes stale item drawers, and reloads `browsers`, `trash`, `proxies`, `tasks`, `Live SSE Stream`, and AI Chat tools (`list_browser_profiles`, `list_tasks`) while leaving background `browser session`s and machine-global modules (`drivers`, `secrets`, `settings`, `actions`) untouched.
- SSOT Paths: `crates/cli/src/infrastructure/db/workspaces.rs`, `crates/cli/src/api/handlers/system/workspace.rs`, `crates/cli/src/commands/workspace.rs`, `console/apps/shell/src/api/core/workspace.ts`, `console/apps/shell/src/store/workspace.ts`, and `console/apps/workspaces/`.

## Verification
- `cargo test --workspace --lib -- --test-threads=1`
- `node scripts/local-ci.mjs console`
