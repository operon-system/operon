# Architecture

`console` is a pnpm monorepo. The shell and micro-apps compile and release together; dynamic imports split bundles rather than deploying apps independently.

## Workspace layout

| Path | Owns |
| --- | --- |
| `apps/workbench` | Auth, session, layout, top-level routes, access guards, desktop adapters, `@operon/kernel` host |
| `apps/{actions,browsers,chat,system,tasks,workspaces}` | Domain screens, Pinia stores, child route manifests (`src/manifest.ts`) |
| `e2e/{fixtures,shell,browsers,tasks}/` | Playwright UI E2E tests running against `apps/workbench` (`pnpm test:e2e`) |
| `packages/kernel` | Typed host contract (`useKernel()`, `KERNEL_INJECTION_KEY`), mock host, `KernelApiError` |
| `packages/@core` | Base types, UI primitives, `shadcn-ui` |
| `packages/effects` | Shared layouts, hooks, higher-level UI |
| `internal` / `scripts` | Build, TypeScript, lint, scaffold (`pnpm gen:app`), release tooling |

## Dependency boundaries

Enforced by `pnpm check:architecture`, `pnpm check:circular`, and ESLint:

- Follow UI tokens, typography roles, and the canonical z-index ladder in [SPEC-0101](../specs/01-foundations/01-design-system.md).
- `apps/workbench` may import micro-app manifests (`@operon/<app>`).
- Micro-apps consume host services via `useKernel()` and shared packages; never import `apps/workbench` or another micro-app.
- `packages/*` must not import `apps/*`; `@operon-core/*` must not depend on `@operon/*`.
- Every source package must expose a `typecheck` script (`pnpm check:type-coverage`).

## Desktop shell layout

Tauri mounts `DesktopShell` once in `App` across all routes (including auth and errors); web renders `RouterView` directly:

- **`window-titlebar`** (`DesktopTitlebar` + `WindowControls`): app identity, `data-tauri-drag-region`, update button, window buttons (excluded from drag region).
- **`desktop-viewport`**: `min-height: 0` + `contain: layout` isolates fixed headers/sidebars/masks inside `operon-layout.vue` without titlebar offset math. `useElementSize` sets `--operon-viewport-height` for sub-titlebar overlays; `body`-teleported dialogs remain full-window.

## Adding a screen or micro-app

- **New micro-app**: run `pnpm gen:app <name>`.
- **New screen**: add view + store under `apps/<name>/src`, register a lazy named route in `src/manifest.ts`, and navigate by route name so standalone (`createMockKernel()`) and shell prefixes both work.

## Deployment targets

| Target | App | Runtime / Hosting |
| --- | --- | --- |
| `operon.tuquet.com` | `apps/landing` | Cloudflare Pages (`vite-ssg`, `deploy-web.yml`) |
| `browser.tuquet.com` | `apps/browsers` (standalone) | Cloudflare Pages (`deploy-browser.yml`), connects to local `opn` gateway (`127.0.0.1:8765`) with Bearer token |
| `quiz.tuquet.com` | `apps/quiz` (standalone PWA) | Cloudflare Pages (`deploy-quiz.yml`), offline IndexedDB + optional Hub |
| Operon Desktop (all-in-one) | `apps/workbench` + `src-tauri/` | Tauri v2 shell bundling all 12 micro-apps with native IPC token resolution |

## Team scaling rules (10-dev guardrails)

- Keep `packages/@core/*` completely free of product IDs, domain URLs, and runtime imports from non-`@core` `packages/*` (enforced by `pnpm check:architecture`).
- Store canonical ecosystem URLs and product IDs solely in `@operon/constants` (`packages/constants/src/domains/ecosystem.ts`).
- Keep `packages/kernel` free of `packages/effects/*` imports; prefer narrow capability hooks (`useKernelNotifications`, `useKernelEvents`, `useKernelApi`, `useKernelWorkspace`) over full `useKernel()`.
- Keep all `@tauri-apps/*` imports and dependencies strictly inside `apps/workbench/` (enforced by `pnpm check:architecture`).
- `apps/workbench/src/router/routes/index.ts` auto-discovers `./modules/**/*.ts` via `import.meta.glob` — add new micro-apps with `pnpm gen:app <name>` instead of editing central routers.

## Pre-PR checks

```sh
pnpm check && pnpm lint && pnpm test:unit
```
