---
id: SPEC-0102
title: Local Storage & Encrypted Secrets Contract
status: implemented
updated: 2026-12-08
depends_on: [SPEC-0100]
---

# SPEC-0102: Local Storage & Encrypted Secrets Contract

## 1. Purpose

Keep all operational state, browser folders, and saved credentials safely on the user's own machine without hidden remote servers or unencrypted secret storage.

## 2. Scope

- **In-Scope:**
  - Single local root under `~/.operon/` (profiles, drivers, SQLite database, encrypted secrets, logs).
  - Transactional SQLite migrations as schema versions evolve.
  - AES-256-GCM encryption for stored credentials and atomic file replacement.
- **Out-of-Scope:**
  - Remote databases, Postgres RLS, cloud syncing, or fallback shims hiding missing schema columns.

## 3. Business Rules

- **BR-1 (Single Local Data Root):** Every runtime artifact belongs strictly under `~/.operon/` (`bin/`, `apps/desk/`, `browser/`, `data/`, `logs/`, `system/`).
- **BR-2 (Fail-Fast Schema Integrity):** Schema changes use explicit forward migrations. Systems fail fast with clear errors instead of inventing compatibility shims.
- **BR-3 (No Plaintext Credentials on Disk):** Sensitive passwords, keys, and tokens encrypt with AES-256-GCM using the local machine key (`~/.operon/system/.secret_key`) and write atomically.

## 4. Acceptance Scenarios

- **Database Migration & Recovery:** Opening an older local SQLite database applies additive migrations without losing existing `workspaces`, `browser profiles`, `proxies`, or `tasks`.

## 5. Technical Anchors

- **Storage Owners:** `crates/cli/src/infrastructure/db/`, `crates/cli/src/core/secrets.rs`.
- **Verification:** `node scripts/local-ci.mjs core`.
