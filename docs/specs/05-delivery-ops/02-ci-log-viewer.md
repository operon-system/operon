---
id: SPEC-0502
title: Local CI Run & Log Inspector (@operon/actions)
status: implemented
updated: 2026-12-08
depends_on: [SPEC-0103, SPEC-0203, SPEC-0402, SPEC-0501]
---

# SPEC-0502: Local CI Run & Log Inspector (`@operon/actions`)

## 1. Purpose

Give developers an in-console dashboard (`/actions/runs`) to trigger allowed local CI suites, inspect saved output logs safely, and prune old log runs without digging into terminal log folders.

## 2. Scope

- **In-Scope:**
  - Listing, reading, triggering (`all`, `console`, `core`, `docker`, `glossary`), and deleting saved local CI logs under `~/.operon/logs/ci/`.
  - Real-time run status updates via local `daemon` SSE.
- **Out-of-Scope:**
  - Arbitrary filesystem path browsing outside the whitelisted CI log directory or running unapproved shell commands.

## 3. Business Rules

- **BR-1 (Strict Log Path Sandbox):** The `daemon` only serves and deletes files matching the standard local CI log patterns inside `~/.operon/logs/ci/`.
- **BR-2 (Allowed Suites Only):** Trigger endpoints accept only whitelisted `ci suite` keys.

## 4. Acceptance Scenarios

- **Inspect & Prune:** Running a suite from `/actions/runs` records a timestamped run log viewable in `/actions/runs/:runId` and removable via Delete.

## 5. Technical Anchors

- **App & Handler:** `console/apps/actions/`, `crates/cli/src/api/handlers/system/ci_logs.rs`.
- **Verification:** `node scripts/local-ci.mjs all`.
