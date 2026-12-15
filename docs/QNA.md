# Operon Q&A (100% Local-only Scope)

This document answers common questions across all active modules of Operon in its current **100% local** scope. Remote account auth and remote data sync are out of scope.

For deep workspace rules and micro-app scope boundaries, see [`WORKSPACE_QNA.md`](WORKSPACE_QNA.md).

---

## A. Architecture & Local-only Runtime

### Q1. What is Operon and how do its parts work together local-only?
Operon runs completely on one local machine:
- **Gateway gateway (`opn gateway`)**: Local HTTP and SSE service on port `8765` backed by local SQLite storage and Rust automation crates (`kernel`, browser manager, proxy forwarder, secret store).
- **Web Console & Desktop (`console`, `opn web`, `opn desk`)**: Vue 3 `host shell` and micro-app pages (or Tauri v2 `desktop` wrapper) communicating directly with `:8765/api/v1`.
- **CLI (`opn`) & MCP (`opn mcp`)**: Terminal interface for scripting and local JSON-RPC 2.0 `mcp server` over stdio for IDEs and AI assistants.

### Q2. Where does Operon store local state, browser files, and logs?
All runtime files live under `~/.operon/`:
- `~/.operon/data/`: Local SQLite database and encrypted local state.
- `~/.operon/browser/runtimes/`: Downloaded patched Chromium `browser driver` binaries.
- `~/.operon/browser/profiles/`: Persistent Chromium user data directories per `browser profile`.
- `~/.operon/gateway/`: Per-boot `gateway.token` and runtime PID/socket metadata.
- `~/.operon/logs/`: Gateway runtime logs and `~/.operon/logs/ci/` output from `scripts/local-ci.mjs`.

### Q3. Are remote accounts or remote devices active in this build?
No. Operon runs **100% local**:
- Browser profile archives stay on local disk.
- Remote sign-in, remote pairing, remote locks, and remote task claims are out of scope.
- The local `mcp server` returns `mode: "local"` and exposes no remote identity tools.

### Q4. How does the `host shell` communicate with the local `gateway`?
The frontend connects over HTTP REST endpoints under `/api/v1/*` and receives live push updates over Server-Sent Events at `/api/v1/events`. Developers can inspect interactive API docs at `/swagger-ui/` or download the OpenAPI JSON at `/api-docs/openapi.json`.

### Q5. How does database reset work (`db-reset`)?
You can reset local SQLite state through `POST /api/v1/system/db/reset` (or development scripts described in [`CONTRIBUTING.md`](../CONTRIBUTING.md)). Because Operon runs local-only, resetting only clears local state under `~/.operon/` and affects no external service.

---

## B. Workspaces & Isolation

### Q6. How does a `workspace` isolate data in local-only mode?
Each `workspace` partitions resources in local SQLite (`browser profile`, `proxy`, `task`, `workflow`, `job`, and `secret` scoping). See Q1–Q3 in [`WORKSPACE_QNA.md`](WORKSPACE_QNA.md) for the full entity table.

### Q7. How do I list, create, switch, rename, or delete a `workspace`?
- **CLI**: `opn workspace list`, `opn workspace current`, `opn workspace create`, `opn workspace switch`, `opn workspace delete`.
- **API**: `GET/POST /api/v1/system/workspaces`, `PATCH/DELETE /api/v1/system/workspaces/{id}`, `POST /api/v1/system/workspaces/switch`, `POST /api/v1/system/workspaces/migrate`.
- **Console UI**: Navigate to `/workspaces`.

### Q8. What happens to open `browser session` runs when I switch `workspace`?
Switching the active `workspace` updates the workspace context across the `host shell` and CLI without forcing a hard kill on unrelated running Chromium processes; each `workspace` keeps its own filtered view and `default` profile pointer.

