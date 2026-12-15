---
id: SPEC-0204
title: Local Secrets, Access Tokens & AI Chat
status: implemented
updated: 2026-12-10
depends_on: [SPEC-0102, SPEC-0103, SPEC-0201, SPEC-0202, SPEC-0203]
---

# SPEC-0204: Local Secrets, Access Tokens & AI Chat

## 1. Purpose

Give operators encrypted local credential storage (`secrets`), revocable bearer keys (`access tokens`) for local automation scripts, and a workspace-aware AI chat workbench.

## 2. Scope

- **In-Scope:**
  - Local `secret` CRUD with safe clipboard copy and optional delete confirmation.
  - Local `access token` management (`opn_tok_*`) with one-time creation reveal, preview prefix, expiry check, and instant revocation.
  - `@operon/chat` threads, checkpoints, AI settings persisted in gateway storage, and active-workspace query tools (`list_browser_profiles`, `list_tasks`).
- **Out-of-Scope:**
  - External secret servers, cloud secret syncing, or shared team token sharing.

## 3. Business Rules

- **BR-1 (Encrypted Secrets At Rest):** Account `secret` values encrypt with AES-256-GCM before disk write (`SPEC-0102`) and are never returned over list APIs or written in plaintext to logs or Git.
- **BR-2 (Irreversible Token Hashing):** Access tokens reveal their full plaintext key once on creation; local storage retains only a SHA-256 hash and preview prefix, and revoking a token blocks API access immediately.
- **BR-3 (Active Workspace Chat Context):** When switching `workspace`, `@operon/chat` assistant tools query only the newly active workspace's profiles and tasks while threads and chat settings persist locally.

## 4. Acceptance Scenarios

- **Token Revoke:** Given an active `opn_tok_*` token calling `/api/v1/browsers`, when the operator clicks Revoke, then subsequent calls with that token immediately return `401 Unauthorized`.
- **Secret Isolation:** Given a saved account credential, when stored on disk and listed by UI, then list endpoints return only secret names and `secrets.json` holds ciphertext only.

## 5. Technical Anchors

- **Apps:** `console/apps/secrets/`, `console/apps/access-tokens/`, `console/apps/chat/`.
- **Backend:** `crates/cli/src/api/handlers/`, `crates/cli/src/infrastructure/db/`.
- **Verification:** `node scripts/local-ci.mjs core && node scripts/local-ci.mjs console`.
