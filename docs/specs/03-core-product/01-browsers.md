---
id: SPEC-0301
title: Browser Drivers, Profiles, Proxy Pool & Sessions
status: implemented
updated: 2026-12-14
depends_on: [SPEC-0102, SPEC-0103, SPEC-0104, SPEC-0202, SPEC-0203]
---

# SPEC-0301: Browser Drivers, Profiles, Proxy Pool & Sessions

## 1. Purpose

Give operators isolated antidetect `browser profile` environments on one local machine with per-profile `browser driver` pinning, repeatable fingerprints, credential-safe proxy forwarding, portable sharing, live session control, and standard `cdp` access.

## 2. Scope

- **In-Scope:**
  - Machine-global `browser driver` repository with multiple installed versions side by side and per-profile driver pinning (`runtimeVersion`) with active LTS fallback.
  - Driver-versioned dynamic forms (`Auto`, `Preset`, `Custom`), lossless partial edits, bulk profile edits, and formatted specification exports (`Copy Specs`).
  - Workspace-scoped `proxy pool`, proxy testing, and credential-injecting localhost `proxy forwarder` tunnels.
  - Session lifecycle (`launch` with optional `headless` or quick URL, `stop`, `window focus`, `browser tab` list/open/activate/close, batch navigation/reload, `live snapshot` capture, origin storage cleanup keeping `cookies`, isolated JS inspection via API/CLI/MCP, `input sync` from leader to followers, live stealth audit, `cookie` JSON/Netscape import-export, unpacked `extension` management, activity logs, CLI launch preview, portable ZIP bundle export/import, soft-delete `trash`, and cross-workspace move).
- **Out-of-Scope:**
  - Cloud profile sync, remote team sharing, or remote control servers outside the local loopback host.
  - Global runtime safety limits, `window grid` tiling, and missing-driver recovery flows (covered by `SPEC-0303` and `SPEC-0304`).

## 3. Business Rules

- **BR-1 (Per-Profile Driver Ownership):** `Browser drivers` store once at `~/.operon/browser/runtimes/`, while version selection belongs strictly to each `browser profile`. Deleting the active driver or deleting any driver while a `browser session` runs fails with `409 Conflict`.
- **BR-2 (Dynamic Driver Parameter Schema):** Each driver release defines supported fingerprint choices and custom flags. Switching a profile's driver adapts available form fields without discarding saved custom parameters.
- **BR-3 (Creation Modes, Lossless Edit & Bulk Patch):**
  - `Auto` derives synchronized seed, OS build, hardware, screen, User-Agent, and locale from OS platform and WebRTC policy; `Preset` applies curated desktop templates; `Custom` edits all fields directly.
  - Editing or bulk-patching profiles preserves untouched fingerprint values, seeds, viewport sizes, and custom parameters safely; running profiles allow non-blocking edits with a restart notice for driver, fingerprint, and proxy changes.
- **BR-4 (Proxy Resolution Priority & Credential Privacy):** Launch checks explicit per-launch proxy override, inline profile `proxy`, then linked `proxy pool` entry. Authenticated HTTP or SOCKS5 upstreams run through a temporary localhost `proxy forwarder` so Chromium never prompts or logs passwords (`https://` upstreams carrying inline credentials are rejected).
- **BR-5 (Workspace Isolation & Portable Bundles):** Profiles and `proxy pool` entries belong strictly to one `workspace`. Moving a profile blocks while running (`409 Conflict`) and clears mismatched task links (`SPEC-0302`). Portable ZIP export/import packs profile settings, cookies, and storage directly into the active workspace without machine-locked credential leaks.
- **BR-6 (Safe Startup Flags, Cookies & Stealth Audit):** Custom startup flags require leading `-` and block sandbox-disabling or directory-hijacking arguments. Cookie import/export runs over `cdp` (`wsUrl` or ephemeral headless session), and live stealth audits inspect active sessions across browser, hardware, software, and bot-detection checks.
- **BR-7 (Soft-Delete Trash):** Deleting a `browser profile` moves it to workspace Trash while preserving disk data until restore or permanent purge; deleting an active `browser session` requires stopping first or forcing termination (`409 Conflict` otherwise).
- **BR-8 (Live Session Focus, Tabs & Batch Navigation):** Running sessions support `window focus` to restore and raise the Chromium window on the host screen, plus listing, opening, switching, closing `browser tabs`, and navigating or reloading one or many running sessions over `cdp`.
- **BR-9 (Live Snapshot, Storage Cleanup & Isolated Evaluate):** Operators can capture a `live snapshot` in memory over `cdp` without leaving stray files on disk, and clear origin cache or web storage while keeping `cookies`. Local API, CLI, and MCP callers can also run bounded JavaScript (`5s` timeout) inside the isolated `cdp` world; Console UI omits a raw code box to keep the interface concise.
- **BR-10 (Local Input Sync — Single-Tab & Auto-Yield):** Operators can start local `input sync` from one active leader `browser session` to selected follower sessions, mirroring normalized pointer clicks, scrolls, and keys inside isolated worlds on **1 active tab per session** (multi-tab sync is deferred). Page navigation mirroring defaults to `off` so click actions never double-load pages, and higher-priority controls (`operate_browser_tab`, `batch_navigate_browsers`, `inspect_browser_stealth`, `clear_browser_storage`, `evaluate`, or stopping any synced session) automatically turn `input sync` off.

## 4. Acceptance Scenarios

- **Driver Switching:** Given two installed driver versions (`v142` and `v148`), when an operator switches a profile's driver, then form fields update to match the target version without altering other profiles.
- **Authenticated Proxy Launch:** Given a profile linked to an authenticated SOCKS5 or HTTP `proxy`, when launched, then Chromium opens through the proxy IP with zero auth popup.
- **Portable Bundle Roundtrip:** Given a stopped profile with cookies and local storage, when exported to a portable ZIP bundle and imported into a workspace, then profile settings and portable session data restore without exposing inline proxy credentials unless requested.
- **Live Session Control & Input Sync:** Given one leader session and two follower sessions running in a `window grid`, when the operator focuses a window, opens a target URL across all three, and starts `input sync`, then clicks, scrolls, keys, and page loads mirror across both followers while `cookies` remain isolated per `browser profile`.

## 5. Technical Anchors

- **Rust Core & Gateway:** `crates/browser/src/`, `crates/cli/src/core/browser/`, `crates/cli/src/api/handlers/`.
- **Console UI:** `console/apps/browsers/`.
- **Verification:** `node scripts/local-ci.mjs glossary && node scripts/local-ci.mjs core && node scripts/local-ci.mjs console`.
