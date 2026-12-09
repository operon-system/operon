---
id: SPEC-0204
title: Local Secrets, Access Tokens & AI Chat
status: implemented
updated: 2026-12-09
depends_on: [SPEC-0102, SPEC-0103, SPEC-0201, SPEC-0202]
---

# SPEC-0204: Local Secrets, Access Tokens & AI Chat

## 1. Purpose

Give operators encrypted storage for account credentials (`secrets`), revocable local bearer tokens (`access tokens`) for scripts and external tools, and a workspace-aware AI chat workbench on the same local machine.

## 2. Scope

- **In-Scope:**
  - Local `secret` CRUD with copy helpers and optional deletion confirmation.
  - Local `access token` management (`opn_tok_*` hashed in SQLite) with prefix display, expiry status, and instant revoke.
  - `@operon/chat` local threads, checkpoints, AI settings persisted in daemon storage, and workspace-aware query tools (`list_browser_profiles`, `list_tasks`).
- **Out-of-Scope:**
  - External secrets servers, cloud secret syncing, or shared team token sharing.
  - Remote cloud workspace assumptions inside AI Chat.

## 3. Business Rules

- **BR-1 (Encrypted Secrets At Rest):** Account `secret` payloads are encrypted with AES-256-GCM before disk write (`~/.operon/system/secrets.json`) and never written in plaintext to logs or Git.
- **BR-2 (Irreversible Token Hashing):** Created access tokens reveal their full plaintext key once at creation time; SQLite stores only a SHA-256 digest and short preview prefix. Revoking a token blocks its daemon access immediately.
- **BR-3 (Active Workspace Chat Context):** When the user switches `workspace`, `@operon/chat` assistant tools query only the newly active workspace's profiles and tasks while threads and chat settings stay saved locally.

## 4. Acceptance Scenarios

- **Token Revoke:** Given an active `opn_tok_*` token calling `/api/v1/browsers`, clicking Revoke causes subsequent calls using that token to return `401 Unauthorized`.
- **Secret Isolation:** Saving an account credential stores ciphertext on disk; plaintext never appears in `secrets.json`.

## 5. Technical Anchors

- **Apps:** `console/apps/secrets/`, `console/apps/access-tokens/`, `console/apps/chat/`.
- **Backend:** `crates/cli/src/api/handlers/`, `crates/cli/src/infrastructure/db/`.
- **Verification:** `node scripts/local-ci.mjs core && node scripts/local-ci.mjs console`.
