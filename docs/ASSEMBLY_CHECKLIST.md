# Operon Component Assembly & Acceptance Checklist

Offline-first, 100% free module assembly guide and acceptance tracker across the Rust `daemon`, local SQLite, `host shell`, `micro-app` views, CLI, and VS Code tooling.

> Status markers reflect actual verified state: `[x]` means checked in code, unit/router tests, or live DOM checks in this delivery cycle; `[ ]` means pending live smoke verification, manual QA, or tracked cleanup.

---

## 1. Visual Assembly Architecture

```mermaid
flowchart TD
  subgraph L0["Block 1 · Foundation (Local Storage, Daemon & SDK)"]
    DB["SQLite WAL Pool (~/.operon/data/operon.sqlite)"]
    SEC["SecretStore AES-256-GCM (~/.operon/system/secrets.json)"]
    DMN["Local Daemon API & SSE (127.0.0.1:8765)"]
    SDK["@operon/sdk (OpenAPI Types + Daemon Fetch)"]
    DB --> DMN
    SEC --> DMN
    DMN --> SDK
  end

  subgraph L1["Block 2 · Host Shell, Kernel & Workspaces"]
    KRN["@operon/kernel (API, Auth, Workspace, SSE Hub)"]
    SHL["VS Code Workbench Layout (Titlebar, CommandCenter, Sidebars, StatusBar)"]
    WS["Workspaces Store + /workspaces + WorkspaceCreateSheet"]
    SDK --> KRN
    KRN --> SHL
    KRN --> WS
    WS -->|"POST /system/workspaces/switch & SSE"| DMN
  end

  subgraph L2["Block 3 · Core Product Micro-Apps"]
    BRW["@operon/browsers (/browsers/index: Profiles, Proxies, Drivers, Trash, Live SSE)"]
    TSK["@operon/tasks (/tasks/index: SQLite Tasks & Inspector)"]
    CHT["@operon/chat (/chat: Local Ops Agent & Workspace Tools)"]
    ACT["@operon/actions (/actions/runs: Local CI Runner & Live Logs)"]
    KRN --> BRW
    KRN --> TSK
    KRN --> CHT
    KRN --> ACT
    WS -. "activeWorkspaceId scoping" .-> BRW
    WS -. "activeWorkspaceId scoping" .-> TSK
    WS -. "workspace-scoped AI tools" .-> CHT
  end

  subgraph L3["Block 4 · Tooling Surfaces & Cleanup"]
    CLI["opn CLI (workspace, browser, daemon, secret, desk)"]
    MCP["MCP Server & VS Code Extension (opn mcp, operon-vscode)"]
    CLN["Deferred / Cleanup (System Placeholders, WorkerNodes Demo, Legacy Layout)"]
    CLI <--> DMN
    CLI <--> DB
    MCP <--> DMN
  end
```

### Assembly Sequence

```mermaid
flowchart LR
  B1["1. Foundation (DB + Daemon + SDK)"] --> B2["2. Shell + Workspace SSOT"]
  B2 --> B3["3. Core Micro-Apps"]
  B3 --> B4["4. CLI / MCP / Fullstack Smoke"]
```

---

## 2. Block 1 — Foundation (`operon.sqlite`, Secret Store, `daemon`, `@operon/sdk`)

| Component | UI / Surface | Logic & Persistence (`crates/cli`, `@operon/sdk`) | Acceptance Gates |
| :--- | :--- | :--- | :--- |
| **SQLite WAL Pool** | — | `OperonDbPool` (1 writer + 4 readers, `WAL`, `foreign_keys = ON`), tables: `workspaces`, `browsers`, `proxies`, `tasks`, `jobs`, `logs`, `system_settings`, `browser_activity_logs` | [x] `cargo test --workspace --lib` (`143` passed)<br>[ ] Live restart persistence check against active daemon |
| **Local `daemon` Gateway** | Swagger UI (`/swagger-ui/`) | Loopback bearer token (`daemon.token`), CORS guard, `GET /api/v1/health`, `/api/v1/events` SSE hub (`routes.rs`) | [x] Auth & CORS unit tests pass<br>[ ] Restart running daemon so newly added workspace routes are served on `:8765` |
| **Secret Store** | — | AES-256-GCM local encryption (`~/.operon/system/secrets.json`), proxy password sealing & redaction (`secrets.rs`) | [x] Rust secret store unit tests pass<br>[ ] Verify proxy credential masking in live API response |
| **System DB Seed / Reset** | Toolbar actions in Console | `POST /api/v1/system/db/reset` seeds workspace-scoped browsers, tasks, jobs (`seed.rs`) | [x] Seed & FK roundtrip test passes<br>[ ] Live `e2e/fullstack-smoke.spec.ts` green |
| **Typed SDK** | — | `openapi.json` -> `@operon/sdk` (`createOperonClient`, `createDaemonEndpointFetch`, `subscribeOperonEvents`) | [x] `generate:openapi` & `@operon/sdk typecheck` pass<br>[ ] Consumer build check (`pnpm build`) |

