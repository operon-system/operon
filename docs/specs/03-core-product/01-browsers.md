---
id: SPEC-0301
title: Antidetect Browser Core Engine, Proxy Pool, CDP Sandbox & Workspace Sync
status: implemented
updated: 2026-12-02
depends_on: [SPEC-0102, SPEC-0103, SPEC-0104, SPEC-0202, SPEC-0203]
---

# SPEC-0301: Antidetect Browser Core, Proxy Pool, CDP Sandbox & Workspace Sync

## 1. Goal & Architectural Boundary

Provide a local-first antidetect browser core built around isolated `browser profiles`, patched `browser driver` binaries, authenticated `proxy` tunnels, portable cookie I/O, and Chrome DevTools Protocol (CDP) `browser sessions`.

> Browser Core Contract (Non-Goals):
> - Operon owns driver setup, hardware fingerprint isolation, proxy transport, profile state persistence and sync, and CDP transport.
> - External clients (Playwright, Puppeteer, Selenium, Python, Node.js, Go, or AI agents) connect directly over Chromium CDP (`wsUrl`) and own all page interaction, DOM scripting, and scheduling.
> - Visual Directed Acyclic Graph (DAG) workflow builders, cron schedulers, DOM automation Domain-Specific Languages (DSLs), and forced built-in extensions remain out of scope.

---

## 2. Plane Ownership

| Component | Ownership | Responsibilities |
| :--- | :--- | :--- |
| [`crates/browser`](../../../crates/browser/src/lib.rs) | Standalone OS, File & Process Library | `browser driver` resolution/download, `BrowserProfile` hardware presets, `ProxyProbe`, `ProxyForwarder`, `BrowserLauncher`, `BrowserManager`, portable `cookies` codec, `ProfilePacker` (`.tar.zst` + SHA-256). No SQLite, UI, or Cloud SDK dependencies. |
| [`crates/cli`](../../../crates/cli/src/api/routes.rs) | Local `daemon` (`:8765`) & `opn` CLI | SQLite WAL pool (`crates/cli` sole owner), `workspace` isolation, REST & SSE APIs guarded by `SPEC-0103` bearer auth ([`browsers/`](../../../crates/cli/src/api/handlers/browsers/mod.rs)), `opn browser` CLI, and Supabase lock/snapshot sync. |
| [`supabase/`](../../../supabase/migrations/20261101000002_operon.sql) | Cloud Control Plane | Multi-`workspace` RLS tables (`operon.proxies`, `operon.browser_profiles`, `operon.active_sessions`, `operon.devices`), `public.*` RPCs, and `browser-profiles` private Storage bucket. |
| [`console/apps/browsers`](../../../console/apps/browsers/package.json) | Micro-App UI (`/browsers/index`) | `host shell` micro-app scoped to active `kernel.workspace`, driving Profiles, Proxy Pool, Live Sessions, Drivers, and Trash views exclusively over `daemon :8765` + SSE. |

---

## 3. Antidetect `browser driver` & Consistent Fingerprints

### 3.1 Driver Resolution
- Downloaded binaries live under `~/.operon/browser/runtimes/` (active version saved in `~/.operon/browser/browser.json`).
- Resolution order: configured active name → exact `(v)<active_version>` → non-vanilla manifest match → `stealth` LTS (`148.0.7778.215`) → any installed non-vanilla build.
- Fallback and auto-download (`downloader.rs`): If no antidetect `browser driver` exists, Windows uses host Scoop Chromium (`%USERPROFILE%\scoop\apps\chromium\current\chrome.exe`) if present, or downloads the `stealth` LTS runtime.
- Active or in-use `browser driver` deletion (`DELETE /api/v1/browsers/drivers/{version}`) returns `409 Conflict`.

### 3.2 Consistent Hardware Presets (`BrowserPreset`)
To prevent mismatched browser fields (for example, macOS User-Agent paired with Windows platform or invalid core/RAM pairs), `browser profiles` support curated presets:
- Standard presets: `win11_chrome_148`, `win10_chrome_148`, `macos_arm_chrome_148`, `linux_x64_chrome_148`.
- Generating or applying a preset sets matching values for `os_platform`, `os_version`, `hardware_concurrency`, `device_memory_gb`, `screen_width`, `screen_height`, `device_pixel_ratio`, and `user_agent`.
- Sandbox flag guards: Custom `startupFlags` must start with `-` and reject sandbox bypasses (`--no-sandbox`, `--disable-web-security`, `--user-data-dir`, `--remote-debugging-port`, `--load-extension`).
- Extension isolation: New `browser profiles` default to `extensions: []`. They load user-registered extensions only and zero forced built-in extensions.

### 3.3 WebRTC & Leak Protection
- **`proxy_shielded` (default when proxied):** Passes `--disable-non-proxied-udp` so UDP WebRTC traffic cannot bypass the configured proxy.
- **`disabled`:** Passes `--webrtc-ip-handling-policy=disable_non_proxied_udp` alongside `--enforce-webrtc-ip-permission-check` to strip host interface enumeration.
- **`default`:** Leaves Chromium default WebRTC behavior untouched (only intended for direct / non-proxied local runs).

