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

## Registered Routes (`console/apps/shell/src/router/routes/`)

### Core Routes (`core.ts`)
| Route | Name | Access / Notes | Target |
| :--- | :--- | :--- | :--- |
| `/` | `Root` | Redirects to `DEFAULT_HOME_PATH` | `BasicLayout` |
| `/profile` | `Profile` | Hidden from menu | `views/_core/profile/index.vue` |
| `/welcome` | `Welcome` | `ignoreAccess: true`, hidden | `views/_core/welcome/index.vue` |
| `/:path(.*)*` | `FallbackNotFound` | Hidden 404 fallback | `views/_core/fallback/not-found.vue` |

### Sidebar Modules (`modules/*.ts`) & Hidden Mounts
| Path | Name | Access / Plugin | Target |
| :--- | :--- | :--- | :--- |
| `/dashboard/overview` | `Dashboard` | `platform: 'all'`, affix tab | `views/dashboard/overview/index.vue` |
| `/dashboard/analytics` | `Analytics` | `platform: 'all'`, affix tab | `views/dashboard/analytics/index.vue` |
| `/browsers/index` | `BrowserCenter` | `superadmin`, `local_operator` (`operon`) | `@operon/automation` |
| `/tasks/index` | `Tasks` | `superadmin`, `local_operator` (`operon`) | `@operon/tasks` |
| `/logs` | `Logs` | `superadmin`, `local_operator` (`operon`) | `@operon/logs` |
| `/workspaces` | `WorkspacesRoot` | `superadmin`, `workspaces:read` (`requiresCloud`) | `@operon/workspaces` |
| `/system` | `System` | `requiresCloud: true` | `@operon/system` |
| `/browser-profiles/*`, `/browser-drivers/*`, `/automation/*`, `/tasks/*` | Hidden mounts / redirects | `operon` redirects (`/browsers/index`) & internal prefixes | `@operon/automation`, `@operon/tasks` |

## Checks
- `pnpm --dir console --filter @operon/shell typecheck`
- `node scripts/local-ci.mjs console`
