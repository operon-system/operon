---
id: SPEC-0202
title: Workspace Management & Selector Widget
status: implemented
updated: 2026-11-30
depends_on: [SPEC-0102, SPEC-0103, SPEC-0201]
---

# SPEC-0202: Workspace Management & Selector Widget

## Goal
Keep active `workspace` synchronized across `kernel.workspace`, `WorkspaceSelector` widget, `/workspaces`, and local `daemon` (`:8765`).

## Contracts and Guardrails
- IDs and slugs: Workspace IDs are Cloud UUIDs, `'local-default'`, or `'local-<8hex>'`. Slugs must match `[a-z0-9-]{2,48}` and stay unique. Blocking switches to `archived` or `suspended` workspaces is UI-side only (`daemon` `switch_workspace` accepts any accessible workspace).
- Delete safety: The UI and `daemon` block deleting `'local-default'`, the last `workspace`, or any `workspace` with running `browser sessions`. Deletion requires exact slug confirmation and removes offline `browser profiles` through `POST /api/v1/browsers/batch/delete`.
- Sync flow: `useWorkspaceStore` updates `kernel.workspace`, saves `activeWorkspaceId` in `localStorage`, emits `opn:workspace-changed`, and notifies `daemon` via `POST /api/v1/system/workspaces/switch`.
- SSOT: `console/apps/shell/src/store/workspace.ts`, `console/apps/workspaces/`, and `crates/cli/src/api/handlers/system/workspace.rs`.

## Verification
- `node scripts/local-ci.mjs console`
