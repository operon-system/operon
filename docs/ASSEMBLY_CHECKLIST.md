# Operon Core Component Assembly & Core Test Checklist

Offline-first, 100% free **Core** assembly map, test boundary, and acceptance tracker.

> **Core vs. Micro-App Separation Rule:** Feature `micro-app` packages (`console/apps/{actions,browsers,chat,system,tasks,workspaces}`) and demo views (`views/dashboard/*`) sit **outside** the Core test boundary. Core tests validate the Rust engine, local `daemon`, SQLite SSOT, SDK, `@operon/kernel`, shared UI kits, and the host `shell` workbench on their own.
>
> Status markers: `[x]` = passed directly in this cycle; `[ ]` = blocked, flaky in parallel, or pending manual check.

---

## 1. Visual Core Architecture & Boundary

```mermaid
flowchart TD
  subgraph C1["Core Layer 1 · Rust Engine (crates/browser)"]
    BR_PROF["Profile, Fingerprint PRNG & Packer"]
    BR_NET["Proxy Bridge & Forwarder"]
    BR_CDP["CDP Connection, Element & Interaction"]
    BR_EXT["Extension Loader & Chromium Downloader"]
  end

  subgraph C2["Core Layer 2 · Local Daemon, DB & CLI (crates/cli)"]
    DB["SQLite WAL Pool (~/.operon/data/operon.sqlite)"]
    SEC["SecretStore AES-256-GCM (~/.operon/system/secrets.json)"]
    DMN["Loopback Daemon Gateway + SSE (127.0.0.1:8765)"]
    CLI["opn CLI & MCP Server"]
    DB --> DMN
    SEC --> DMN
    DMN <--> CLI
    BR_PROF --> DMN
    BR_NET --> DMN
    BR_CDP --> DMN
  end

  subgraph C3["Core Layer 3 · Console SDK, Kernel & Shared Kits (packages/*)"]
    SDK["@operon/sdk (OpenAPI Client, Daemon Fetch, SSE)"]
    KRN["@operon/kernel (Events, Background Tasks, Process Stream, Loader)"]
    SHARED["Core Base & Shared (@operon-core/*, constants, locales, stores, utils)"]
    UIKIT["UI Kits (form-ui, layout-ui, popup-ui, shadcn-ui, vscode-layout, common-ui, layouts)"]
    DMN --> SDK
    SDK --> KRN
    SHARED --> UIKIT
  end

  subgraph C4["Core Layer 4 · Host Workbench Shell (apps/shell core)"]
    SHL_CHROME["Workbench Chrome (Titlebar/Menubar, CommandCenter, Sidebars, StatusBar)"]
    SHL_GUARD["Router, Platform/Plugin Gates & App Manifests"]
    SHL_STORE["Auth, Notification & Workspace Pinia Stores (Local SSOT)"]
    SHL_ADAPT["Desktop Tauri Bridge & Daemon Token Pairing"]
    KRN --> SHL_CHROME
    KRN --> SHL_GUARD
    KRN --> SHL_STORE
    SHL_ADAPT --> DMN
  end

  BOUNDARY{{"KernelContext Boundary (Excluded from Core Tests)"}}
  C4 --- BOUNDARY
  BOUNDARY -. "pluggable consumer" .-> MA1["apps/browsers (@operon/browsers)"]
  BOUNDARY -. "pluggable consumer" .-> MA2["apps/tasks (@operon/tasks)"]
  BOUNDARY -. "pluggable consumer" .-> MA3["apps/chat (@operon/chat)"]
  BOUNDARY -. "pluggable consumer" .-> MA4["apps/actions (@operon/actions)"]
  BOUNDARY -. "pluggable consumer" .-> MA5["apps/system & apps/workspaces"]
```

### Core Test Pipeline

```mermaid
flowchart LR
  T1["1. Rust Core (--lib + schema_contract)"] --> T2["2. Console Shared, Locales & SDK"]
  T2 --> T3["3. Core UI Kits & Kernel"]
  T3 --> T4["4. Host Shell Chrome, Guards & Stores"]
```

---

## 2. Core Assembly Inventory & Core Tests

### Core Layer 1 — Rust Engine (`crates/browser`)

| Module | Scope & Responsibility | Core Test Modules (`13 mod tests`) | Status |
| :--- | :--- | :--- | :--- |
| **CDP Driver** | WebSocket handshake, DOM element queries, click/type interactions | `cdp/connection.rs`, `cdp/element.rs`, `cdp/interaction.rs` | [x] `cargo test --workspace --lib` (`28 passed` in `browser`) |
| **Profile & Fingerprint** | Hardware-isolated `browser profile`, deterministic PRNG noise, manifest, archive packer, cookie import/export | `profile.rs`, `manifest.rs`, `packer.rs`, `cookies.rs` | [x] Covered in `browser` `--lib` suite |
| **Launcher, Proxy & Extensions** | Chromium spawn flags, authenticated upstream `proxy_forwarder`, remote/local extension prep, runtime downloader | `launcher.rs`, `proxy.rs`, `proxy_forwarder.rs`, `extension/mod.rs`, `extension/remote.rs`, `resolver/downloader.rs` | [x] Covered in `browser` `--lib` suite |