---

## 3. Block 2 — Host Workbench Shell, Kernel & Workspaces

### 3A. Host Shell Chromes & Shared Widgets (`apps/shell`, `common-ui`, `vscode-layout`)

| Component | UI Verification (`shadcn-vue` & Sizing) | Logic Verification (`Pinia` / `Kernel`) | Status |
| :--- | :--- | :--- | :--- |
| **Titlebar & Menubar** (`titlebar-menubar.vue`) | [x] `min-w-64` menu avoids shortcut clipping; active workspace badge header + switch submenu icons (`size-*` / `data-icon`) | [x] `Switch Workspace`, `Create New Workspace`, `Manage Workspaces`, `Command Palette` (`titlebar-menubar.test.ts`) | Built & Unit Tested |
| **Command Center** (`command-center.vue`) | [x] Top-center button renders `Building2` + active workspace name + `Ctrl+K` hint | Opens quick workspace switcher + navigation palette ([ ] live keyboard `Ctrl+K` flow QA) | UI Aligned / Pending Live QA |
| **Global Search Palette** (`global-search.vue`) | [x] `top-1.5 right-2` close button aligned vertically inside `h-9` input (`pr-8`, `0.5px` midpoint offset verified in DOM) | Route navigation + command trigger across registered modules (`packages/effects/layouts` tests pass) | Verified (DOM + Unit) |
| **Secondary Sidebar** (`auxiliary-activity-panel.vue`, `SecondarySidebarSection.vue`) | [x] Sticky topbar removed; unified collapsible widgets without duplicated `Background Tasks` block | [x] `<SecondarySidebarHost />` renders screen portals + `<Empty>` fallback (`secondary-sidebar.test.ts`) | Verified (Unit) |
| **Status Bar & `Separator`** (`statusbar-part.vue`, `Separator.vue`) | [x] Fixed vertical `Separator` (`h-3.5 w-px`) inside `28px` statusbar; tooltip `:side-offset="6"` | [x] Shows daemon live state, background tasks badge, active workspace link, app version (`shell-status-items.test.ts`) | Verified (DOM + Unit) |
| **Notification Popover** (`notification.vue`) | [x] `w-96`, unified `16px` left grid, `max-h-[min(24rem,55vh)]` scroll viewport, `size-icon-sm` actions | Push/read/clear notifications across `toast`, `in-app`, desktop (`notification.test.ts`) | Verified (DOM + Unit) |
| **Workbench Settings** (`workbench-settings-dialog.vue`) | Opens from bottom-left gear icon cleanly | [x] Filters settings and switches workspace (`workbench-settings-dialog.test.ts`) | Unit Tested |
| **`OperonVxeToolbar` Columns Popover** (`OperonVxeToolbar.vue`) | [x] `w-96` popover, `text-sm` labels, `h-9` search, `16px` reorder/pin icons verified in DOM | Column visibility, drag reorder, pin left/right persisted per `storageKey` (`vxe-table` tests pass) | Verified (DOM + Unit) |
| **Empty Table Slots** (All tables) | [x] Zero extra buttons rendered inside table `<template #empty>` slots across browsers, trash, drivers, proxies, tasks, workspaces, runs | Top toolbar owns primary create/auto-detect actions | Verified (DOM + Unit) |

### 3B. Workspaces Subsystem (100% Free, Offline-First SQLite SSOT)

