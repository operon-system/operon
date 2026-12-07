---
id: SPEC-0303
title: Browser Settings and Host Protection Contract
status: implemented
updated: 2026-12-07
depends_on: [SPEC-0102, SPEC-0103, SPEC-0104, SPEC-0301]
---

# SPEC-0303: Browser Settings and Host Protection Contract

## Goal
Define the global `browser session` configuration contract at `/api/v1/browsers/settings` and the local host guardrails that keep antidetect isolation intact and prevent batch runs from crashing low-spec or high-core machines.

## Engine Identity and Readonly Scan Contract
- Fixed antidetect `browser driver`: Creating any `browser profile` locks its type to `"chromium"` (managed C++ Antidetect Chromium stored under `~/.operon/browser/runtimes/`). Settings and profile creation do not allow switching to stock Chrome, Edge, or Brave.
- Renamed schema (`CONSTRAINTS.md` S1, camelCase wire JSON):
  - `engine.type` (`"chromium"`, readonly/fixed in UI and rejected if non-`"chromium"`).
  - `engine.runtimeVersion`: optional installed version identifier inside `~/.operon/browser/runtimes/` (`null` uses the active `browser driver`). Changing this affects only sessions launched after the save.
  - `engine.headless`, `engine.userAgent`, `engine.extraFlags`: sanitized with `sanitize_startup_flags` (`CONSTRAINTS.md` M1).
  - `workspaceDefaults`: per-`workspace` map of default `browser profile` IDs (separated from `engine` fields, dropping the legacy `default_profile_id` string).
- Readonly host binary view: Binary scan data (`executablePath`, `installed`, `pinnedVersion`, `antidetectPatched`, plus `cpuCores` and `cpuThreads`) comes from readonly endpoints (`/api/v1/system/info` and `/api/v1/browsers/runtime`) rather than writable `BrowsersSettings`.

## Hardware Guardrails and Concurrency (`resources`)
Before spawning Chromium, `POST /api/v1/browsers/{id}/session` acquires an in-process admission lock (`launchStaggerMs`) so two simultaneous requests cannot race past limits, then evaluates `resources`:
- `cpuThreads` (`u32`, `0` = auto): Sets Chromium `--renderer-process-limit=<n>` clamped to `1..=host_logical_threads`. When `0`, uses `clamp(floor(host_logical_threads / 2), 1, 4)` so tabs stay responsive without locking the host OS.
- `maxConcurrentSessions` (`u32`, `0` = auto): Caps active `browser session` processes (`0` sets `min(floor(max(0, total_memory_mb - 2048) / 450), host_logical_threads * 2)`, minimum `1`). Exceeding the cap returns `429 Too Many Requests` with current counts.
- `minFreeMemoryMb` (`u32`, default `1024`, `0` disables): Samples `sysinfo` available memory. Refuses new launches (`429 Too Many Requests`) if `available_mb < minFreeMemoryMb + 350` startup headroom.
- `maxCpuPercent` (`u8`, default `90`, `0` disables): Samples host CPU usage across two short readings (`200ms` apart) to ignore instant OS spikes; blocks new spawns (`429 Too Many Requests`) while utilization stays at or above the limit.
- `launchStaggerMs` (`u32`, default `500`, max `10000`): Minimum interval between consecutive launches held under the admission lock so batch starts do not saturate disk I/O and CPU at once.
- `jsHeapLimitMb` (`u32`, `0` = Chromium default): Appends `--js-flags=--max-old-space-size=<mb>` to bound leaky pages during long runs.

## Optimization, Network, Grid, and Lifecycle Contracts
- `optimization`:
  - Antidetect-safe controls: `muteAudio` (`true`), `disableDevShmUsage` (`true`, applied on Linux hosts to prevent `/dev/shm` tab crashes), `diskCacheSizeMb` (`0` = Chrome default).
  - Headless/scraping controls (labeled in UI as fingerprint-altering): `blockImages` (`false`), headful `disableGpu` (`false`).
- `network`:
  - `proxyFailClosed` (`true`): Never falls back to direct egress if a profile proxy or `ProxyForwarder` bind fails.
  - `proxyProbeTimeoutSecs` (`10`, range `2..=60`).
  - `webrtcMode`: `"proxy_shielded"` (`--force-webrtc-ip-handling-policy=disable_non_proxied_udp`, default), `"disabled"`, or `"default"`.
  - `bypassList`: optional `--proxy-bypass-list` value merged while keeping loopback exemptions intact.
- `grid`: Window tiling matrix (`columns`, `rows`, `display`, `behavior`). Skipped when running `headless` and clamped inside display bounds.
- `lifecycle`:
  - `launchTimeoutSecs` (`30`, range `10..=120`): CDP endpoint readiness timeout.
  - `gracefulShutdownTimeoutSecs` (`5`, range `1..=30`): Wait window after close signal so cookies and storage flush before force-stopping the process tree.
  - `idleSessionTimeoutSecs` (`0` = disabled): Auto-stop window for idle sessions with no active `job` or CDP activity.
  - `autoClearCacheOnStop` (`false`): Removes volatile `Cache`, `Code Cache`, and `GPUCache` folders on stop while keeping `Cookies`, `Local Storage`, and `IndexedDB`.

## SSOT and Verification
- **Rust Schema & Admission:** `BrowsersSettings` (`crates/cli/src/core/models/settings.rs`), `POST /api/v1/browsers/{id}/session` (`crates/cli/src/api/handlers/browsers/session.rs`), `BrowserLauncher` (`crates/browser/src/launcher.rs`).
- **REST & SDK:** `GET`/`PUT`/`PATCH /api/v1/browsers/settings` in `@operon/sdk` (`client.browsers.settings`), `/api/v1/system/info` (`cpuCores`, `cpuThreads`).
- **UI & Checks:** `BrowserSettingsSheet` (`console/apps/browsers/`); verified by `node scripts/local-ci.mjs glossary`, `node scripts/local-ci.mjs core`, and `node scripts/local-ci.mjs console`.
