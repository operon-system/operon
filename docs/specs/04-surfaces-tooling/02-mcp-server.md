---
id: SPEC-0402
title: Operon Local MCP Server
status: implemented
updated: 2026-12-08
depends_on: [SPEC-0401]
---

# SPEC-0402: Operon Local MCP Server

## 1. Purpose

Let IDEs and AI coding assistants inspect local Operon runtime health, installed `browser drivers`, project files, and local logs directly over stdio JSON-RPC (`opn mcp`).

## 2. Scope

- **In-Scope:**
  - Stdio JSON-RPC 2.0 server (`opn mcp`) keeping protocol framing clean on `stdout` and diagnostics on `stderr`.
  - Four read-only local tools: `status` (`mode: "local"`), `browser_status`, `tree`, and `logs_read`.
- **Out-of-Scope:**
  - Remote account tools, cloud identity tools, or destructive browser writes via MCP.

## 3. Business Rules

- **BR-1 (Read-Only Local Scope):** Tool calls report only local `daemon` status, local `browser driver` state, filtered directory trees (excluding `node_modules`, `.git`, `target`), and `~/.operon/logs/` tails (`1`–`500` lines).
- **BR-2 (Clean Framing):** No log text may leak onto `stdout` so IDE MCP hosts parse every JSON-RPC frame reliably.

## 4. Acceptance Scenarios

- **Driver Inspection:** Calling `browser_status` through MCP returns installed versions, active version, binary paths, and local disk size with `mode: "local"`.

## 5. Technical Anchors

- **MCP Dispatch & Tools:** `crates/cli/src/commands/mcp/`.
- **Verification:** `node scripts/local-ci.mjs core`.