| Component | UI Verification (`apps/workspaces`, `shell`) | Logic Verification (`SQLite` + `SSE` + `CLI`) | Status |
| :--- | :--- | :--- | :--- |
| **Workspace Store & Backend** (`store/workspace.ts`, `api/core/workspace.ts`) | No `Free`/`Pro`/`Enterprise` badges or pickers in switcher/sheets | [x] SQLite SSOT (`/system/workspaces*`), one-time `localStorage` migration, read-only `'local-default'` offline fallback, SSE 2-way sync | Unit Tested |
| **Workspace Create Sheet** (`workspace-create-sheet.vue`) | [x] Only `Name` + auto-normalized `Slug` fields (no plan selector) | [x] Validates uniqueness and persists via daemon (`workspace-create-sheet.test.ts`) | Verified (Unit) |
| **Workspaces List & Detail** (`apps/workspaces/src/views/`) | [x] KPI cards (Total / Active / Archived / Current Active), filter toolbar, row actions, exact-slug Delete dialog | [x] Atomic cascade delete blocks `'local-default'`, last workspace, and running sessions (`409`); Detail card links `opn workspace switch <slug>` | Unit Tested ([ ] Live switch & delete QA) |

---

## 4. Block 3 — Core Product Micro-Apps

### 4A. `@operon/browsers` (`/browsers/index`)

| Sub-Assembly | UI Verification | Logic & Workspace Scoping Verification | Status |
| :--- | :--- | :--- | :--- |
| **Profiles Grid & Metrics** (`browsers.vue`, `browsers-table-metrics.vue`) | KPI filter cards, toolbar filters, compact density, row actions, bulk bar | [x] Scopes to `activeWorkspaceId`; switching workspace refetches rows and closes open sheets/dialogs (`browsers.test.ts`, `browsers.test`) | Unit Tested ([ ] Live launch/stop QA) |
| **Browser Detail Inspector** (`browser-detail-sheet.vue`) | [x] Modern `580px` Inspector (`Overview` 3-col KPI strip + Live Session card, `Fingerprint` 2-card + collapsible JSON, interactive `Extensions`, `Activity` filter + timeline) | [x] `inspectBrowser`, `exportCookies`/`importCookies`, `setDefault`, `moveProfile`, `clearBrowserActivity` | [ ] Re-run live DOM visual check after recent edits |
| **Create / Edit Form & Import** (`browser-form-sheet.vue`, `browser-import-csv-dialog.vue`) | Pool vs custom proxy toggle, fingerprint preset selector, tags/flags/URLs inputs | [x] Pool proxy vs custom URI handling tested (`browser-form-sheet.test.ts`); `autoDetect` now targets `activeWorkspaceId` in daemon | Unit Tested |
| **Proxy Pool Tab** (`proxies-panel.vue`) | Inline create bar + bulk import + probe status/latency column + empty state | [x] Watches `activeWorkspaceId` to reload; probe tests exit IP via daemon ([ ] Live probe QA) | [ ] Pending Live Probe QA |
| **Drivers Tab** (`drivers-panel.vue`) | Global machine driver list (install / use / uninstall) with SSE progress bar | Machine-scoped (`~/.operon/browser/runtimes/`); SSE updates download progress (`browser-drivers.test.ts`) | Unit Tested ([ ] Live install QA) |
| **Trash Tab** (`trash-panel.vue`) | Soft-deleted profile list, Restore + Permanent Purge actions | [x] Added `watch(activeWorkspaceId)` to reload trash per workspace ([ ] Live restore/purge check) | [ ] Pending Live Trash QA |
| **Live Secondary Sidebar** (`sse-mission-panel.vue`) | [x] Two consistent collapsible `SecondarySidebarSection` panels (`Active Sessions`, `Live SSE Stream` with `All`/`Sessions`/`Drivers` toggle) | [x] `runningProfiles` & `scopedLiveEvents` filter to active workspace (`scopeMode === 'workspace'`) while background browsers keep running | Unit Tested ([ ] Live multi-session SSE QA) |

### 4B. `@operon/tasks`, `@operon/chat`, `@operon/actions`, & Analytics