### Core Layer 2 — Local Daemon, SQLite WAL, Secret Store & CLI (`crates/cli`)

| Module | Scope & Responsibility | Core Test Modules (`50 mod tests` + `1` integration) | Status |
| :--- | :--- | :--- | :--- |
| **SQLite WAL & Seed** | `OperonDbPool`, WAL pragmas, `workspaces`, `browsers`, `proxies`, `tasks`, `jobs`, seed/FK cascades | `db/mod.rs`, `db/workspaces.rs`, `db/browsers.rs`, `db/proxies.rs`, `db/tasks.rs`, `db/jobs.rs`, `db/seed.rs` | [x] Passed in `operon --lib` |
| **Daemon HTTP & SSE Hub** | Axum router, CORS, `daemon_auth`, browser sessions, drivers, settings, `workspace` switch API, `ci_logs` | `api/routes.rs`, `api/handlers/{browsers,drivers,secrets,settings,system/ci_logs,system/workspace}`, `core/daemon_auth.rs` | [x] Passed sequential (`--test-threads=1`); [ ] `secrets.rs` parallel race |
| **Secret Store & Models** | AES-256-GCM local store (`~/.operon/system/secrets.json`), IDs, settings, workflow/process core, browser archive/importer/pid | `core/secrets.rs`, `core/models/*`, `core/process/mod.rs`, `core/workflows/mod.rs`, `core/browser/*` | [x] Passed in `operon --lib` |
| **CLI, Settings & Updater** | `opn` CLI args, app settings schema, `daemon`/`dev`/`env`/`git`/`port`/`desk`/`mcp` commands, UI prompts, updater | `cli.rs`, `config/*`, `commands/**`, `ui/*`, `updater/*` | [x] `--lib` passed; [ ] `schema_contract` blocked by locked `operon.exe` (`os error 5`) |

### Core Layer 3 — Console Shared Packages (`console/packages/*` — 27 Packages, 94 Test Files)

| Layer Group | Exact Packages | Core Test Coverage | Status |
| :--- | :--- | :--- | :--- |
| **Base & Shared** (`@operon-core/*`) | `design`, `icons`, `shared`, `typings`, `composables`, `preferences` | Cache `storage-manager`, color `convert`, `date`/`diff`/`dom`/`inference`/`letter`/`resources`/`stack`/`state-handler`/`tree`/`unique`/`update-css-variables`/`util`/`window`, composables, preferences (`23` files) | [x] Passed in Console Core Vitest |
| **UI Kits** (`@operon-core/ui-kit/*`) | `form-ui`, `layout-ui`, `menu-ui`, `popup-ui`, `shadcn-ui`, `tabs-ui`, `vscode-layout` | Form API/codec/schema/zod-v4, layout sidebar/mobile hover, alert/drawer/modal interactions, shadcn primitives, VS Code workbench shell & status bar registry (`36` files) | [x] Passed in Console Core Vitest |
| **SDK, Kernel & Platform** (`packages/*`) | `sdk`, `kernel`, `constants`, `icons`, `locales`, `preferences`, `stores`, `styles`, `types`, `utils` | OpenAPI `client`, `background-tasks`, `daemon-events`, `process-stream`, `remote-loader`, `i18n-integrity` (`en-US`/`vi-VN`), stores (`access`/`tabbar`/`user`), route & menu helpers (`16` files) | [x] Passed in Console Core Vitest |
| **Effects Layer** (`packages/effects/*`) | `access`, `common-ui`, `hooks`, `layouts` | Access directive, `api-component`, `csv`, `icon-picker`, `page`, `schema-sheet`, `secondary-sidebar`, `table-row-actions`, `vxe-table` undo & adapter, async action/clipboard hooks, layouts/widgets/notification (`19` files) | [x] Passed in Console Core Vitest |

### Core Layer 4 — Host Workbench Shell (`console/apps/shell/src/` — 28 Core Test Files)

