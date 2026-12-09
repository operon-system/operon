---
id: SPEC-0304
title: Browser Launch, Missing Driver & Failure Recovery Behavior
status: implemented
updated: 2026-12-09
depends_on: [SPEC-0202, SPEC-0301, SPEC-0302, SPEC-0303]
---

# SPEC-0304: Browser Launch, Missing Driver & Failure Recovery Behavior

> **Status Note (`implemented`):** This specification defines the **User Behavior & Error Recovery Commitments** across missing drivers, staggered batch queueing, duplicate clicks, fail-closed proxies, and manual window close cleanup.

## 1. Purpose

Eliminate dead ends, silent hangs, and confusing technical errors when an operator runs normal workflows or triggers edge cases (launching without an installed `browser driver`, interrupted downloads, failed proxies, batch launches hitting machine limits, double-clicks, or sudden window closes).

## 2. Scope

- **In-Scope:**
  - Launching a `browser profile` (`Auto` or pinned driver version) when the required `browser driver` binary is missing.
  - Download failure handling, cleanup, user feedback, and direct recovery actions (`Retry` / open Drivers).
  - Concurrent / batch launch deduplication, partial success reporting, and hardware capacity guardrails.
  - Safe behavior while a `browser session` is active (duplicate clicks, profile edits, delete protections, manual `X` closes, daemon reconnects).
  - Proxy reachability failures under fail-closed protection.
- **Out-of-Scope:**
  - Changing antidetect Chromium patch internals or adding remote download sync accounts.

## 3. Business Rules & Gap Baseline

### Group A — Missing Driver On Profile Launch

| Situation | Current MVP Gap (Observed) | Committed Business Behavior (BA Target) |
| :--- | :--- | :--- |
| **Auto driver profile launched with zero drivers installed** | Implemented: resolves active/LTS `browser driver`, downloads automatically with live SSE progress, and displays `Cancel` action. | **BR-1 (Unified Auto-Download With Live Progress):** Launching a profile automatically downloads the needed `browser driver` (`Auto` resolves active/LTS; pinned version downloads that exact release) instead of failing with CLI-only hints. UI shows `Driver (XX%)` and a `Cancel` action. |
| **Pinned driver profile (`v142`) launched while `v142` is not installed** | Implemented via single-flight driver resolver without CLI-only blockage. | Covered uniformly by **BR-1**: UI auto-downloads the missing pinned version unless the user cancels or selects an installed version. |
| **Multiple profiles launched together needing the same missing driver** | Implemented via `IN_FLIGHT_DOWNLOADS` single-flight mutex + broadcast channel in `downloader.rs`. | **BR-2 (Single-Flight Shared Download Lock):** Concurrent launches needing the same driver version attach to **one single download job**. Progress displays on every waiting row, and browser spawns begin sequentially only after install completes. Network download time does not consume session concurrency slots. |
| **Driver download fails (network drop, host 403/timeout, disk full, bad SHA-256 checksum, or user cancel)** | Implemented via `classify_driver_error_code` + recovery banner (`Retry` / `Open Drivers`) and partial temp file cleanup. | **BR-3 (Safe Rollback & Clear Recovery):** Any failed or canceled download deletes incomplete temporary archives and broken directories, returns the `browser profile` safely to `Stopped` with cookies and local folder untouched, classifies the cause (*Network unreachable*, *Insufficient disk space*, *Checksum mismatch*, or *Timeout*), and offers two direct buttons: **`Retry`** and **`Open Drivers`**. |
| **User switches `workspace` or closes Console tab while download runs** | Implemented in daemon download registry + `driversStore` live progress subscription. | **BR-4 (Background Persistence):** Because downloads run in the local `daemon`, switching workspaces or reloading Console leaves the download running; reopening attaches to the live progress percentage. |

### Group B — Batch Launch & Host Safety Limits

- **BR-5 (Partial Batch Reporting):** Selecting N `browser profiles` and triggering **Batch Launch** queues launches with `launch stagger` (`launchStaggerMs`). If host caps (`429`) or errors (`409` fail-closed proxy) prevent some profiles from launching, already-launched sessions keep running normally, and UI displays `"Launched M of N profiles (K skipped: <reason>)"` instead of silent partial failure.

