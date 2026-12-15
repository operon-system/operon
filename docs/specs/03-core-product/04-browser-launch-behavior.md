---
id: SPEC-0304
title: Browser Launch, Missing Driver & Failure Recovery Behavior
status: partial
updated: 2026-12-14
depends_on: [SPEC-0202, SPEC-0301, SPEC-0303]
---

# SPEC-0304: Browser Launch, Missing Driver & Failure Recovery Behavior

> **Status Note (`partial`):** Core missing-driver auto-download, single-flight backend download locking, inline failure recovery, and double-click launch locking are implemented. Open gaps vs target commitments are noted honestly per rule below. *(Profile CRUD, driver delete locks, window close cleanup, and offline table behavior live in `SPEC-0301`, `SPEC-0303`, and `SPEC-0203`.)*

## 1. Purpose

Eliminate dead ends, silent hangs, and confusing launch failures when starting `browser profiles` without an installed `browser driver`, recovering from failed downloads, queuing batch launches up to host caps, or protecting fail-closed proxy launches.

## 2. Scope

- **In-Scope:**
  - Missing `browser driver` resolution and download progress during profile launch (`Auto` or pinned versions).
  - Failed or canceled download cleanup and actionable UI recovery (`Retry`, `Open Drivers`).
  - Concurrent launch deduplication, staggered batch launch queueing, partial batch reporting, and double-click launch locking.
  - Fail-closed proxy enforcement during launch.
  - Quick per-launch overrides (`headless` mode or instant launch URL) from the row Launch menu.
- **Out-of-Scope:**
  - Antidetect Chromium patch internals, profile delete/edit ownership (`SPEC-0301`), stop cache cleanup (`SPEC-0303`), or host shell offline table rendering (`SPEC-0203`).

## 3. Business Rules & Implementation Status

- **BR-1 (Missing-Driver Auto-Download — Implemented With Caveat):** Launching a profile automatically downloads its missing `browser driver` (`Auto` or pinned release) and shows `Driver (XX%)` plus a `Cancel` action instead of failing with CLI-only hints *(short major pins rely on unpinned active progress fallback in UI)*.
- **BR-2 (Single-Flight Shared Download Lock — Partial):** The `gateway` deduplicates concurrent launches needing the same driver into one background download and acquires admission slots only after install completes; **Gap:** Console batch launches run sequentially so waiting rows show queued state rather than shared `Driver XX%`.
- **BR-3 (Download Rollback & Clear Recovery — Mostly Implemented):** Failed or canceled downloads remove partial archives, leave cookies and profile folders intact, and offer **`Retry`** and **`Open Drivers`** recovery controls; **Gaps:** missing-version errors map under network-error wording, and batch errors toast summary text instead of raising the inline banner.
- **BR-4 (Background Persistence Across Navigation — Partial):** Gateway downloads continue undisturbed across workspace switches and page reloads; **Gap:** reloading Console clears local UI progress tracking until a live-download attach query exists.
- **BR-5 (Staggered Batch, Queue Cancel & Idempotent Double-Click — Implemented):** Clicking **Launch** twice quickly locks per profile ID and returns the running session (`wsUrl`) without duplicate spawns; **Batch Launch** queues staggered launches, supports canceling pending `Queued` items without stopping already-started sessions, preserves surviving sessions on `429` or profile errors, and displays a partial summary (`Launched M of N profiles`).
- **BR-6 (Fail-Closed Launch Guard — Partial):**
  - **Implemented:** When `proxy fail-closed` is enabled (`SPEC-0303`), launch aborts (`409`) if an attached pool proxy is disabled/empty or proxy URI / `proxy forwarder` initialization fails.
  - **Open Gaps:** Launch does not probe live upstream proxy reachability before opening Chromium, and deleting a pool proxy unlinks attached profiles (`proxy` becomes unset) instead of keeping a missing-proxy launch block.

## 4. Acceptance Scenarios

- **First-Time Missing Driver Launch:** Given zero installed `browser drivers`, when an operator clicks **Launch**, then UI displays `Driver XX%` with `Cancel` and opens Chromium once install finishes.
- **Failed Download Recovery:** Given a driver download interrupted by a network failure or cancel, when download stops, then partial archives clean up, profile status returns to `Stopped`, and **`Retry`** / **`Open Drivers`** buttons appear.
- **Batch Launch Cap Hit:** Given 5 stopped profiles exceeding `maxConcurrentSessions`, when launched together, then surviving sessions stay active inside `window grid` and UI reports a partial completion summary.
- **Fail-Closed Proxy Block:** Given a profile linked to a disabled pool proxy or invalid URI while `proxyFailClosed` is enabled, when launched, then Chromium launch aborts (`409`) without exposing direct host traffic.

## 5. Technical Anchors

- **Driver & Session Flow:** `crates/browser/src/resolver/`, `crates/browser/src/manager.rs`, `crates/cli/src/api/handlers/browsers/`, `crates/cli/src/core/browser/`.
- **Console Feedback & Stores:** `console/apps/browsers/src/stores/`, `console/apps/browsers/src/views/`, `console/apps/browsers/src/composables/`.