| Module | UI Verification | Logic & Daemon Verification | Status |
| :--- | :--- | :--- | :--- |
| **`@operon/tasks`** (`/tasks/index`) | VxeGrid table + KPI metrics + Bulk bar + `TaskInspectorSheet` (`task-inspector-sheet.test.ts`) | [x] Watches `activeWorkspaceId` & `daemon.isHealthy` to sync SQLite tasks + browser dropdown (`tasks.test.ts`) | [ ] Pending Live Create/Edit/Link QA |
| **`@operon/chat`** (`/chat`) | `ChatThreadSidebar`, `ChatMessageList`, `ChatComposer`, `ChatToolRichView` (`Plan` recovery card when offline) | [x] AI tools `list_browser_profiles` and `list_tasks` now scope to `kernel.workspace.activeId` (`operon-chat-engine.test.ts` pass) | [ ] Pending Live Interactive Chat + Tool Approval QA |
| **`@operon/actions`** (`/actions/runs`, `/actions/runs/:runId`) | Workflow selector, CI runs table, step log stream viewer (`RunStepList.vue`) | Calls daemon `/api/v1/system/ci-logs`, `/ci-run`, `/processes` (machine-global) | [ ] Pending Live CI Run Stream QA |
| **Analytics Dashboard** (`/dashboard/analytics`) | [x] 4 KPI cards (`Workspaces`, `Plugins`, `Daemon`, `Latency`) + full-width `Workspace Growth` card + Plugins & Service cards (paid `Subscription plans breakdown` Donut removed) | [x] Aggregates real workspaces + plugins (`analytics-dedup.test.ts`, `analytics.test.ts` pass) | Unit Tested ([ ] Live page visual check) |

---

## 5. Block 4 — Surfaces, Packaging & Pre-Existing Cleanup Queue

### 5A. CLI, MCP, VS Code & Desktop Surfaces

| Surface | Path | Checks Required | Status |
| :--- | :--- | :--- | :--- |
| **`opn workspace` CLI** | `crates/cli/src/commands/workspace.rs` | `list`, `current`, `create`, `switch`, `delete --yes` against daemon HTTP & SQLite fallback | [ ] Rebuild `operon.exe` cleanly (stop running daemon first to unlock binary) & test all 5 subcommands |
| **`opn daemon` / `opn desk` / `opn browser`** | `crates/cli/src/commands/` | Start/stop/status daemon, launch Desktop (`tauri://`) and Web (`localhost:5320`) | [ ] End-to-end Desktop Tauri launch & token auto-pair check |
| **MCP Server & VS Code Ext** | `crates/cli/src/commands/mcp/`, `extensions/vscode/` | `node scripts/local-ci.mjs vscode` + `opn mcp` stdio handshake | [ ] Run `local-ci.mjs vscode` & check extension panel |
| **Fullstack Playwright Smoke** | `e2e/fullstack-smoke.spec.ts` | Boots isolated daemon + seeds SQLite + verifies `/browsers/index` & `/tasks/index` | [ ] Run Playwright smoke suite in clean environment |

### 5B. Pre-Existing Debt / Decisions Before Final Release

1. **Pre-existing `pnpm check:type` blocker** (`packages/@core/ui-kit/shadcn-ui/src/ui/sidebar/Sidebar.vue:81`):
   - [ ] Fix missing `SIDEBAR_WIDTH_MOBILE` import/constant so full-monorepo `turbo run typecheck` passes cleanly in `node scripts/local-ci.mjs console`.
2. **Pre-existing Rust clippy warning** (`crates/cli/src/commands/daemon/supervisor.rs:237`):
   - [ ] Prefix `_force` (or wire force-kill logic) so `cargo clippy --workspace --all-targets -- -D warnings` passes in `node scripts/local-ci.mjs core`.
3. **Placeholder / Demo Views Scope Decision (`/ponytail`)**:
   - [ ] **`@operon/system`** (`/system/*`, `apps/shell/src/views/dashboard/analytics`): decide whether to keep `Users` / `Roles` / `Audit Logs` placeholder tabs hidden in Phase 1 local-only mode or wire real local audit logs.
   - [ ] **`/worker-nodes` demo table** (`apps/shell/src/views/dashboard/worker-nodes/`): 5,000-row VxeGrid benchmark still uses `enterprise` / `pro` / `starter` mock tiers; hide from main sidebar menu or remove before shipping end-user build.
   - [ ] **Legacy `basic` layout files**: `apps/shell/src/layouts/widgets/titlebar-menubar.vue` & `apps/shell/src/layouts/basic.vue` coexist alongside the active `vscode` workbench layout; prune if `vscode` is the sole desktop shell.
4. **Repository Hygiene**:
   - [ ] Check untracked root screenshot `.tmp-tb-375.png` / `.tmp-verify-light.png` and unrelated dirty files in `console` working tree before tagging release builds.
