# Operon Core Assembly and Core Test Checklist

Local-only-first, 100% free Core assembly guide and test tracker.

Feature micro-apps (`console/apps/{actions,browsers,chat,system,tasks,workspaces}`) and demo views (`views/dashboard/*`, `views/openapi/*`) stay outside the Core test scope. Markers: `[x]` = passed in this cycle, `[ ]` = blocked, flaky in parallel, or pending live test.

## 1. Visual Core Boundary

```mermaid
flowchart TD
  C1["1. Rust Engine (crates/browser)<br/>CDP · Profile · Fingerprint · ProxyForwarder · Cookies"] --> C2["2. Gateway, DB & CLI (crates/cli)<br/>SQLite WAL · SecretStore · Loopback :8765 · opn CLI"]
  C2 --> C3["3. Console Packages (packages/*)<br/>@operon/sdk · @operon/kernel · @operon-core/* · effects/*"]
  C3 --> C4["4. Host Workbench Shell (apps/workbench core)<br/>Titlebar · CommandCenter · Guard · Stores · Tauri Bridge"]
  C4 ---|"KernelContext Boundary (Micro-Apps excluded from Core tests)"| MA["External Consumers<br/>browsers · tasks · chat · actions · system · workspaces"]
```

## 2. Core Components and Core Test Status

### Rust Core (`crates/browser` and `crates/cli`)

| Layer | Scope | Core Test Coverage | Status |
| :--- | :--- | :--- | :--- |
| Engine (`crates/browser`) | CDP driver, `browser profile`, `fingerprint` PRNG, `proxy_forwarder`, cookies, packer, extensions, runtime downloader | `13` `mod tests` modules (`28 passed`) | [x] Passed in `cargo test --workspace --lib` |
| Gateway, DB & CLI (`crates/cli`) | `OperonDbPool` SQLite WAL, `workspaces`/`browsers`/`proxies`/`tasks`/`jobs`/`seed`, `SecretStore` AES-256-GCM, Axum routes, `gateway_auth`, `opn` CLI, updater | `50+` `mod tests` modules + `tests/schema_contract.rs` | [x] Passed `cargo clippy` and `--lib` tests (`secrets.rs` isolated from env var races)<br>[ ] `schema_contract` requires stopping running gateway so binary unlocks on Windows |

### Console Core (`console/packages/*` and `console/apps/workbench` core folders)

| Group | Packages / Paths | Core Tests | Status |
| :--- | :--- | :--- | :--- |
| Base (`@operon-core/*`) | `design`, `icons`, `shared`, `typings`, `composables`, `preferences` | `23` test files (`cache`, `color`, `utils`, `composables`, `preferences`) | [x] Passed |
| UI Kits (`@operon-core/ui-kit/*`) | `form-ui`, `layout-ui`, `menu-ui`, `popup-ui`, `shadcn-ui`, `tabs-ui`, `vscode-layout` | `36` test files (forms, layouts, modal/drawer/alert, shadcn primitives, workbench shell) | [x] Unit tests and `check:type` pass (`SIDEBAR_WIDTH_MOBILE` exported in `utils.ts`) |
| SDK, Kernel & Platform (`packages/*`) | `sdk`, `kernel`, `constants`, `icons`, `locales`, `preferences`, `stores`, `styles`, `types`, `utils` | `16` test files (`client`, `background-tasks`, `gateway-events`, `process-stream`, `remote-loader`, `i18n-integrity`, stores, route helpers) | [x] Passed |
| Effects (`packages/effects/*`) | `access`, `common-ui`, `hooks`, `layouts` | `19` test files (`api-component`, `csv`, `page`, `schema-sheet`, `secondary-sidebar`, `vxe-table`, hooks, layouts, `notification`) | [x] Passed |
| Host Workbench Core (`apps/workbench/src/`) | `adapter/`, `api/core/`, `components/common/`, `composables/`, `kernel/`, `layouts/vscode/`, `router/`, `store/`, `utils/` | `28` test files (`desktop`, `iam-security-hardening`, `workspace-create-sheet`, `gateway-token`, `titlebar-menubar`, `workbench-settings-dialog`, gates, stores) | [x] Passed |

## 3. Core Test Commands

```powershell
# Rust Core (sequential avoids secrets.rs env race)
cargo test --workspace --lib -- --test-threads=1

# Rust Schema Contract (stop running gateway first so operon.exe unlocks)
cargo test -p operon --test schema_contract

# Console Core only (122 test files, 738 tests passed; zero micro-apps)
pnpm --dir console exec vitest run --dom `
  packages/ `
  apps/workbench/src/adapter `
  apps/workbench/src/api `
  apps/workbench/src/components `
  apps/workbench/src/composables `
  apps/workbench/src/kernel `
  apps/workbench/src/layouts `
  apps/workbench/src/router `
  apps/workbench/src/store `
  apps/workbench/src/utils
```

## 4. Excluded From Core Tests

| Excluded Path | Role | Separate Command |
| :--- | :--- | :--- |
| `console/apps/browsers/` | `@operon/browsers` micro-app | `pnpm --dir console exec vitest run --dom apps/browsers` |
| `console/apps/tasks/` | `@operon/tasks` micro-app | `pnpm --dir console exec vitest run --dom apps/tasks` |
| `console/apps/chat/` | `@operon/chat` micro-app | `pnpm --dir console exec vitest run --dom apps/chat` |
| `console/apps/actions/` | `@operon/actions` micro-app | `pnpm --dir console exec vitest run --dom apps/actions` |
| `console/apps/workspaces/` | `@operon/workspaces` micro-app | `pnpm --dir console exec vitest run --dom apps/workspaces` |
| `console/apps/system/` | `@operon/system` micro-app | `pnpm --dir console exec vitest run --dom apps/system` |
| `console/apps/workbench/src/views/{dashboard,openapi}/` | Workbench dashboard views and OpenAPI view | `pnpm --dir console exec vitest run --dom apps/workbench/src/views` |
