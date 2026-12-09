---
id: SPEC-0303
title: Global Browser Settings & Host Protection
status: implemented
updated: 2026-12-09
depends_on: [SPEC-0102, SPEC-0103, SPEC-0104, SPEC-0301]
---

# SPEC-0303: Global Browser Settings & Host Protection

## 1. Purpose

Give operators one machine-level control panel for launch defaults, host crash protection, anti-overlap window arrangement (real-time CDP teleport), network leak prevention, and post-stop hygiene without owning or locking `browser driver` versions.

## 2. Scope

- **In-Scope:**
  - **Before launch** settings tab:
    - *Launch & safety limits:* default headless mode, max concurrent sessions (`0` = auto safe cap), min free host RAM floor, launch stagger delay, max host CPU percentage guard, CDP launch timeout, and proxy probe timeout.
    - *Window Grid (`Auto-Fit` or `Fixed Grid`) & Multi-Monitor Screen Region Picker:* enable `window grid`, auto-fit grid to live window count or fixed `columns x rows`, detect all connected PC monitors via `/api/v1/system/monitors` (with refresh button, monitor selector chips, and full desktop map supporting negative/positive monitor offsets and mixed DPI scales), interactive canvas **Screen Region Picker** (drag from any corner, move/resize handles, snap to monitor edges or 50% halves, presets `Full screen` / `Left half` / `Right half` / `Bottom-right`, live `Columns x Rows` grid preview inside the selected rectangle), cell gap, scale factor (`Scale`), and one-click real-time **`Tile Windows`** action.
    - *Network & flags:* default WebRTC policy (`proxy_shielded`, `disabled`, `default`), fail-closed proxy enforcement, CPU renderer thread cap (`0` = auto), V8 JS heap cap, fallback User-Agent, extra sanitized CLI flags, proxy bypass list, disk cache cap, mute audio, Linux `/tmp` shared memory, image blocking, and headful GPU disable toggle.
  - **During & after run** settings tab:
    - *Runtime & stop cleanup:* idle auto-stop seconds, graceful cookie-flush shutdown wait (`1..=30`s), and volatile cache cleanup on stop (`Cache`, `Code Cache`, `GPUCache`) preserving cookies across UI stops, idle stops, and manual window `X` closes.
- **Out-of-Scope:**
  - Selecting or displaying a global `browser driver` version inside settings (`browser driver` selection lives strictly on each `browser profile`, per `SPEC-0301`).
  - Manual pixel numeric boxes (`screenWidth`, `screenHeight`, `offsetX`, `offsetY`) and standalone `Use current screen` / `enforceCdpBounds` / `autoRecycleSlots` technical toggles replaced by the unified Multi-Monitor Screen Region Picker and automatic ChromeDriver-style CDP bounds enforcement.

## 3. Business Rules

- **BR-1 (Profile Driver Independence):** Settings govern runtime limits and operational defaults only. Changing settings never alters which `browser driver` version a saved `browser profile` uses (`SPEC-0301`).
- **BR-2 (Admission Safety Guards):** Before spawning a session, Operon acquires a serialized launch lock respecting `launch stagger` (`launchStaggerMs`), samples live CPU and available memory (plus launch headroom), and rejects new launches with `429 Too Many Requests` when caps are exceeded.
- **BR-3 (Accurate Host Capacity & Thread Clamping):** `/api/v1/system/info` reports real OS logical CPU threads alongside physical cores so UI warnings stay accurate. `cpuThreads = 0` chooses `clamp(floor(logical_threads / 2), 1, 4)`, and manual values clamp to `1..=host_logical_threads`.
- **BR-4 (Anti-Overlap Window Teleport & Region Draw):**
  - Operators select a connected PC monitor (or full multi-monitor desktop map via `/api/v1/system/monitors`) and define the active work area visually inside **Screen Region Picker**: micro-clicks (`< 12px` drag) preserve existing bounds, inverse drags normalize into positive `(x, y, width, height)`, dimensions clamp to `>= 360x260`, drags snap to monitor edges/halves within `14px`, out-of-monitor saved regions (e.g. disconnected external screen) stay visible in adaptive viewport bounds with one-click reset to primary monitor, and saving auto-tiles running windows when active.
  - Saved `settings.grid.display` acts as the single source of truth; UI store actions do not overwrite `workArea` with stale browser viewport numbers on launch or batch tile.
  - The local `daemon` coordinates active window positions across all open `browser sessions` (`Auto-Fit` adjusts columns and rows to `N` active windows; `Fixed` spills over via cascade offsets instead of stacking `slot % total` directly over Slot 0).
  - `Browser` core sets launch window bounds and runs verified real-time CDP `Browser.setWindowBounds` (clearing maximized state first so OS window state never blocks resizing).
  - Triggering **`Tile Windows`** teleports all live headful windows into grid cells in parallel without restarting browsers.
- **BR-5 (Fail-Closed Network Protection):** When `proxy fail-closed` (`proxyFailClosed`) is enabled, a missing or disabled pool proxy, invalid proxy URI, or `proxy forwarder` startup failure blocks browser launch (`409`) instead of exposing the host IP.
- **BR-6 (Unified Stop & Manual Window Close Hygiene):** Stopping via UI/CLI, idle auto-stop, or closing Chromium manually via the OS `X` button runs the same final cleanup: frees grid slots, waits up to `gracefulShutdownTimeoutSecs` on controlled stops, removes profile lock files and volatile caches when `autoClearCacheOnStop` is enabled (keeping cookies intact), and updates live status.

## 4. Acceptance Scenarios

- **Batch Launch Zero Overlap:** Given 8 stopped profiles and Grid enabled in `Auto-Fit` mode, running all 8 starts sessions arranged dynamically across the screen without Slot 7 overwriting Slot 0, and clicking **Tile Windows** re-aligns any dragged windows immediately.
- **Manual `X` Close Cleanup:** Closing a running Chromium window directly via its titlebar frees its grid slot, clears volatile cache if `autoClearCacheOnStop = true`, preserves login cookies, and marks the profile `Stopped`.
- **Clean Settings Tabs:** **Before launch** holds limits, grid/display tuning, network/flags, and launch/probe timeouts; **After launch** holds idle auto-stop, shutdown wait, and stop cache cleanup; zero global Driver pickers appear.

## 5. Technical Anchors

- **Grid & Settings:** `crates/cli/src/core/models/settings.rs`, `crates/cli/src/core/browser/admission.rs`, `crates/browser/src/cdp/connection.rs`.
- **Lifecycle & UI:** `crates/cli/src/commands/daemon/supervisor.rs`, `console/apps/browsers/src/components/browsers/browser-settings-sheet.vue`.
- **Verification:** `node scripts/local-ci.mjs glossary && node scripts/local-ci.mjs core && node scripts/local-ci.mjs console`.
