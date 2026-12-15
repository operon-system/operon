---
id: SPEC-0102
title: Local Storage & Encrypted Secrets Contract
status: implemented
updated: 2026-12-10
depends_on: [SPEC-0100]
---

# SPEC-0102: Local Storage & Encrypted Secrets Contract

## 1. Purpose

Keep all operational state, browser folders, and saved credentials on the user's own machine without remote servers, cloud sync, or unencrypted secret storage.

## 2. Scope

- **In-Scope:**
  - Single local root under `~/.operon/` for browser folders, local database state, encrypted secrets, gateway auth files, and logs.
  - Forward additive local database schema upgrades across versions.
  - Encryption at rest for saved account `secrets` and inline `proxy` credentials.
- **Out-of-Scope:**
  - Remote databases, multi-tenant user servers, cloud syncing, or fallback shims masking missing columns.

## 3. Business Rules

- **BR-1 (Single Local Data Root):** Every runtime artifact lives strictly under `~/.operon/` (`bin/`, `apps/desk/`, `apps/web/`, `browser/`, `gateway/`, `data/`, `logs/`, `system/`).
- **BR-2 (Fail-Fast Schema Integrity):** Startup schema upgrades migrate older local SQLite databases forward and fail fast on invalid state instead of keeping obsolete remote sync tables.
- **BR-3 (Encrypted Credentials At Rest):** Saved account `secrets` and inline `proxy` credentials encrypt with AES-256-GCM using a local machine key and write atomically so plaintext passwords never touch secret files or logs; workspace entities, notifications, and chat settings persist in local SQLite.

## 4. Acceptance Scenarios

- **Database Upgrade Continuity:** Given an older local database on disk, when the `gateway` starts on a newer release, then additive migrations preserve existing `workspaces`, `browser profiles`, `proxies`, and `tasks`.

## 5. Technical Anchors

- **Storage Owners:** `crates/cli/src/infrastructure/db/`, `crates/cli/src/core/`.
- **Verification:** `node scripts/local-ci.mjs core`.