### Group C — Duplicate Launches, Live Edits & Delete Protections

- **BR-6 (Idempotent Double-Click Protection):** Clicking **Launch** twice quickly on one profile locks per profile ID and returns the existing running session (`wsUrl`), never spawning two Chromium processes against the same profile folder.
- **BR-7 (Non-Blocking Edits While Running):** Operators can edit profile fields while a session runs without crashing Chromium; UI displays a clear notice that changes to `browser driver`, `fingerprint`, and `proxy` take effect on the next launch.
- **BR-8 (Safe Delete Guards):**
  - Moving a running `browser profile` to `trash` warns the operator and stops the active session first before moving to Trash (never deletes open Chromium lock files mid-flight).
  - Deleting a `browser driver` that is active/LTS or currently attached to a running `browser session` is blocked (`409`) with a clear explanation of which sessions or default status depend on it.

### Group D — Proxy Failure & Network Isolation

- **BR-9 (Fail-Closed Launch Block):** When `proxy fail-closed` is enabled and the assigned `proxy pool` item is missing/disabled or fails reachability, Launch aborts before opening Chromium, explains that direct host IP exposure was prevented, and offers **`Test Proxy`** or **`Edit Profile`**.

### Group E — Offline Daemon, Manual Window Close & Crash Hygiene

- **BR-10 (Honest Offline Feedback):** If the local `daemon` (`:8765`) is stopped when UI triggers Launch/Create/Save, Console shows an actionable **"Operon daemon unreachable"** banner with **`Retry`** and never mimics success.
- **BR-11 (Manual Window `X` Close & Crash Cleanup):** Closing a Chromium window manually via the OS titlebar triggers the same cleanup as UI Stop: frees localhost `proxy forwarder`, returns the `window grid` slot for reuse, clears volatile cache when enabled (keeping cookies intact), records `session_stop`, and flips UI status back to `Stopped`.
- **BR-12 (UI Independent From Sessions):** Refreshing or closing Console / Desktop leaves all running `browser sessions` alive; reopening re-attaches live status controls.

## 4. Acceptance Scenarios

1. **First-Time User Missing Driver:** Given a fresh install with zero downloaded `browser drivers`, when a user creates a `browser profile` (Auto or pinned `v148`) and clicks **Launch**, the UI displays `Driver XX%` instead of a generic error or silent spinner, then launches Chromium immediately upon install completion.
2. **Download Network Failure:** Given a simulated network disconnect halfway through Driver download, then the download stops safely, temporary archive files are removed, profile status returns to `Stopped`, and the UI shows `"Network error while downloading driver"` with clickable **`Retry`** and **`Open Drivers`** buttons.
3. **Batch Launch Shared Download & Cap Hit:** Given 5 stopped profiles all using an uninstalled `v148` driver and `maxConcurrentSessions = 3`, clicking **Launch** queues **one** `v148` download, launches 3 profiles into `window grid` slots `0..2`, leaves the other 2 stopped, and summarizes `"Launched 3 of 5 profiles (2 skipped: host limit reached)"`.
4. **Proxy Missing Under Fail-Closed:** Given a profile bound to a deleted pool proxy while `proxyFailClosed = true`, clicking **Launch** blocks Chromium launch without exposing the host IP and offers **`Test Proxy`** or **`Edit Profile`**.
5. **Manual Window Close Cleanup:** Closing a grid-tiled browser window with the OS close button frees `window grid` slot `0` so the next launched profile fills Slot `0` again, and volatile cache cleanup runs if enabled.

## 5. Technical Anchors (Reference Only)

- **Driver & Session Flow:** `crates/browser/src/resolver/downloader.rs`, `crates/browser/src/manager.rs`, `crates/cli/src/api/handlers/browsers/session.rs`, `crates/cli/src/core/browser/admission.rs`.
- **Console Feedback & Stores:** `console/apps/browsers/src/stores/browsers.ts`, `console/apps/browsers/src/stores/browser-drivers.ts`, `console/apps/browsers/src/views/browsers.vue`, `console/apps/browsers/src/composables/use-browser-actions.ts`.
