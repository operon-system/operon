---
id: KERNEL-001
title: Host Shell, Kernel & Frontend Routes
status: implemented
created: 2026-11-20
updated: 2026-11-30
---

# KERNEL-001: Host Shell, Kernel & Frontend Routes

## Goal
Provide one host runtime (`useKernel()`) and `host shell` layout so each `micro-app` uses shared state and navigation without importing `apps/shell` or sibling apps.

## Isolation & Contract
- Every `micro-app` reads host state only through `useKernel()` and shared packages; direct imports of `apps/shell` or another `micro-app` are banned.
- Calling `useKernel()` outside the `host shell` (standalone dev or unit tests) returns a safe mock context instead of throwing.
- **`kernel.workspace`**: active `workspace`; switching updates subscribed views cleanly without reload.
- **`kernel.auth`**: current user session and logout handler.
- **`kernel.navigate(target, params?)`**: navigation across micro-apps; each `micro-app` owns only its child routes.
- **`kernel.theme`**: reactive `'light' | 'dark' | 'system'` state matching shared design tokens.
- **Widget slots**: `host shell` renders shared controls (e.g. `WorkspaceSelector`) via declared contribution slots (`sidebar-header`).

## Route Ownership (Code SSOT)
Route paths and access guards live directly in code rather than duplicating tables here:
- **Core & Auth routes (`/`, `/profile`, `/welcome`, `/auth/*`, fallback):** [`console/apps/shell/src/router/routes/core.ts`](../../../console/apps/shell/src/router/routes/core.ts)
- **Top-level shell modules (`/dashboard/*`, `/browsers/index`, `/tasks/index`, `/logs`, `/workspaces`, `/system`, `/automation`, redirects):** [`console/apps/shell/src/router/routes/modules/`](../../../console/apps/shell/src/router/routes/modules/)
- **Micro-app child manifests:** `console/apps/{automation,logs,system,tasks,workspaces}/src/manifest.ts` via `defineMicroAppRouteModule`.

## Checks
- `node scripts/local-ci.mjs console`
