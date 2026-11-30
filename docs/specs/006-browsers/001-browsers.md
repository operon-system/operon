---
id: BROWSERS-001
title: Browser Profiles, Antidetect Runtime & Console UI
status: implemented
updated: 2026-11-30
depends_on: [KERNEL-001, WORKSPACE-001]
related_adrs: [ADR-0001, ADR-0004]
---

# BROWSERS-001: Browser Profiles, Antidetect Runtime & Console UI

## Goal
Manage workspace-scoped `browser profile` lifecycle, C++ antidetect `browser driver` binaries, isolated `browser session` processes, proxy probes, and `/browsers/index` UI.

## Persistence & Runtime Invariants
- **SQLite & orphan recovery:** Daemon opens persistent `~/.operon/data/operon.sqlite` (migrating legacy `automation/automation.sqlite`), recovers valid `prf_*` folders via `reconcile_orphan_browser_dirs`, and removes disk folders + `.zip` / `.tar.zst` archives on delete (`cleanup_profile_disk`).
- **Sandbox guards:** Browser profiles default to `extensions: []` (custom user extensions only — zero built-in workflow/automation extension) and expose pure Chromium `DevToolsActivePort` for isolated sessions. `startupFlags` must begin with `-` and block `--no-sandbox`, `--disable-web-security`, `--user-data-dir`, `--remote-debugging-port`, and `--load-extension`. When proxied and `webrtcMode !== 'default'`, launch passes `--disable-non-proxied-udp`.
- **Workspace move / delete rules:** Cross-workspace task assignment is rejected (`409`); moving a profile (`POST /api/v1/browsers/{id}/move`) unlinks tasks in other workspaces (`browser_id = NULL`). Running profiles/sessions block move, unbind, or delete unless `force=true` on delete.
- **Antidetect runtime resolution (`crates/browser`):** Binaries live under `~/.operon/browser/runtimes/` (active tracked in `browser.json`) in priority order: active name → exact `(v)<active_ver>` → non-vanilla manifest match → `stealth` LTS → any non-vanilla build. Fails fast if missing rather than launching unpatched browsers silently.
- **Active driver protection:** `DELETE /api/v1/browsers/drivers/{version}` returns `409` if selected/active or while any `browser session` is running.

## Interfaces & SSOT
- **Daemon API & SSE:** `/api/v1/browsers*`, `/api/v1/browsers/drivers*`, and `/api/v1/events` (`browser_changed`, `browser_online`, `browser_offline`, `settings_updated`, `workspace_switched`, `driver_download_progress`) defined in [`routes.rs`](../../../crates/cli/src/api/routes.rs), [`browsers.rs`](../../../crates/cli/src/api/handlers/browsers.rs), and [`drivers.rs`](../../../crates/cli/src/api/handlers/drivers.rs).
- **Console UI (`/browsers/index`):** Scoped strictly to active `kernel.workspace`, gates mutations behind daemon heartbeat, and auto-refreshes via SSE ([`console/apps/browsers/`](../../../console/apps/browsers/)).

## Verification
- `node scripts/local-ci.mjs core` & `node scripts/local-ci.mjs console`