---

## 4. Authenticated Proxy Tunneling & Proxy Pool

### 4.1 Proxy Pool
- Workspaces maintain reusable `proxy` definitions stored locally in SQLite (`proxies` table) and in Supabase (`operon.proxies`).
- Supported schemes: `http://`, `https://`, `socks5://`, `socks5h://` (with optional `username` & `password`).
- Supports bulk import (`host:port`, `host:port:user:pass`, or full URI lines) and pre-flight probing via `ProxyProbe` (latency `rtt_ms`, `egress_ip`, ISO `country_code`, Cloudflare `colo`).
- A `browser profile` resolves its effective proxy in priority order:
  1. Per-session launch override (`StartBrowserSessionRequest.proxy`)
  2. Profile inline `proxy` URI
  3. Linked Pool record (`proxy_id -> proxies`)

### 4.2 Local `ProxyForwarder` (Automatic Upstream Auth)
Standard Chromium does not accept `username:password` on `--proxy-server` without showing an interactive auth prompt that blocks headless/CDP runs.
- Whenever the resolved upstream proxy contains credentials, `BrowserManager` starts a session-scoped async TCP bridge on `127.0.0.1:0` (`ProxyForwarder`):
  - **Upstream HTTP/HTTPS:** Exposes a local unauthenticated HTTP proxy to Chromium (`--proxy-server=http://127.0.0.1:<local_port>`) and injects `Proxy-Authorization: Basic <b64>` on upstream `CONNECT` tunnels and plain requests.
  - Upstream SOCKS5 / SOCKS5H: `ProxyForwarder` exposes unauthenticated SOCKS5 (`METHOD 0x00`) to Chromium on `127.0.0.1:<local_port>`. It authenticates upstream via RFC 1928 and RFC 1929 (`0x02` username/password) and keeps hostname ATYP `0x03` for `socks5h://`.
- Lifecycle and Security: `ProxyForwarder` shuts down when the `browser session` closes or stops. All logs and Chromium CLI argument lists hide credentials.

---

## 5. CDP `browser session` Contract (External Client Interface)

### 5.1 Launch and Idempotency
- `POST /api/v1/browsers/{id}/start` (and `POST /api/v1/browsers/{id}/session`) accepts optional `StartBrowserSessionRequest` overrides: `headless`, `startUrl`, `startupUrls`, `proxy`, `viewport`, `args`.
- Per-profile mutex (`get_browser_launcher_lock`): Serializes concurrent starts on the same profile. If an OS PID tracked in `browser_registry` is still alive, `daemon` returns the existing `{ browserId, pid, debuggingPort, wsUrl, userDataDir, proxyForwardPort }` safely (idempotent).
- CLI machine contract (`opn browser launch <id> --cdp --json`): Prints a JSON object on stdout containing `{ browserId, pid, debuggingPort, wsUrl, userDataDir }` for `playwright.chromium.connectOverCDP(wsUrl)` or `puppeteer.connect({ browserWSEndpoint: wsUrl })` (note: standalone launch also prints the summary card to stdout).
- Process Tree Cleanup: Processes start via `command-group` (`Drop` and explicit stop) so `daemon` stops orphan child processes on exit or crash.

### 5.2 Quick Check
- `POST /api/v1/browsers/{id}/inspect` (body `{ target: "iphey" | "sannysoft" | "browserscan" }`) opens the `browser profile` to a test page. Users can make sure that the fingerprint and `proxy` work in one click.

---

## 6. Portable Cookie Import and Export

Chromium encrypts local SQLite `Default/Network/Cookies` with OS keys (Windows Data Protection API (DPAPI) or macOS Keychain). Therefore, Operon imports and exports cookies through Chromium's runtime CDP `Network` API:
- Formats: Chrome/Playwright-compatible JSON array and Netscape `cookies.txt`.
- Live session: Connects over the running session's `wsUrl` (`Network.getAllCookies` / `Network.setCookies`).
- Offline profile (`Temporary Headless CDP Session`): Under the profile lock, `daemon` starts headless Chromium on `user_data_dir` at `about:blank` and calls `Network.getAllCookies` or `Network.setCookies`. It then exits and removes temporary lock files so native cookie encryption stays intact.
- **API & CLI:**
  - `GET /api/v1/browsers/{id}/cookies?format=json|netscape`
  - `POST /api/v1/browsers/{id}/cookies/import`
  - `opn browser cookies export|import <id>`

---

## 7. Profile Lifecycle: Clone, Trash & Purge

### 7.1 Workspace Isolation
- **Workspace Isolation:** Linked `task.workspace_id` must match `browser_profile.workspace_id` (`409 Conflict` otherwise).
- `POST /api/v1/browsers/{id}/move` unlinks tasks in other workspaces (`tasks.browser_id = NULL`, `SPEC-0302`).

