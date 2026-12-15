---
id: SPEC-0103
title: Local Gateway Gateway & Live Event Stream
status: implemented
updated: 2026-12-10
depends_on: [SPEC-0102]
---

# SPEC-0103: Local Gateway Gateway & Live Event Stream

## 1. Purpose

Provide one authenticated local gateway (`127.0.0.1:8765`) so CLI, Desktop, Web Console, and editor tools share local state safely and receive live updates.

## 2. Scope

- **In-Scope:**
  - Single local `gateway` HTTP API (`/api/v1/*`), Server-Sent Events stream (`/api/v1/events`), and interactive PTY WebSocket terminal (`/api/v1/terminal/ws`).
  - Safe concurrent reads and serialized writes on local database state.
  - Per-boot bearer token guard plus revocable local access tokens (`opn_tok_*`).
  - Exported OpenAPI document as the shared API contract.
- **Out-of-Scope:**
  - Running competing gateways on the same data root, public internet exposure, or remote cloud callbacks.

## 3. Business Rules

- **BR-1 (Single Active Gateway):** Only one `gateway` owns `127.0.0.1:8765` per data root. Clients probe `/api/v1/health` and connect to the running instance instead of spawning duplicates.
- **BR-2 (Authenticated Protected API):** Within the gateway API, only `/api/v1/health` (plus local interactive API docs outside `/api/v1/*`) is unauthenticated; all protected HTTP, SSE, and WebSocket terminal routes enforce origin rules and require a valid local `gateway token` or active access token (`401` otherwise).
- **BR-3 (Live Broadcast on State Change):** Profile, proxy, task, driver download, settings, and workspace changes broadcast live events so mounted clients stay synchronized without polling.

## 4. Acceptance Scenarios

- **Protected Gateway Enforcement:** Given an active `gateway`, when a client calls `/api/v1/health` without auth it returns `200`, while protected routes without bearer auth return `401`.
- **Live State Broadcast:** Given two connected clients on `/api/v1/events`, when one mutates a workspace profile or task, then the other receives the corresponding change event immediately.

## 5. Technical Anchors

- **Gateway & Auth:** `crates/cli/src/api/`, `crates/cli/openapi.json`, `console/apps/shell/public/openapi.json`.
- **Verification:** `node scripts/local-ci.mjs core`.
