---
id: SPEC-0303
title: Global Browser Settings & Host Protection
status: implemented
updated: 2026-12-10
depends_on: [SPEC-0102, SPEC-0103, SPEC-0104, SPEC-0301]
---

# SPEC-0303: Global Browser Settings & Host Protection

## 1. Purpose

Give operators machine-level controls for launch defaults, host crash protection, anti-overlap window arrangement, network leak prevention, and post-stop hygiene without owning or locking `browser driver` versions.

## 2. Scope

- **In-Scope:**
  - **Before launch** settings tab:
    - *Launch & safety limits:* default headless mode, max concurrent sessions (auto safe cap or fixed limit), min free host RAM floor, launch stagger delay, max host CPU percentage guard, CDP launch timeout, and proxy probe timeout.
    - *Network & flags:* default WebRTC policy, fail-closed proxy enforcement, CPU renderer thread cap, V8 memory cap, fallback User-Agent, extra sanitized CLI flags, proxy bypass list, disk cache cap, mute audio, Linux shared memory toggle, image blocking, and headful GPU toggle.
  - **After launch** settings tab:
    - *Runtime & stop cleanup:* idle auto-stop timeout, graceful cookie-flush shutdown wait, and volatile cache cleanup on stop preserving cookies across UI stops, idle stops, and manual window closes.
  - **Window Grid & Monitor Region Picker (Profiles Toolbar):**
    - Enable `window grid`, switch between `Auto-Fit` and fixed matrix layouts, inspect connected host monitors on a desktop map supporting negative/positive offsets and independent per-monitor DPI scales, visually draw or snap a target work area respecting dynamic taskbars, adjust cell spacing (defaulting to borderless `0` gap) and scale, and trigger real-time **`Tile Windows`** across open headful sessions.
- **Out-of-Scope:**
  - Selecting or displaying a global `browser driver` version inside settings (`browser driver` selection lives on each `browser profile`, per `SPEC-0301`).
  - Manual pixel coordinate boxes replaced by visual Screen Region Picker selection.

## 3. Business Rules

- **BR-1 (Profile Driver Independence):** Settings govern runtime limits and operational defaults only. Saving launch or stop settings never alters a saved `browser profile`'s chosen `browser driver` or existing `window grid` region.
- **BR-2 (Admission Safety Guards):** Before spawning a session, Operon serializes launch admission under the configured stagger delay, checks live CPU and available memory headroom, and rejects new launches with `429 Too Many Requests` when host limits are exceeded.
- **BR-3 (Accurate Host Capacity & Thread Clamping):** Host info reports logical CPU threads alongside physical cores so capacity warnings stay honest, while automatic CPU thread defaults clamp safely to machine hardware bounds.
- **BR-4 (Anti-Overlap Window Arrangement & Multi-Monitor Picker):**
  - Operators pick a connected monitor or draw an active desktop region visually (snapping directly to monitor edges/halves and preserving saved regions if an external display is temporarily disconnected).
  - Saved display region acts as the single source of truth across multi-monitor DPI bounds; launching or batch tiling uses saved bounds without overwriting them with Console viewport dimensions, compensates for OS window frames, and verifies final window geometry after placement.
  - `Auto-Fit` adapts grid dimensions to active windows, fixed grids overflow via staggered cascade offsets, and **`Tile Windows`** repositions live headful sessions immediately without restarting browsers.
- **BR-5 (Fail-Closed Configuration Guard):** When `proxy fail-closed` is enabled, a missing or disabled linked pool proxy (while a pool link is attached), invalid proxy URI, or `proxy forwarder` startup failure blocks launch (`409`) instead of launching direct. (Live pre-launch reachability probing is tracked under `SPEC-0304`.)
- **BR-6 (Unified Stop & Manual Window Close Hygiene):** Stopping via UI/CLI, idle auto-stop, or closing Chromium manually via the OS titlebar runs unified cleanup: frees grid slots, clears profile lock files and volatile caches when enabled (keeping cookies intact), and updates live status.

## 4. Acceptance Scenarios

- **Batch Launch Zero Overlap:** Given 8 stopped profiles and `Auto-Fit` grid enabled, launching all 8 arranges windows across the target monitor region without overwriting Slot 0, and clicking **Tile Windows** re-aligns dragged windows immediately.
- **Manual `X` Close Cleanup:** Closing a running Chromium window via its OS close button frees its grid slot, clears volatile cache if stop cleanup is enabled, preserves login cookies, and marks the profile `Stopped`.
- **Clean Control Separation:** **Before launch** holds limits and network flags; **After launch** holds idle timeout and stop cleanup; the toolbar **Grid** popover manages Screen Region Picker and `Tile Windows`; zero global Driver pickers appear.

## 5. Technical Anchors

- **Grid & Settings:** `crates/cli/src/core/models/settings.rs`, `crates/cli/src/core/browser/admission.rs`, `crates/cli/src/core/system/monitors.rs`, `crates/browser/src/cdp/`.
- **Lifecycle & UI:** `crates/cli/src/commands/daemon/supervisor.rs`, `console/packages/effects/grid-view/`, `console/apps/browsers/src/components/browsers/`.
- **Verification:** `node scripts/local-ci.mjs glossary && node scripts/local-ci.mjs core && node scripts/local-ci.mjs console`.
