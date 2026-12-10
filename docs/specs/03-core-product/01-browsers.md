---
id: SPEC-0301
title: Browser Drivers, Profiles, Proxy Pool & Sessions
status: implemented
updated: 2026-12-10
depends_on: [SPEC-0102, SPEC-0103, SPEC-0104, SPEC-0202, SPEC-0203]
---

# SPEC-0301: Browser Drivers, Profiles, Proxy Pool & Sessions

## 1. Purpose

Give operators isolated antidetect `browser profile` environments on one local machine. Each `browser profile` selects its own `browser driver` version, keeps a repeatable hardware and OS `fingerprint`, routes traffic safely through authenticated proxies without exposing credentials, and exposes a standard `cdp` endpoint for manual use or external automation.

## 2. Scope

- **In-Scope:**
  - Machine-global `browser driver` repository supporting multiple installed versions side by side.
  - Per-profile driver pinning (`runtimeVersion`) with fallback to the active LTS driver.
  - Driver-versioned dynamic form choices (`Auto`, `Preset`, `Custom`) plus custom driver extension parameters.
  - Lossless profile edits that keep untouched fingerprint values and driver-specific overrides intact.
  - Workspace-scoped `proxy pool`, reachability checks, and local credential-injecting `proxy forwarder` tunnels.
  - Bulk edits across selected `browser profiles` and formatted profile specification exports (`Copy Specs`).
  - Portable profile bundle export and import (fingerprint settings, portable cookies, profile storage, and optional proxy details).
  - Session lifecycle (`launch`, `stop`, live stealth and bot-detection audit, `cookie` JSON/Netscape import-export, unpacked `extension` management, activity logs, CLI launch preview, soft-delete `trash`, and cross-workspace move).
- **Out-of-Scope:**
  - Cloud profile sync, remote team sharing, or remote browser hosting.
  - Built-in page DOM scripting engines (external tools connect via `cdp` `wsUrl`).
  - Switching engine away from managed antidetect Chromium to stock Chrome, Edge, or Brave.

## 3. Business Rules

- **BR-1 (Per-Profile Driver Ownership):** `Browser drivers` are stored once at the machine level under `~/.operon/browser/runtimes/`, while the choice of which version runs belongs strictly to each `browser profile`. Deleting the active driver or deleting any driver while a `browser session` is active fails with `409 Conflict`.
- **BR-2 (Dynamic Driver Parameter Schema):** Every driver release defines the fingerprint fields, selectable choices, and custom flags it supports. Switching a profile's driver version adapts available options without discarding saved custom parameters.
- **BR-3 (Three Creation Modes & Consistency):**
  - `Auto` derives synchronized seed, OS build, hardware cores, memory, screen size, User-Agent, and locale from OS platform and WebRTC policy.
  - `Preset` applies curated desktop templates (Windows 11, Windows 10, macOS ARM, Linux x64).
  - `Custom` allows direct selection of hardware, viewport, language, timezone, WebRTC policy, spoof target opt-outs, and driver parameters.
- **BR-4 (Lossless Edit Preservation):** Editing an existing `browser profile` loads saved settings and preserves untouched fingerprint values, seeds, viewport dimensions, and custom driver parameters when saving.
- **BR-5 (Proxy Resolution Priority & Credential Privacy):** Proxy resolution at launch checks explicit per-launch override, profile inline `proxy` URI, then linked `proxy pool` entry. When an HTTP or SOCKS5 `proxy` requires username/password, Operon starts a temporary localhost `proxy forwarder` so Chromium never shows an auth popup or writes passwords into logs (`https://` proxies carrying inline credentials are rejected).
- **BR-6 (Workspace & Folder Isolation):** Each `browser profile` and `proxy pool` entry belongs strictly to one `workspace`. Moving a profile to another workspace blocks while running (`409 Conflict`) and clears mismatched task links (`SPEC-0302`). Daemon-managed profiles store isolated folders under the local data root, while direct CLI mode isolates profiles under `~/.operon/browser/profiles/<id>/`.
- **BR-7 (Safe Startup Flags & Cookies Over CDP):** Custom flags must begin with `-` and reject sandbox-disabling or directory-hijacking arguments (`--no-sandbox`, `--disable-web-security`, `--user-data-dir`, `--remote-debugging-port`, `--load-extension`). `Cookie` import and export run over Chrome DevTools Protocol (`wsUrl` or a temporary headless session) so OS encryption never blocks portability.
- **BR-8 (Soft-Delete Trash):** Deleting a `browser profile` moves it to workspace Trash while keeping local browser data intact until explicit restore or permanent purge. Deleting an open `browser session` requires stopping first or forcing stop (`409 Conflict` otherwise).

## 4. Acceptance Scenarios

- **Driver Switching:** Given two installed driver versions (`v142` and `v148`), switching the driver on a `browser profile` updates available options to match the selected version, and launching uses that driver binary without changing global settings.
- **Authenticated Proxy Launch:** Given a profile linked to an authenticated SOCKS5 or HTTP `proxy`, launching a `browser session` routes pages through the proxy IP with zero Chromium credential dialog.
- **Safe Move & Trash Recovery:** Given a stopped profile linked to a task, soft-deleting it and clicking Restore keeps fingerprint settings, cookies, and browser folder intact.

## 5. Technical Anchors

- **Rust Core & Gateway:** `crates/browser/src/`, `crates/cli/src/core/browser/`, `crates/cli/src/api/handlers/`.
- **Console UI:** `console/apps/browsers/`.
- **Verification:** `node scripts/local-ci.mjs glossary && node scripts/local-ci.mjs core && node scripts/local-ci.mjs console`.