### Q9. What rules must new features follow for `workspace` isolation?
All UI lists, API mutations, SSE event payloads, and local persistence helpers must follow the seven cross-cutting principles in [`WORKSPACE_QNA.md`](WORKSPACE_QNA.md#seven-cross-cutting-principles).

---

## C. Browser Drivers, Profiles & Sessions

### Q10. What is a `browser driver` and how do I manage versions?
A `browser driver` is a downloadable patched Chromium binary stored under `~/.operon/browser/runtimes/`. Drivers install at the machine level, while each `browser profile` picks its own driver version (`runtimeVersion`) or follows the active LTS release.
- **CLI**: `opn browser install`, `opn browser search`, `opn browser list`, `opn browser use`, `opn browser clean`, `opn browser status`, `opn browser path`.
- **API**: `GET /api/v1/browsers/drivers`, `POST /api/v1/browsers/drivers/{version}/install`, `POST /api/v1/browsers/drivers/{version}/use`, `DELETE /api/v1/browsers/drivers/{version}`.
- **Console UI**: `/browsers/drivers`.

### Q11. How do I create, clone, inspect, move, restore, or delete a `browser profile`?
- **Create / Edit / Delete**: `GET/POST /api/v1/browsers`, `GET/PUT/PATCH/DELETE /api/v1/browsers/{id}`, `POST /api/v1/browsers/batch/delete`, `POST /api/v1/browsers/auto-detect`, `POST /api/v1/browsers/import-csv`.
- **Clone & Move**: `POST /api/v1/browsers/{id}/clone` and `POST /api/v1/browsers/{id}/move`.
- **Trash & Restore**: Soft-deleted profiles appear at `GET /api/v1/browsers/trash` and recover via `POST /api/v1/browsers/{id}/restore`.
- **Stealth Inspect**: `POST /api/v1/browsers/{id}/inspect`.

### Q12. How do `preset` templates and `fingerprint` settings work?
A `preset` (`BrowserPreset`, listed at `GET /api/v1/browsers/presets`) supplies curated User-Agent, hardware concurrency, memory, and screen defaults. Each `browser profile` stores a deterministic `fingerprint` (`FingerprintConfig`) so launches stay consistent across sessions.

### Q13. How do `browser session` start, stop, `cdp`, and `set-default` work?
- **Start / Stop**: `POST /api/v1/browsers/{id}/start`, `POST/DELETE /api/v1/browsers/{id}/session`, `DELETE /api/v1/browsers/sessions`, or `opn browser launch`, `opn browser ps`, `opn browser stop`, `opn browser verify`.
- **CDP Endpoint**: Running sessions expose a Chrome DevTools Protocol WebSocket `wsUrl` (`cdp`) for automation tools.
- **Default Profile**: `POST /api/v1/browsers/{id}/set-default` marks the primary profile in the active `workspace`.

### Q14. How do `cookie` export/import and `extension` sideloading work?
- **Cookies**: Export JSON or Netscape format at `GET /api/v1/browsers/{id}/cookies` (`opn browser cookies export`) and import via `POST /api/v1/browsers/{id}/cookies/import` (`opn browser cookies import`).
- **Extensions**: Load unpacked extensions or update attached extensions via `POST/PUT /api/v1/browsers/{id}/extensions` and `opn browser ext`.

### Q15. Why are certain Chromium startup flags blocked?
To uphold [`CONSTRAINTS.md`](../CONSTRAINTS.md), Operon checks custom browser startup arguments against a flag blocklist (`SPEC-0301`) and rejects unsafe sandbox-disabling or security-bypass flags.

### Q16. Does a `browser profile` keep local activity history?
Yes. Local profile lifecycle events are stored per profile in SQLite and exposed through `GET/DELETE /api/v1/browsers/{id}/activity`.

---

## D. Browser Settings & Grid Layout

### Q17. What settings live under `/api/v1/browsers/settings`?
Global operational defaults grouped in two tabs in Browser Settings (`SPEC-0303`):
- **Before launch (`engine` / `resources` / `grid` / `network` / `optimization`):** Default headless flag, host concurrency/RAM/CPU launch caps, Window Grid Matrix + auto-recycle + CDP bounds, WebRTC policy + proxy fail-closed rule, renderer CPU threads, V8 JS heap cap, fallback User-Agent, sanitized CLI flags, bypass list, disk cache cap, mute audio, Linux `/tmp` shared memory, image blocking, and headful GPU disable.
- **After launch (`lifecycle` / `network`):** CDP launch timeout, proxy probe timeout, idle auto-stop, graceful shutdown cookie-flush wait, and volatile cache cleanup on stop (keeping cookies intact).

Driver version selection belongs to each `browser profile`, not Browser Settings.

### Q18. How do I read or update browser settings?
Use `GET/PUT/PATCH /api/v1/browsers/settings` or `opn browser config`. Settings persist locally in SQLite and apply immediately to subsequent launches.

### Q19. How are WebRTC protection and window `grid` layout handled?
WebRTC policy modes prevent local IP leaks during WebRTC negotiation, while `grid` settings calculate window positions across the screen when multiple `browser session` windows open side by side.

---

## E. Proxies & Proxy Pool

### Q20. Which `proxy` protocols are supported in the `proxy pool`?
Operon supports `HTTP`, `HTTPS`, and `SOCKS5` endpoints saved in the workspace-scoped `proxy pool` (`/api/v1/proxies`).

### Q21. Why does Operon run a local `ProxyForwarder`?
Chromium does not reliably pass upstream proxy credentials headless or across profiles without interactive prompts. `ProxyForwarder` starts a local unauthenticated HTTP or SOCKS5 bridge bound on localhost that injects upstream credentials automatically for each `browser session`.

### Q22. How do I import or probe proxies?
- **Batch Import**: `POST /api/v1/proxies/batch-import` (plus single create/edit/delete on `/api/v1/proxies` and `/api/v1/proxies/{id}`).
- **Health Probe**: `POST /api/v1/proxies/{id}/probe` for saved pool entries, or `POST /api/v1/browsers/proxy/probe` to test an inline proxy string.

### Q23. How do I unbind a `proxy` from a `browser profile`?
Update the profile's proxy assignment or call `POST /api/v1/browsers/{id}/unbind` to detach a shared pool `proxy`.

---

## F. Tasks, Workflows, Schedules & Runs

### Q24. How do `task`, `workflow`, `schedule`, and `job` differ?
Per [`GLOSSARY.json`](../GLOSSARY.json):
- `task`: Active saved work item in SQLite linked to a `workspace` and optionally one `browser profile`.
- `workflow`: Future automation flow graph run against a `browser session` (currently deferred, separate from CI checks).
- `schedule`: Future timed plan defining when tasks run (currently deferred).
- `job`: Schema-ready run record created from a `task` or `workflow` (`workflow` runner playback deferred per `SPEC-0302`).

### Q25. How do I manage tasks through API and Console UI?
- **Console UI**: `/tasks` page.
- **API**: `GET/POST /api/v1/tasks`, `PATCH/DELETE /api/v1/tasks/{id}`, `POST /api/v1/tasks/bulk`, `POST /api/v1/tasks/batch/delete`.

### Q26. How do I track runs and step outputs?
Live and historical runs appear under the `/actions` micro-app (run list and detail views), updating in real time over `/api/v1/events` SSE.

### Q27. Does `job` claiming use remote locks?
No. Everything runs locally on your machine. Remote job leases and remote device heartbeats are out of scope.

---

## G. Local Secrets & Security

### Q28. How does the `gateway token` protect local `:8765` HTTP routes?
Every `gateway` boot generates a bearer token at `~/.operon/gateway/gateway.token`. All `/api/v1/*` routes pass through `require_gateway_auth`, and CORS strictly allows only localhost origins, `tauri://`, `chrome-extension://`, and `moz-extension://`.

### Q29. How does the local encrypted `secret` store work?
Operon stores local credentials encrypted with **AES-256-GCM** on disk without requiring external Vault servers:
- **CLI**: `opn secret init`, `opn secret set`, `opn secret list`, `opn secret rm`, `opn secret path`.
- **API**: `GET /api/v1/secrets`, `GET/POST /api/v1/secrets/credentials`, `DELETE /api/v1/secrets/credentials/{name}`.

### Q30. What security and architecture rules does `CONSTRAINTS.md` enforce?
[`CONSTRAINTS.md`](../CONSTRAINTS.md) defines hard gates for process isolation (each `browser profile` keeps isolated user data), local-first storage under `~/.operon/`, encrypted secrets, zero hidden fallbacks (`shim` / `schema drift` checks), and glossary/CI verification before merge.

### Q31. Why does the app use local auth only?
This release ships strictly as an local-only single-node application. Authentication uses the local `gateway token`, and data isolation uses local SQLite `workspace` scoping.

---

## H. Console, Desktop, CLI, OpenAPI & MCP

### Q32. Which routes exist in the Web Console (`opn web`) and `desktop` (`opn desk`)?
Active micro-app and system routes:
- `/browsers` (`index`, `drivers`)
- `/tasks`, `/workspaces`, `/secrets`, `/access-tokens`
- `/actions` (`runs`, `runs/:runId`), `/chat`, `/system/overview`

### Q33. What top-level commands does the `opn` CLI provide?
- User-facing: `gateway` (`start`, `stop`, `restart`, `status`, `logs`, `probe`, `export-openapi`, `config`), `browser`, `workspace`, `secret`, `web`, `update`, `version`.
- Internal / hidden tooling: `desk`, `mcp`, `schema`, `env`.

### Q34. How do OpenAPI and `@operon/sdk` prevent `schema drift`?
`crates/cli` exposes `/api-docs/openapi.json` and `opn gateway export-openapi` writes `crates/cli/openapi.json`. The TypeScript `OperonClient` (`@operon/sdk`) is generated from that schema so frontend and gateway types stay aligned.

### Q35. Which tools does `opn mcp` expose to IDEs and AI assistants?
The local JSON-RPC 2.0 stdio `mcp server` ([`SPEC-0402`](specs/04-surfaces-tooling/02-mcp-server.md)) exposes four local tools:
- `status`: Local runtime mode (`mode: "local"`), `gateway` health (`:8765`), and `browser driver` status.
- `browser_status`: Installed `browser driver` versions, active version, paths, and disk usage.
- `tree`: Project directory tree scan (`depth` `3` default, max `10`).
- `logs_read`: Reads `~/.operon/logs/` (`source`: `ci` or `gateway`, with filters and `tail` `1`–`500`).

Remote identity tools are not present in the local MCP dispatcher.

---

## I. Local CI, Logs & Troubleshooting

### Q36. How do I inspect logs, system metrics, processes, and CI runs?
- **CLI**: `opn gateway logs`
- **Console UI**: `/system`
- **API**: `/api/v1/system/metrics`, `/api/v1/system/info`, `/api/v1/system/ci-logs`, `/api/v1/system/ci-run`, `/api/v1/system/processes`.

### Q37. How do I run local CI and glossary checks?
- **Full local CI**: Run `scripts/local-ci.mjs` across suites (`core`, `console`, `docker`, `glossary`, `vscode`). Logs save to `~/.operon/logs/ci/`.
- **Glossary & Simple English lint**: Run `node scripts/check-glossary.mjs` to check project docs and `console` `en-US` strings against [`GLOSSARY.json`](../GLOSSARY.json).

### Q38. What should I check first if the `gateway`, `browser driver`, or `console` fails to connect?
1. Run `opn gateway status` and `opn gateway probe` to confirm `:8765` is up and `~/.operon/gateway/gateway.token` exists.
2. Read recent errors using `opn gateway logs` or the MCP `logs_read` tool (`errors_only: true`).
3. Verify an installed Chromium binary exists via `opn browser status` or `browser_status`.
