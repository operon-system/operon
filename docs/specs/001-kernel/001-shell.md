---
id: KERNEL-001
title: Host Shell, Kernel & Frontend Routes
status: implemented
updated: 2026-11-30
---

# KERNEL-001: Host Shell, Kernel & Frontend Routes

## Goal
Expose shared host state (`useKernel()`) and `host shell` layout so each `micro-app` stays decoupled from `apps/shell` and sibling apps.

## Contracts
- **Strict boundary:** Micro-apps consume host state (`workspace`, `auth`, `navigate`, `theme`) only via `useKernel()` and `@operon/*` shared packages; outside `host shell`, `useKernel()` returns a fallback mock context.
- **Widget slots:** Cross-app controls (`WorkspaceSelector`) mount in `apps/shell` layout slots (`#sidebar-header`) backed by Pinia + `kernel.workspace`.
- **Route SSOT:** Core/auth routes in [`core.ts`](../../../console/apps/shell/src/router/routes/core.ts); shell mounts in [`modules/`](../../../console/apps/shell/src/router/routes/modules/); child routes in `console/apps/{actions,browsers,chat,system,tasks,workspaces}/src/manifest.ts`.

## Verification
- `node scripts/local-ci.mjs console`
