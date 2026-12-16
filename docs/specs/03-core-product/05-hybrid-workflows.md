---
id: SPEC-0305
title: Hybrid Action-Block Workflows
status: in_progress
updated: 2026-12-16
depends_on: [SPEC-0102, SPEC-0103, SPEC-0202, SPEC-0203, SPEC-0204, SPEC-0205, SPEC-0301, SPEC-0302, SPEC-0303]
---

# SPEC-0305: Hybrid Action-Block Workflows

## 1. Purpose

Let operators capture real browser actions or draft reusable `action_blocks` (`uniqueId` + parameters), combine them into local `workflow_definitions`, and run them reliably across one or more `browser profiles` with fallback selectors, versioned AI self-healing (`v1 -> v2`), `vault://` secret injection, and `ApprovalGate` checkpoints.

## 2. Scope

- **In-Scope:**
  - Workspace-scoped `action_blocks` (`uniqueId`, `version`, parameter schema, ordered steps, fallback selectors, and `v2` heal candidates).
  - Workspace-scoped `workflow_definitions` run manually or in batches across target `browser profiles` inside the same `workspace`.
  - Isolated-world DOM action recording (`click`, `input`, `navigate`) on active `browser sessions` (`crates/browser`).
  - Deterministic Rust `CdpSession` step playback honoring `SPEC-0303` admission caps and fail-closed proxy checks.
  - Step-level `ApprovalGate` pauses (`awaiting_approval`) with `Allow once` and `Block` resolution over HTTP API and SSE.
  - Runtime `vault://<key>` lookup against the AES-256-GCM local secret store without storing or logging plaintext secrets.
  - Dedicated `@operon/workflows` micro-app and `opn mcp` workflow tools.
- **Deferred (Phase 2):**
  - Persistent background cron and interval schedule triggers.
  - Full 2D node-graph canvas editor with nested loops.
- **Out-of-Scope:**
  - Cloud workflow sync, remote workers, or hosted credential storage.

## 3. Business Rules

- **BR-1 (Same-Workspace Ownership):** A `workflow_definition` and all target `browser profiles` must share the exact same `workspace`. Cross-workspace runs fail immediately with `409 Conflict`.
- **BR-2 (Secret Zero-Leak Boundary):** Steps referencing `vault://<key>` resolve plaintext strictly in memory right before CDP typing. Plaintext secrets never appear in workflow JSON, SQLite `logs`, SSE events, or AI recovery context.
- **BR-3 (Fail-Closed Approval Gates):** Any step tagged `is_sensitive` or `ApprovalGate` pauses the `job` (`awaiting_approval`) until the operator approves or blocks it; disconnected or timed-out gates cancel safely without running the step.
- **BR-4 (Versioned Self-Healing):** Playback tries primary and fallback selectors first at zero AI cost. When AI recovery proposes an updated selector, the candidate saves alongside `v1` so the operator can promote `v2` or roll back to `v1`.
- **BR-5 (Admission Cap & Fail-Closed Proxy):** Batch workflow runs queue through the global concurrency cap (`SPEC-0303`) and verify proxies before launching profiles.

## 4. Acceptance Scenarios

- **Record and Parameterize Block:** Given a running profile, when an operator starts recording, interacts with a page, and saves a block `fb.comment.v2`, then the block stores steps and parameter names in local SQLite.
- **Approval Gate Pause and Resume:** Given a workflow with an `ApprovalGate` step, when the operator starts a run, then status moves to `awaiting_approval` until `Allow once` finishes the run or `Block` cancels it.
- **Vault Secret Masking:** Given a type step using `vault://demo_key`, when playback runs, then CDP types the decrypted secret while `logs` record only `vault://***`.

## 5. Technical Anchors

- **Browser CDP:** `crates/browser/src/cdp/recorder.rs`, `crates/browser/src/cdp/element.rs`.
- **Gateway & DB:** `crates/cli/src/infrastructure/db/automation.rs`, `crates/cli/src/core/automation/`, `crates/cli/src/api/handlers/workflows.rs`, `crates/cli/src/commands/mcp/tools/workflows.rs`.
- **Console UI:** `console/apps/workflows/`.
- **Verification:** `node scripts/local-ci.mjs core && node scripts/local-ci.mjs console`.
