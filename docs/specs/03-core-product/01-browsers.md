---
id: SPEC-0301
title: Antidetect Browser Core Engine, Proxy Pool, CDP Sandbox & Workspace Sync
status: implemented
updated: 2026-12-07
depends_on: [SPEC-0102, SPEC-0103, SPEC-0104, SPEC-0202, SPEC-0203]
---

# SPEC-0301: Antidetect Browser Core, Proxy Pool, CDP Sandbox & Workspace Sync

## 1. Goal and Boundary

Operon provides a local-first antidetect browser core built around isolated `browser profile` folders, patched `browser driver` binaries, authenticated `proxy` tunnels, portable `cookie` I/O, and Chrome DevTools Protocol (CDP) `browser session` endpoints.

Operon owns driver resolution, `fingerprint` isolation, proxy transport, profile state persistence, and `cdp` transport. External clients (Playwright, Puppeteer, Selenium, or AI agents) connect over `wsUrl` and own all page DOM scripting and `schedule` logic.

## 2. Plane Ownership

| Component | Path | Owns |
| :--- | :--- | :--- |
| Rust Browser Core | [`crates/browser`](../../../crates/browser/src/lib.rs) | `browser driver` resolution/download, `BrowserPreset`, `ProxyProbe`, `ProxyForwarder`, `BrowserLauncher`, `BrowserManager`, `cookie` codec, `ProfilePacker` (`.tar.zst` + SHA-256). |
| Local `daemon` and CLI | [`crates/cli`](../../../crates/cli/src/api/routes.rs) | SQLite WAL pool (`crates/cli` sole owner), `workspace` isolation, `:8765` routes guarded by `SPEC-0103`, `opn browser` CLI, and optional snapshot sync. |
| Cloud Storage Schema | [`supabase/`](../../../supabase/migrations/20261101000002_operon.sql) | Multi-`workspace` RLS tables (`operon.proxies`, `operon.browser_profiles`, `operon.active_sessions`, `operon.devices`) and private `browser-profiles` bucket. |
| Console UI | [`console/apps/browsers`](../../../console/apps/browsers/package.json) | `micro-app` (`/browsers/index`) scoped to active `kernel.workspace` for Profiles, Proxy Pool, Live Sessions, Drivers, and Trash. |

## 3. Drivers, Presets, and Leak Protection

1. Drivers live under `~/.operon/browser/runtimes/` and active version state lives in `~/.operon/browser/browser.json`. Resolution checks configured active name, exact `(v)<active_version>`, non-vanilla manifest match, `stealth` LTS (`148.0.7778.215`), or any installed non-vanilla build. If none exist, `downloader.rs` uses Windows Scoop Chromium when present or downloads `stealth` LTS. Deleting an active `browser driver` returns `409 Conflict`.
2. Curated `preset` names (`win11_chrome_148`, `win10_chrome_148`, `macos_arm_chrome_148`, `linux_x64_chrome_148`) populate consistent `os_platform`, `os_version`, `hardware_concurrency`, `device_memory_gb`, screen dimensions, `device_pixel_ratio`, and `user_agent`.
3. Custom `startupFlags` must start with `-` and cannot include `--no-sandbox`, `--disable-web-security`, `--user-data-dir`, `--remote-debugging-port`, or `--load-extension`. New profiles default to `extensions: []`.
4. WebRTC modes pass `--disable-non-proxied-udp` (`proxy_shielded`, default with proxy), `--webrtc-ip-handling-policy=disable_non_proxied_udp` plus `--enforce-webrtc-ip-permission-check` (`disabled`), or Chromium defaults (`default`).

## 4. Authenticated Proxy Pool and ProxyForwarder

Each `workspace` stores reusable `http://`, `https://`, `socks5://`, and `socks5h://` entries in SQLite (`proxies`) with optional `username` and `password`, bulk line import, and `ProxyProbe` checks (`rtt_ms`, `egress_ip`, `country_code`, `colo`). Launch priority is: per-session override, profile inline `proxy`, then linked `proxy_id`.

When an upstream `proxy` uses credentials, `BrowserManager` starts a session-scoped `ProxyForwarder` on `127.0.0.1:0` so Chromium never shows an auth popup. HTTP/HTTPS upstreams inject `Proxy-Authorization: Basic` headers. SOCKS5 upstreams authenticate via RFC 1928 and RFC 1929 (`0x02`) while keeping hostname ATYP `0x03` for `socks5h://`. `ProxyForwarder` stops when the `browser session` closes, and logs hide credentials.

## 5. CDP Contract, Quick Check, and Cookies

`POST /api/v1/browsers/{id}/start` and `/session` accept `headless`, `startUrl`, `startupUrls`, `proxy`, `viewport`, and `args`. `get_browser_launcher_lock` serializes concurrent launches so active OS PIDs return the existing `{ browserId, pid, debuggingPort, wsUrl, userDataDir, proxyForwardPort }` payload. `opn browser launch <id> --cdp --json` outputs `{ browserId, pid, debuggingPort, wsUrl, userDataDir }`. Child processes run inside `command-group`.

`POST /api/v1/browsers/{id}/inspect` opens `{ target: "iphey" | "sannysoft" | "browserscan" }` to make sure that the `fingerprint` and `proxy` work.

Because Chromium encrypts cookie files with OS keys, cookie import and export use CDP `Network.getAllCookies` and `Network.setCookies` over `wsUrl` (or a temporary headless session at `about:blank` when offline) in Chrome JSON or Netscape format via `/api/v1/browsers/{id}/cookies*` and `opn browser cookies export|import <id>`.

## 6. Lifecycle, Isolation, and Cloud Sync

1. Linked `task.workspace_id` must match `browser_profile.workspace_id` (`409 Conflict` otherwise). `POST /api/v1/browsers/{id}/move` updates cross-workspace task links (`SPEC-0302`) and returns `409 Conflict` when running.
2. `DELETE /api/v1/browsers/{id}` sets `deleted_at = now()` while keeping `~/.operon/browser/profiles/<id>`. `GET /api/v1/browsers/trash` and `POST /api/v1/browsers/{id}/restore` list and restore soft-deleted items. Adding `?permanent=true` removes DB rows and local folders/archives (`cleanup_profile_disk`). Deleting a running profile returns `409 Conflict` without `?force=true`.
3. Optional Cloud sync acquires `public.acquire_browser` on start (`409 Conflict` when locked by another `device`), releases via `public.release_browser` on stop, recovers via `/unlock`, and deduplicates `<workspace_id>/<profile_id>.tar.zst` downloads using `storage_hash` and `ProfilePacker` (`SHA-256`).

## 7. Interfaces and Verification

Rest endpoints under `/api/v1/browsers*`, `/api/v1/browsers/settings` ([`SPEC-0303`](03-browser-settings.md)), `/api/v1/proxies*`, and `/api/v1/browsers/drivers*` are mirrored in [`openapi.json`](../../../crates/cli/openapi.json). SSE `/api/v1/events` emits `browser_changed`, `browser_online`, `browser_offline`, `proxy_changed`, `driver_download_progress`, `settings_updated`, and `workspace_switched`.

```bash
node scripts/local-ci.mjs glossary --no-cache
node scripts/local-ci.mjs core --no-cache
node scripts/local-ci.mjs console --no-cache
```