| Core Subsystem | Source Path | Core Test Files Verified | Status |
| :--- | :--- | :--- | :--- |
| **Adapter & Desktop** | `apps/shell/src/adapter/` | `form-adapter.test.ts`, `desktop.test.ts`, `notification-driver.test.ts` (`3` files) | [x] Passed |
| **Core API Clients** | `apps/shell/src/api/core/` | `analytics.test.ts`, `iam-security-hardening.test.ts`, `system.test.ts` (`3` files) | [x] Passed |
| **Shared Shell Widgets** | `apps/shell/src/components/common/` | `daemon-status-pill.test.ts`, `proxy-bulk-check.test.ts`, `widget-preferences.test.ts`, `workspace-create-sheet.test.ts`, `workspace-selector.test.ts` (`5` files) | [x] Passed |
| **Composables & Kernel** | `apps/shell/src/composables/`, `apps/shell/src/kernel/` | `use-date-format.test.ts`, `daemon-token.test.ts`, `host-kernel-errors.test.ts` (`3` files) | [x] Passed |
| **VS Code Workbench** | `apps/shell/src/layouts/vscode/` | `shell-status-items.test.ts`, `titlebar-menubar.test.ts`, `workbench-settings-dialog.test.ts` (`3` files) | [x] Passed |
| **Router & Gates** | `apps/shell/src/router/` | `app-manifests.test.ts`, `guard.test.ts`, `platform-gate.test.ts`, `platform-guard.test.ts`, `plugin-gate.test.ts` (`5` files) | [x] Passed |
| **Stores & Utils** | `apps/shell/src/store/`, `apps/shell/src/utils/` | `auth.test.ts`, `notification.test.ts`, `workspace.test.ts`, `bugsink.test.ts`, `env-validator.test.ts`, `welcome.test.ts` (`6` files) | [x] Passed |

---

## 3. Core Test Run Verification

Run **only Core tests** (zero `micro-app` suites included):

```powershell
# 1. Rust Core Library Unit Tests (browser + cli crates, sequential due to secrets.rs env test)
cargo test --workspace --lib -- --test-threads=1

# 2. Rust Schema Contract Integration Test (requires running daemon stopped so operon.exe unlocks)
cargo test -p operon --test schema_contract

# 3. Console Core Unit Tests (packages/* + host shell core folders; zero apps/{browsers,tasks,chat,actions,system,workspaces})
pnpm --dir console exec vitest run --dom `
  packages/ `
  apps/shell/src/adapter `
  apps/shell/src/api `
  apps/shell/src/components `
  apps/shell/src/composables `
  apps/shell/src/kernel `
  apps/shell/src/layouts `
  apps/shell/src/router `
  apps/shell/src/store `
  apps/shell/src/utils
```

### Observed Results (Current Cycle)

- [x] **Rust Core `--lib -- --test-threads=1`**: `143` passed (`28` in `browser`, `115` in `operon`), `0` failed (`4.50s`).
- [ ] **Rust Core `--lib` (default parallel threads)**: `1` flake (`api::handlers::secrets::tests::test_secrets_post_list_and_delete_roundtrip` panicked at `secrets.rs:322`, passed when run alone).
- [ ] **Rust `schema_contract` & `cargo clippy --workspace --all-targets -- -D warnings`**: blocked on Windows because active `operon.exe` holds file lock (`os error 5`) plus pre-existing `unused variable: force` warning in `crates/cli/src/commands/daemon/supervisor.rs:237`.
- [x] **Console Core Vitest** (`packages/` + `apps/shell` core folders): `122` test files passed (`122`), `738` tests passed (`738`), `0` failed (`88.36s`).
- [ ] **Console Full Typecheck (`pnpm --dir console check:type`)**: blocked by pre-existing `SIDEBAR_WIDTH_MOBILE` missing symbol in `packages/@core/ui-kit/shadcn-ui/src/ui/sidebar/Sidebar.vue:81`.

---

## 4. Excluded From Core Tests (Pluggable Micro-Apps & Demo Views)

These modules consume `@operon/kernel` and `@operon/sdk` and must be tested in their own per-app commands instead of blocking Core CI:

| Excluded Directory | Package / Role | Separate Test Command (Example) |
| :--- | :--- | :--- |
| `console/apps/browsers/` | `@operon/browsers` (`Profiles`, `Proxies`, `Drivers`, `Trash`, `Live SSE`) | `pnpm --dir console exec vitest run --dom apps/browsers` |
| `console/apps/tasks/` | `@operon/tasks` (SQLite task board & inspector) | `pnpm --dir console exec vitest run --dom apps/tasks` |
| `console/apps/chat/` | `@operon/chat` (AI operator & workspace tools) | `pnpm --dir console exec vitest run --dom apps/chat` |
| `console/apps/actions/` | `@operon/actions` (Local CI runner & process stream) | `pnpm --dir console exec vitest run --dom apps/actions` |
| `console/apps/workspaces/` | `@operon/workspaces` (Workspace list & detail management) | `pnpm --dir console exec vitest run --dom apps/workspaces` |
| `console/apps/system/` | `@operon/system` (System settings & Phase 1 placeholders) | `pnpm --dir console exec vitest run --dom apps/system` |
| `console/apps/shell/src/views/dashboard/` | Shell demo dashboard views (`analytics`, `worker-nodes`) | `pnpm --dir console exec vitest run --dom apps/shell/src/views/dashboard` |
| `console/apps/shell/src/views/openapi/` | Shell OpenAPI viewer page | `pnpm --dir console exec vitest run --dom apps/shell/src/views/openapi` |
