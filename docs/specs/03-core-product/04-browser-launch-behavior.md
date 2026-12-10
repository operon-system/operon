---
id: SPEC-0304
title: Browser Launch, Missing Driver & Failure Recovery Behavior
status: partial
updated: 2026-12-10
depends_on: [SPEC-0202, SPEC-0301, SPEC-0302, SPEC-0303]
---

# SPEC-0304: Browser Launch, Missing Driver & Failure Recovery Behavior

> **Status Note (`partial`):** Core missing-driver auto-download, shared backend download locking, failure recovery controls, double-click idempotency, and manual `X` close cleanup are implemented. Remaining gaps vs target behavior are noted honestly per rule below.

## 1. Purpose

Eliminate dead ends, silent hangs, and confusing technical errors when an operator launches `browser profiles` without an installed `browser driver`, hits download errors, triggers batch launches up to host limits, double-clicks Launch, or closes browser windows directly.

## 2. Scope

- **In-Scope:**
  - Launching a `browser profile` (`Auto` or pinned driver version) when the required `browser driver` binary is missing.
  - Download failure handling, cleanup, user feedback, and direct recovery actions (`Retry` / open Drivers).
  - Concurrent / batch launch deduplication, partial success reporting, and hardware capacity guardrails.
  - Safe behavior while a `browser session` is active (duplicate clicks, profile edits, delete protections, manual `X` closes, daemon reconnects).
  - Proxy validation and reachability checks under fail-closed protection.
- **Out-of-Scope:**
  - Changing antidetect Chromium patch internals or adding remote download sync accounts.

## 3. Business Rules & Implementation Status

### Group A — Missing Driver On Profile Launch

| Behavior | Current Status (Observed) | Target Product Rule |
| :--- | :--- | :--- |
| **Auto or pinned driver profile launched without installed driver** | **Implemented** (short major pins rely on active unpinned fallback matching in UI progress display). | **BR-1 (Unified Auto-Download With Live Progress):** Launching a profile automatically downloads the needed `browser driver` instead of failing with CLI-only hints. UI displays `Driver (XX%)` and a `Cancel` action. |
| **Multiple profiles launched together needing the same missing driver** | **Partial:** backend deduplicates concurrent downloads into one job without consuming session slots during download; UI batch runs sequentially so waiting rows show queued state until active. | **BR-2 (Single-Flight Shared Download Lock):** Concurrent launches needing the same driver share one background download job while session limits only apply once browser spawn starts. |
| **Driver download fails or user cancels** | **Mostly Implemented:** incomplete downloads roll back safely and inline recovery offers **`Retry`** and **`Open Drivers`**. **Gaps:** missing-version errors map to network error wording, and batch failures report via summary toast instead of inline banner. | **BR-3 (Safe Rollback & Clear Recovery):** Failed or canceled downloads remove partial archives, leave cookies and profile data untouched, classify the cause, and offer **`Retry`** and **`Open Drivers`**. |
| **Workspace switch or page reload during download** | **Partial:** daemon downloads persist across workspace switches and page reloads; **Gap:** reloading Console clears local UI progress state because there is no active-download attach lookup yet. | **BR-4 (Background Persistence):** Switching workspaces or reloading Console keeps background driver downloads running in the daemon and re-attaches progress on return. |

### Group B — Batch Launch & Host Safety Limits

- **BR-5 (Partial Batch Reporting — Implemented):** Selecting multiple `browser profiles` and starting **Batch Launch** queues staggered launches. Surviving sessions keep running when host caps (`429`) or profile errors stop other items, and UI reports a partial completion summary (`Launched M of N profiles`).

### Group C — Duplicate Launches, Live Edits & Delete Protections

- **BR-6 (Idempotent Double-Click Protection — Implemented):** Clicking **Launch** twice quickly locks per profile ID and returns the existing running session (`wsUrl`) without spawning duplicate Chromium processes.
- **BR-7 (Non-Blocking Edits While Running — Implemented):** Editing an active profile succeeds without crashing Chromium and warns that `browser driver`, `fingerprint`, and `proxy` changes apply on restart.
- **BR-8 (Safe Delete Guards — Partial):**
  - Moving a running `browser profile` to `trash` blocks with `409 Conflict` unless forced.
  - Deleting an active `browser driver` or any driver while sessions run blocks with `409 Conflict` (does not yet list which specific running profiles depend on it).

### Group D — Proxy Failure & Network Isolation

- **BR-9 (Fail-Closed Launch Block — Partial):**
  - **Implemented:** When `proxy fail-closed` is enabled, launch blocks (`409`) if an attached pool proxy is disabled/empty or if proxy URI parsing / forwarder startup fails.
  - **Open Gaps:** Launch does not yet test live upstream proxy reachability before opening Chromium, and deleting a pool proxy unlinks attached profiles (`proxy` becomes unset) instead of keeping a fail-closed missing-proxy block at launch.

### Group E — Offline Daemon, Manual Window Close & Crash Hygiene

- **BR-10 (Non-Blocking Offline Tables — Implemented):** `@operon/browsers` and `@operon/tasks` always render their standard UI and empty table states when the local `daemon` is offline, letting API requests fail normally while status bar indicators show service health.
- **BR-11 (Manual Window `X` Close & Crash Cleanup — Implemented):** Closing a browser window via the OS titlebar frees its `proxy forwarder` and `window grid` slot, runs volatile stop cache cleanup when enabled (preserving cookies), records session stop, and flips UI status back to `Stopped`.
- **BR-12 (UI Independent From Sessions — Implemented):** Refreshing or closing Console / Desktop leaves running `browser sessions` alive; reopening re-syncs live status.

## 4. Acceptance Scenarios

1. **First-Time User Missing Driver:** Given zero installed `browser drivers`, clicking **Launch** downloads the needed driver automatically (`Driver XX%` / `Cancel`) and opens Chromium once ready.
2. **Download Failure Recovery:** When a driver download fails or cancels mid-way, temporary archives are deleted, profile status stays `Stopped`, and **`Retry`** / **`Open Drivers`** recovery buttons appear.
3. **Batch Launch Cap Hit:** Launching multiple profiles queues staggered spawns, keeps surviving `window grid` sessions open when host limits reject extra sessions (`429`), and displays a partial summary.
4. **Proxy Configuration Guard Under Fail-Closed:** Launching a profile attached to a disabled pool proxy or invalid proxy URI while fail-closed is enabled aborts launch with `409` without exposing host traffic.
5. **Manual Window Close Cleanup:** Closing a tiled browser window via the OS button frees its `window grid` slot and runs stop cache cleanup when enabled.

## 5. Technical Anchors

- **Driver & Session Flow:** `crates/browser/src/resolver/`, `crates/browser/src/manager.rs`, `crates/cli/src/api/handlers/browsers/`, `crates/cli/src/core/browser/`.
- **Console Feedback & Stores:** `console/apps/browsers/src/stores/`, `console/apps/browsers/src/views/`, `console/apps/browsers/src/composables/`.
