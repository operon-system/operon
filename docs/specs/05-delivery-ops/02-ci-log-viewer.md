---
id: SPEC-0502
title: Local CI Run & Log Inspector (@operon/actions)
status: implemented
updated: 2026-12-10
depends_on: [SPEC-0103, SPEC-0203, SPEC-0501]
---

# SPEC-0502: Local CI Run & Log Inspector (`@operon/actions`)

## 1. Purpose

Give developers an in-console dashboard (`/actions/runs`) to trigger allowed local CI suites, inspect saved output logs safely, and prune old runs without opening raw terminal log folders.

## 2. Scope

- **In-Scope:**
  - Listing, reading, triggering allowed suites (`all`, `console`, `core`, `docker`, `glossary`) or local GitHub Actions CI workflows/jobs, and deleting saved run logs under `~/.operon/logs/ci/`.
  - Live run status streaming via the local `gateway` event bus.
- **Out-of-Scope:**
  - Arbitrary filesystem path browsing outside the CI log directory or running arbitrary unapproved shell commands.

## 3. Business Rules

- **BR-1 (Strict Log Path Sandbox):** The `gateway` only serves and deletes saved CI run logs inside `~/.operon/logs/ci/`.
- **BR-2 (Allowed Suites & CI Workflows Only):** Trigger endpoints accept only whitelisted `ci suite` targets or verified local CI workflow/job definitions.

## 4. Acceptance Scenarios

- **Inspect & Prune:** Given a developer in `/actions/runs`, when triggering an allowed suite and deleting the finished run afterward, then live logs stream in real time during execution and disappear on delete.

## 5. Technical Anchors

- **App & Handler:** `console/apps/actions/`, `crates/cli/src/api/handlers/system/ci_logs.rs`.
- **Verification:** `node scripts/local-ci.mjs all`.
