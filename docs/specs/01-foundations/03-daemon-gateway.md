---
id: SPEC-0103
title: Local Daemon Gateway & Live Event Stream
status: implemented
updated: 2026-12-08
depends_on: [SPEC-0102]
---

# SPEC-0103: Local Daemon Gateway & Live Event Stream

## 1. Purpose

Provide one fast, authenticated local HTTP gateway (`127.0.0.1:8765`) so CLI, Desktop, Web Console, and IDE tools share SQLite state safely under parallel reads/writes and receive live updates.

## 2. Scope

- **In-Scope:**
  - Single local `daemon` HTTP API (`/api/v1/*`) and Server-Sent Events stream (`/api/v1/events`).
  - Concurrent read / serialized write access to local SQLite (`WAL` + `foreign_keys = ON`).
  - Per-boot bearer token guard (`daemon.token`) + revocable user API keys (`opn_tok_*`).
  - Exported OpenAPI document as the single API schema contract.
- **Out-of-Scope:**
  - Running multiple competing daemons on the same data root, public internet exposure, or OAuth cloud callbacks.

## 3. Business Rules

- **BR-1 (Single Active Daemon):** Only one `daemon` owns `127.0.0.1:8765` at a time. New clients check `/api/v1/health` and connect to the running instance instead of spawning duplicates.
- **BR-2 (Authenticated Protected Routes):** Only `/api/v1/health` is public; all other `/api/v1/*` routes require a valid local `daemon token` or active access token (`401` otherwise).
- **BR-3 (Live Broadcast on State Change):** Profile, proxy, task, driver download, settings, and workspace changes emit SSE events so open views update without manual refresh.

## 4. Acceptance Scenarios

- **Independent Lifecycle:** Closing Web Console leaves the `daemon` and open `browser sessions` running undisturbed; reopening reconnects to live state.

## 5. Technical Anchors

- **Gateway & Auth:** `crates/cli/src/api/routes.rs`, `crates/cli/src/api/middleware.rs`, `crates/cli/openapi.json`.
- **Verification:** `node scripts/local-ci.mjs core`.
