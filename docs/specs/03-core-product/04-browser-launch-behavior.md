---
id: SPEC-0304
title: Browser Launch, Missing Driver & Failure Recovery Behavior
status: draft
updated: 2026-12-08
depends_on: [SPEC-0202, SPEC-0301, SPEC-0302, SPEC-0303]
---

# SPEC-0304: Browser Launch, Missing Driver & Failure Recovery Behavior

> **Status Note (`draft`):** This specification defines the target **User Behavior & Error Recovery Commitments** for MVP hardening. Items marked **Gap vs Current MVP** are not yet built and wait for an implementation plan after business approval.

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
| **Auto driver profile launched with zero drivers installed** | Downloads LTS inside the launch call without UI percentage updates (`spinner` hangs blindly); batch launches can race on temp archives. | **BR-1 (Unified Auto-Download With Live Progress):** Starting a profile automatically downloads the needed `browser driver` (`Auto` resolves active/LTS; pinned version downloads that exact release) instead of failing with CLI-only hints. UI shows `Downloading Driver v... (XX%)` and a `Cancel` action. |
| **Pinned driver profile (`v142`) launched while `v142` is not installed** | Fails immediately with an error instructing the user to run CLI `opn browser install`. | Covered uniformly by **BR-1**: UI auto-downloads the missing pinned version unless the user cancels or selects an installed version. |
| **Multiple profiles launched together needing the same missing driver** | Multiple launch requests risk duplicate download work or temp file contention. | **BR-2 (Single-Flight Shared Download Lock):** Concurrent launches needing the same driver version attach to **one single download job**. Progress displays on every waiting row, and browser spawns begin sequentially only after install completes. Network download time does not consume session concurrency slots. |
| **Driver download fails (network drop, host 403/timeout, disk full, bad SHA-256 checksum, or user cancel)** | Failed launch surfaces a generic HTTP 500 error without structured recovery buttons or guaranteed partial temp cleanup. | **BR-3 (Safe Rollback & Clear Recovery):** Any failed or canceled download deletes incomplete temporary archives and broken directories, returns the `browser profile` safely to `Stopped` with cookies/data untouched, classifies the cause (*Network unreachable*, *Insufficient disk space*, *Checksum mismatch*, or *Timeout*), and offers two direct buttons: **`Retry download`** and **`Open Drivers`**. |
| **User switches `workspace` or closes Console tab while download runs** | Works at daemon level for `/drivers`, lacks unified launch attachment state. | **BR-4 (Background Persistence):** Because downloads run in the local `daemon`, switching workspaces or reloading Console leaves the download running; reopening attaches to the live progress percentage. |

### Group B — Batch Launch & Host Safety Limits

- **BR-5 (Partial Batch Reporting):** Selecting N `browser profiles` and triggering **Start All / Batch Launch** staggers launches (`launchStaggerMs`). If host CPU, free RAM, or max session limits allow only M of N (`429`), already-started M sessions keep running normally, and UI displays a clear summary (`"Started M of N profiles. K skipped: <reason>"`) rather than silent partial failure.

### Group C — Duplicate Starts, Live Edits & Delete Protections

- **BR-6 (Idempotent Double-Click Protection):** Clicking Start twice quickly on one profile locks per profile ID and returns the existing running session (`wsUrl`), never spawning two Chromium processes against the same profile folder.
- **BR-7 (Non-Blocking Edits While Running):** Operators can edit profile fields while a session runs without crashing Chromium; UI displays a clear notice that changes to `browser driver`, `fingerprint`, and `proxy` take effect on the next launch.
- **BR-8 (Safe Delete Guards):**
  - Moving a running `browser profile` to Trash warns the operator and stops the active session first before Trash move (never deletes open Chromium lock files mid-flight).
  - Deleting a `browser driver` that is active/LTS or currently attached to a running `browser session` is blocked (`409`) with a clear explanation of which sessions or default status depend on it.

### Group D — Proxy Failure & Network Isolation

- **BR-9 (Fail-Closed Launch Block):** When `proxyFailClosed` is enabled and the assigned `proxy pool` item is missing/disabled or fails reachability, Launch aborts before opening Chromium, explains that direct host IP exposure was prevented, and offers **`Test Proxy`** or **`Edit Profile`**.

### Group E — Offline Daemon, Manual Window Close & Crash Hygiene

- **BR-10 (Honest Offline Feedback):** If the local `daemon` (`:8765`) is stopped when UI triggers Start/Create/Save, Console shows an actionable **"Operon daemon unreachable"** banner with **`Retry`** and never mimics success.
- **BR-11 (Manual Window `X` Close & Crash Cleanup):** Closing a Chromium window manually via the OS titlebar triggers the same cleanup as UI Stop: frees localhost `proxy forwarder`, returns the Window Grid slot for reuse, clears volatile cache when enabled (keeping cookies intact), records `session_stop`, and flips UI status back to `Stopped`.
- **BR-12 (UI Independent From Sessions):** Refreshing or closing Console / Desktop leaves all running `browser sessions` alive; reopening re-attaches live status controls.

## 4. Acceptance Scenarios

1. **First-Time User Missing Driver:** Given a fresh install with zero downloaded `browser drivers`, when a user creates a `browser profile` (Auto or pinned `v148`) and clicks **Start**, the UI displays `Downloading Driver v148... (XX%)` instead of a generic error or silent spinner, then launches Chromium immediately upon install completion.
2. **Download Network Failure:** Given a simulated network disconnect halfway through Driver download, then the download stops safely, temporary archive files are removed, profile status returns to `Stopped`, and the UI shows `"Network error while downloading Driver"` with clickable **`Retry`** and **`Open Drivers`** buttons.
3. **Batch Launch Shared Download & Cap Hit:** Given 5 stopped profiles all using an uninstalled `v148` driver and `maxConcurrentSessions = 3`, clicking **Batch Start** triggers **one** `v148` download, starts 3 profiles into Grid slots `0..2`, leaves the other 2 stopped, and summarizes `"Started 3 of 5 profiles (max session cap reached for 2)"`.
4. **Proxy Missing Under Fail-Closed:** Given a profile bound to a deleted pool proxy while `proxyFailClosed = true`, clicking **Start** blocks launch without opening Chromium and surfaces `"Assigned proxy unavailable — launch blocked to protect host IP"`.
5. **Manual Window Close Cleanup:** Closing a grid-tiled browser window with the OS close button frees Grid slot `0` so the next launched profile fills Slot `0` again, and volatile cache cleanup runs if enabled.

## 5. Technical Anchors (Reference Only)

- **Driver & Session Flow:** `crates/browser/src/resolver/downloader.rs`, `crates/browser/src/manager.rs`, `crates/cli/src/api/handlers/browsers/session.rs`, `crates/cli/src/core/browser/admission.rs`.
- **Console Feedback & Stores:** `console/apps/browsers/src/stores/browsers.ts`, `console/apps/browsers/src/stores/browser-drivers.ts`, `console/apps/browsers/src/views/browsers.vue`.
- **Next Step (Upon Approval):** Create a separate technical implementation plan covering single-flight driver setup, structured error codes, UI download/cancel controls, and automated tests.
