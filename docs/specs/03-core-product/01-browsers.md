---
id: SPEC-0301
title: Browser Drivers, Profiles, Proxy Pool & Sessions
status: implemented
updated: 2026-12-08
depends_on: [SPEC-0102, SPEC-0103, SPEC-0104, SPEC-0202, SPEC-0203]
---

# SPEC-0301: Browser Drivers, Profiles, Proxy Pool & Sessions

## 1. Purpose

Give operators isolated antidetect `browser profile` environments on one local machine. Each `browser profile` selects its own `browser driver` version, keeps a repeatable hardware and OS `fingerprint`, routes traffic safely through authenticated proxies without exposing credentials, and exposes a standard `cdp` endpoint for manual use or external automation.

## 2. Scope

- **In-Scope:**
  - Machine-global `browser driver` repository supporting multiple installed versions side by side.
  - Per-profile driver pinning (`runtimeVersion`) with fallback to the active LTS driver.
  - Driver-versioned dynamic form generation (`Auto`, `Preset`, `Custom`) plus open extension parameters (`custom_params`).
  - Lossless partial profile edits (`PATCH`) preserving untouched fingerprint values and driver-specific overrides.
  - Workspace-scoped `proxy pool`, health checks, and local credential-injecting `proxy forwarder` tunnels.
  - Session lifecycle (`launch`, `stop`, quick stealth check, `cookie` JSON/Netscape import-export, unpacked `extension` management, activity logs, soft-delete `trash`, and cross-workspace move).
- **Out-of-Scope:**
  - Cloud profile sync, remote team sharing, or remote browser hosting.
  - Built-in page DOM scripting engines (external tools connect via `cdp` `wsUrl`).
  - Switching engine away from managed antidetect Chromium to stock Chrome, Edge, or Brave.

## 3. Business Rules

- **BR-1 (Per-Profile Driver Ownership):** `Browser drivers` are stored once at the machine level under `~/.operon/browser/runtimes/`, while the choice of which version runs belongs strictly to each `browser profile`. Deleting an active `browser driver` fails with `409 Conflict`.
- **BR-2 (Dynamic Driver Parameter Schema):** Every installed driver release defines the exact fingerprint fields, selectable choices, and custom flags it supports. When the operator switches a profile's driver version, the form adapts dynamically without losing saved values. Unknown or future driver parameters persist safely in an expandable map (`custom_params`).
- **BR-3 (Three Creation Modes & Consistency):**
  - `Auto` selects OS platform and WebRTC policy while deriving synchronized seed, OS build, hardware cores, memory, screen size, User-Agent, and locale.
  - `Preset` applies curated desktop templates (`win11_chrome_148`, `win10_chrome_148`, `macos_arm_chrome_148`, `linux_x64_chrome_148`).
  - `Custom` allows direct selection of hardware, viewport, language, timezone, WebRTC policy, spoof target opt-outs, and driver parameters.
- **BR-4 (Lossless Edit Preservation):** Opening an existing `browser profile` in edit mode loads existing settings and sends only changed fields. Existing OS versions, seeds, viewport dimensions, and custom driver parameters stay intact when untouched.
- **BR-5 (Proxy Resolution Priority & Credential Privacy):** Proxy resolution at launch checks, in order: explicit per-launch override, profile inline `proxy` URI, then linked `proxy pool` entry. When an upstream `proxy` requires username/password, Operon starts a temporary localhost `proxy forwarder` so Chromium never shows an auth popup or writes passwords into logs.
- **BR-6 (Workspace & Folder Isolation):** Each `browser profile` and `proxy pool` entry belongs strictly to one `workspace`. Moving a profile to another workspace blocks while running (`409 Conflict`) and clears mismatched task links (`SPEC-0302`). Disk storage under `~/.operon/browser/profiles/<id>/` stays isolated per profile.
- **BR-7 (Safe Startup Flags & Cookies Over CDP):** Custom flags must begin with `-` and reject sandbox-disabling or directory-hijacking arguments (`--no-sandbox`, `--disable-web-security`, `--user-data-dir`, `--remote-debugging-port`, `--load-extension`). `Cookie` import and export run over Chrome DevTools Protocol (`wsUrl` or a temporary headless session) so OS encryption never blocks portability.
- **BR-8 (Soft-Delete Trash):** Deleting a `browser profile` moves it to workspace Trash while preserving local browser data until explicit restore or permanent purge. Deleting an open `browser session` requires stopping first or forcing termination (`409 Conflict` otherwise).

## 4. Acceptance Scenarios

- **Driver Switching:** Given two installed driver versions (`v142` and `v148`), when a user switches the driver on a `browser profile`, then custom fingerprint fields update to match the selected driver version, and launching uses that driver binary without changing global settings.
- **Authenticated Proxy Launch:** Given a profile linked to an authenticated SOCKS5 or HTTP `proxy`, when the user launches a `browser session`, then pages load through the proxy IP with zero Chromium credential dialog.
- **Safe Move & Trash Recovery:** Given a stopped profile linked to a task, when the user soft-deletes it and clicks Restore, all fingerprint settings, cookies, and disk folder remain intact.

## 5. Technical Anchors

- **Rust Core & Gateway:** `crates/browser/` (`driver_schema`, `launcher`, `proxy_forwarder`, `cookies`) and `crates/cli/src/api/handlers/browsers/` (`/api/v1/browsers*`, `/api/v1/proxies*`, SSE `/api/v1/events`).
- **Console UI:** `console/apps/browsers/` (`views/`, `components/browsers/`, `SchemaSheet`).
- **Verification:** `node scripts/local-ci.mjs glossary && node scripts/local-ci.mjs core && node scripts/local-ci.mjs console`.
