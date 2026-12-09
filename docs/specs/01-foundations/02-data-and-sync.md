---
id: SPEC-0102
title: Local Storage & Encrypted Secrets Contract
status: implemented
updated: 2026-12-09
depends_on: [SPEC-0100]
---

# SPEC-0102: Local Storage & Encrypted Secrets Contract

## 1. Purpose

Keep all operational state, browser folders, and saved credentials safely on the user's own machine without hidden remote servers or unencrypted secret storage.

## 2. Scope

- **In-Scope:**
  - Single local root under `~/.operon/` for profiles, drivers, SQLite state, encrypted secrets, daemon auth files, and logs.
  - Safe additive SQLite schema evolution across app upgrades.
  - Local encryption at rest for saved account `secrets` and inline `proxy` credentials.
- **Out-of-Scope:**
  - Remote databases, multi-tenant user servers, cloud syncing, or fallback shims hiding missing schema columns.

## 3. Business Rules

- **BR-1 (Single Local Data Root):** Every runtime artifact belongs strictly under `~/.operon/` (`bin/`, `apps/desk/`, `browser/`, `daemon/`, `data/`, `logs/`, `system/`).
- **BR-2 (Fail-Fast Schema Integrity):** Startup schema updates migrate older local SQLite databases forward and fail fast on invalid state rather than inventing remote sync shims.
- **BR-3 (Encrypted Credentials At Rest):** Saved account `secrets` and inline `proxy` credentials encrypt with AES-256-GCM using a local machine key and save atomically so plaintext passwords never touch disk or logs (other workspace settings, notifications, and chat settings persist in local SQLite).

## 4. Acceptance Scenarios

- **Database Upgrade Continuity:** Opening an older local SQLite database preserves existing `workspaces`, `browser profiles`, `proxies`, and `tasks`.

## 5. Technical Anchors

- **Storage Owners:** `crates/cli/src/infrastructure/db/`, `crates/cli/src/core/`.
- **Verification:** `node scripts/local-ci.mjs core`.
