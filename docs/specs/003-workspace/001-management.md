---
id: WORKSPACE-001
title: Workspace Management & Selector Widget
status: implemented
updated: 2026-11-30
depends_on: [KERNEL-001]
related_adrs: [ADR-0001, ADR-0003]
---

# WORKSPACE-001: Workspace Management & Selector Widget

## Goal
Keep active `workspace` synchronized across `kernel.workspace`, `WorkspaceSelector` widget, `/workspaces`, and local `daemon` (`:8765`).

## Contracts & Guardrails
- **IDs & slugs:** Workspace IDs are Cloud UUIDs, `'local-default'`, or `'local-<8hex>'`; slugs match `[a-z0-9-]{2,48}` and must be unique. Switching to `archived` or `suspended` workspaces is blocked.
- **Delete safety:** Blocks deleting `'local-default'`, the last workspace, or any workspace with running `browser session`s; requires exact slug confirmation and deletes owned offline profiles via `POST /api/v1/browsers/batch/delete`.
- **Sync flow:** `useWorkspaceStore` updates `kernel.workspace`, persists `activeWorkspaceId` in `localStorage`, emits `opn:workspace-changed`, and notifies daemon via `POST /api/v1/system/workspaces/switch`.
- **SSOT:** `console/apps/shell/src/store/workspace.ts`, `console/apps/workspaces/`, and `crates/cli/src/api/handlers/system/workspace.rs`.

## Verification
- `node scripts/local-ci.mjs console`
