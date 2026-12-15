---
id: SPEC-0303
title: Global Browser Settings & Host Protection
status: implemented
updated: 2026-12-14
depends_on: [SPEC-0102, SPEC-0103, SPEC-0104, SPEC-0301]
---

# SPEC-0303: Global Browser Settings & Host Protection

## 1. Purpose

Give operators machine-level controls for launch defaults, host crash protection, anti-overlap window arrangement, network leak guards, and post-stop cache cleanup without owning `browser driver` versions.

## 2. Scope

- **In-Scope:**
  - **Before launch** settings: default headless mode, concurrency/RAM/CPU/stagger/timeout admission caps, CPU renderer threads, V8 memory cap, default WebRTC policy, fail-closed proxy enforcement toggle, fallback User-Agent, extra sanitized CLI flags, bypass list, disk cache cap, audio/shared-memory/image/GPU toggles.
  - **After launch** settings: idle auto-stop timeout, graceful cookie-flush shutdown wait, and stop cache cleanup toggle.
  - **Window Grid & Monitor Region Picker (Profiles Toolbar):** toggle `Auto-Fit` or fixed grid layouts, inspect host monitors across mixed DPI scales and dynamic taskbars, visually draw or snap work areas (defaulting to borderless `0` spacing), trigger live **`Tile Windows`** across all or selected `browserIds`, and minimize selected running sessions.
- **Out-of-Scope:**
  - Selecting or overriding per-profile `browser driver` versions (`SPEC-0301`), manual pixel boxes, or launch-time download recovery flows (`SPEC-0304`).

## 3. Business Rules

- **BR-1 (Profile Driver Independence):** Settings govern operational limits and defaults only; saving launch or stop settings never alters a profile's chosen `browser driver` or saved `window grid` region.
- **BR-2 (Admission Caps & Accurate Host Capacity):** Before spawning a session, Operon serializes launch admission under the configured stagger delay, clamps auto CPU threads safely to logical host threads reported by system info, checks live CPU and free RAM headroom, and rejects launches exceeding limits with `429 Too Many Requests`.
- **BR-3 (Multi-Monitor Window Grid & Live Teleport):** Saved display regions serve as the single source of truth across multi-monitor DPI bounds (preserving disconnected monitor regions until reset); `Auto-Fit` adapts grid geometry to active windows, fixed grids spill via staggered cascade offsets, OS frame insets are compensated, final bounds are verified after resize, and **`Tile Windows`** supports filtering by `browserIds` or changing window state (`normal` / `minimized`) without restarts.
- **BR-4 (Fail-Closed Policy Flag):** Enabling `proxy fail-closed` directs launch handlers to abort rather than leak host traffic directly (`SPEC-0304`).
- **BR-5 (Unified Stop & Manual Window Close Hygiene):** Stopping via UI/CLI, idle auto-stop, or manual OS titlebar close (`X`) runs unified cleanup: frees grid slots, clears profile locks and volatile caches when enabled (preserving cookies), auto-tiles remaining windows in `Auto-Fit` mode, and updates status to `Stopped`.

## 4. Acceptance Scenarios

- **Batch Launch Zero Overlap:** Given 8 stopped profiles and `Auto-Fit` grid enabled, when launched together, then sessions tile inside the active display region without Slot 7 hiding Slot 0, and clicking **Tile Windows** realigns moved windows immediately.
- **Manual `X` Close Cleanup:** Given a grid-tiled Chromium window, when closed via its OS close button, then its grid slot frees for reuse, volatile cache clears if enabled, login cookies remain intact, and UI status flips to `Stopped`.
- **Clean Control Separation:** Given open settings and toolbar controls, when an operator inspects **Before launch**, **After launch**, and the toolbar **Grid** popover, then zero global Driver pickers appear anywhere.

## 5. Technical Anchors

- **Grid & Settings:** `crates/cli/src/core/models/settings.rs`, `crates/cli/src/core/browser/admission.rs`, `crates/cli/src/core/system/monitors.rs`, `crates/browser/src/cdp/`.
- **Lifecycle & UI:** `crates/cli/src/commands/gateway/supervisor.rs`, `console/packages/effects/grid-view/`, `console/apps/browsers/src/components/browsers/`.
- **Verification:** `node scripts/local-ci.mjs glossary && node scripts/local-ci.mjs core && node scripts/local-ci.mjs console`.
