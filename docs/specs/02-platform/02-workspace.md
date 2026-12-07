---
id: SPEC-0202
title: Workspace Management & Selector Widget
status: implemented
updated: 2026-12-07
depends_on: [SPEC-0102, SPEC-0103, SPEC-0201]
---

# SPEC-0202: Workspace Management & Selector Widget

## Goal
Keep active `workspace` and workspace records synchronized across local SQLite (`~/.operon/data/operon.sqlite`), the `opn workspace` CLI, local `daemon` (`:8765`), `kernel.workspace`, `CommandCenter` / `TitlebarMenubar`, `/workspaces`, and all workspace-scoped micro-apps.

## Contracts and Guardrails
- **SQLite SSOT & IDs/slugs:** `workspaces` and `system_settings['active_workspace_id']` in `operon.sqlite` are the Single Source of Truth (seeded with `'local-default'` and backfilling any orphaned `workspace_id` rows on startup). Workspace IDs are Cloud UUIDs, `'local-default'`, or `'local-<8hex>'`. Slugs must match `[a-z0-9-]{2,48}` and stay unique (case-insensitive).
- **Migration & Offline Fallback:** Console migrates legacy `localStorage` entries (`operon:local-workspaces`) once via `POST /api/v1/system/workspaces/migrate`. When the local `daemon` is offline, Console stays read-only on fallback `'local-default'` and rejects workspace mutations.
- **Delete Safety:** Both CLI and `daemon` block deleting `'local-default'`, the last `workspace`, inactive switches, or any `workspace` with running `browser sessions` (`409 Conflict`). Deletion requires exact slug confirmation in UI (or `--yes` in CLI) and atomically removes owned `browsers`, `proxies`, `tasks`, `browser_activity_logs`, profile folders on disk, and per-workspace `default_profiles`. Workspaces are 100% free and offline-first (no pricing plans, billing quotas, or paid tiers).
- **Two-Way Sync & Scope:** Switching calls `POST /api/v1/system/workspaces/switch`, emits SSE `workspace_switched`, updates `kernel.workspace` and `opn:workspace-changed`, closes stale item drawers/dialogs, and reloads `browsers`, `trash`, `proxies`, `tasks`, `Live SSE Stream`, and AI Chat tools (`list_browser_profiles`, `list_tasks`) for the active workspace while leaving background browser sessions and machine-global tools (`drivers`, `secrets`, `settings`, `actions`) unaffected.
- **SSOT:** `crates/cli/src/infrastructure/db/workspaces.rs`, `crates/cli/src/api/handlers/system/workspace.rs`, `crates/cli/src/commands/workspace.rs`, `console/apps/shell/src/api/core/workspace.ts`, `console/apps/shell/src/store/workspace.ts`, and `console/apps/workspaces/`.

## Verification
- `cargo test --workspace --lib`
- `node scripts/local-ci.mjs console`