### 7.2 Soft Delete (Trash) & Restore
- **`DELETE /api/v1/browsers/{id}`** defaults to **Soft Delete**: sets `deleted_at = now()`, hides the profile from default lists/queries, and preserves the `~/.operon/browser/profiles/<id>` disk sandbox intact.
- **`GET /api/v1/browsers/trash`** lists trashed profiles in the active workspace.
- `POST /api/v1/browsers/{id}/restore` clears `deleted_at` with full local state intact.
- Permanent Purge (`DELETE /api/v1/browsers/{id}?permanent=true` or `POST /api/v1/browsers/batch/delete` with `permanent: true`): Removes local DB record (triggering `ON DELETE SET NULL` on `tasks`/`jobs`) and deletes local folder and `.tar.zst`/`.zip` archives (`cleanup_profile_disk`). Purge does not delete remote snapshot objects.
- Deleting a running `browser profile` returns `409 Conflict` unless `?force=true` stops the `browser session` first. `POST /api/v1/browsers/{id}/move` rejects `?force=true` and always returns `409 Conflict` while running.

---

## 8. Cloud Workspace Run Lock and Snapshot Sync

### 8.1 Distributed Device Run Lock
- This lock applies when launching or stopping a `browser profile` in a Cloud `workspace` while the `device` holds valid Cloud credentials.
- Start: Calls `public.acquire_browser(p_browser_id, p_device_id, p_device_token)`. If another device holds the lock (`locked_by_device_id != self`), `daemon` rejects launch with `409 Conflict` including `{ lockedByDeviceId, lockedAt }`.
- Stop: Graceful stop (`force != true`) releases the lock via `public.release_browser(...)` after optional snapshot upload.
- Force Unlock (`POST /api/v1/browsers/{id}/unlock`): Calls `public.force_unlock_browser` (requires `operon:browser_profiles:manage` permission in Supabase) to recover profiles stuck locked after another machine crashed.

### 8.2 Compressed Snapshot Sync (`ProfilePacker` and `browser-profiles`)
- Uses `ProfilePacker` (Zstd `.tar.zst` and `DEFAULT_PROFILE_IGNORE` skipping temporary Chromium cache files and `SHA-256` digest).
- Storage object path in private Supabase bucket `browser-profiles`: `<workspace_id>/<profile_id>.tar.zst`, enforced by Storage RLS (`public.is_workspace_member`).
- Hash-deduplicated Sync: Before pulling a remote archive on browser start (`launch_browser_session`), `daemon` compares local and Cloud `storage_hash` and skips the download if they match. `POST /api/v1/browsers/{id}/sync` with `direction: "pull"` downloads without comparing hashes.
- In [`20261101000002_operon.sql`](../../../supabase/migrations/20261101000002_operon.sql), `public.list_browsers` and `public.acquire_browser` exclude `deleted_at IS NOT NULL` rows and preserve proxy `username:password` credentials when resolving linked `operon.proxies` records for authorized devices.

---

## 9. Interfaces, Events & Verification

- **Daemon REST API (`:8765`, mirrored in [`openapi.json`](../../../crates/cli/openapi.json)):**
  - Profiles: `/api/v1/browsers`, `/api/v1/browsers/presets`, `/api/v1/browsers/trash`, `/api/v1/browsers/auto-detect`, `/api/v1/browsers/proxy/probe`, `/api/v1/browsers/batch/delete`, `/api/v1/browsers/sessions` (`DELETE`), `/api/v1/browsers/import-csv`, plus per-profile `/{id}`, `/{id}/clone`, `/{id}/move`, `/{id}/unbind`, `/{id}/restore`, `/{id}/start`, `/{id}/session`, `/{id}/inspect`, `/{id}/cookies`, `/{id}/cookies/import`, `/{id}/sync`, `/{id}/unlock`, `/{id}/set-default`, `/{id}/extensions`
  - Proxy Pool: `/api/v1/proxies`, `/api/v1/proxies/batch-import`, `/api/v1/proxies/{id}`, `/api/v1/proxies/{id}/probe`
  - Drivers: `/api/v1/browsers/drivers*`
- **SSE Events (`/api/v1/events`):** `browser_changed`, `browser_online`, `browser_offline`, `proxy_changed`, `driver_download_progress`, `workspace_switched`.
- **Console UI (`/browsers/index`):** Tabs for `Profiles`, `Proxy Pool`, `Live Sessions`, `Drivers`, and `Trash`, with full `en-US` & `vi-VN` localization in [`console/apps/browsers/`](../../../console/apps/browsers/package.json).
- **Required Verification Gates:**
  - `node scripts/local-ci.mjs glossary --no-cache`
  - `node scripts/local-ci.mjs core --no-cache` (`fmt`, `clippy -D warnings`, `cargo test` including `ProxyForwarder`, Cookie codec, Preset & API route tests)
  - `node scripts/local-ci.mjs console --no-cache` + `pnpm --dir console test:e2e`
