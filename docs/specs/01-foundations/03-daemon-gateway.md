---
id: SPEC-0103
title: Local Daemon Gateway & Live Event Stream
status: implemented
updated: 2026-12-10
depends_on: [SPEC-0102]
---

# SPEC-0103: Local Daemon Gateway & Live Event Stream

## 1. Purpose

Provide one fast, authenticated local HTTP gateway (`127.0.0.1:8765`) so CLI, Desktop, Web Console, and editor tools share local state safely and receive live updates.

## 2. Scope

- **In-Scope:**
  - Single local `daemon` HTTP API (`/api/v1/*`), Server-Sent Events stream (`/api/v1/events`), and local interactive PTY WebSocket terminal (`/api/v1/terminal/ws`).
  - Safe concurrent reads and serialized writes on the local database.
  - Per-boot bearer token guard plus revocable local access tokens (`opn_tok_*`).
  - Exported OpenAPI document as the shared API schema contract.
- **Out-of-Scope:**
  - Running multiple competing daemons on the same data root, public internet exposure, or OAuth cloud callbacks.

## 3. Business Rules

- **BR-1 (Single Active Daemon):** Only one `daemon` owns `127.0.0.1:8765` at a time. New clients check `/api/v1/health` and connect to the running instance instead of spawning duplicates.
- **BR-2 (Authenticated Protected API):** Within the daemon API, only the health check endpoint (plus local interactive API docs outside `/api/v1/*`) is unauthenticated; all protected data, control, and WebSocket terminal routes enforce origin rules and require a valid local `daemon token` or active access token (`401` otherwise).
- **BR-3 (Live Broadcast on State Change):** Profile, proxy, task, driver download, settings, and workspace changes emit live events so open screens update without manual refresh.

## 4. Acceptance Scenarios

- **Independent Lifecycle:** Closing Web Console or Desktop leaves the `daemon` and open `browser sessions` running undisturbed; reopening reconnects to live state.

## 5. Technical Anchors

- **Gateway & Auth:** `crates/cli/src/api/`, `crates/cli/openapi.json`, `console/apps/shell/public/openapi.json`.
- **Verification:** `node scripts/local-ci.mjs core`.
