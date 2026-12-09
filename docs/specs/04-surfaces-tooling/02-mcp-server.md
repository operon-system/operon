---
id: SPEC-0402
title: Operon Local MCP Server
status: implemented
updated: 2026-12-09
depends_on: [SPEC-0401]
---

# SPEC-0402: Operon Local MCP Server

## 1. Purpose

Let IDEs and AI coding assistants inspect local Operon runtime health, installed `browser drivers`, project files, and local logs directly over stdio JSON-RPC (`opn mcp`).

## 2. Scope

- **In-Scope:**
  - Stdio JSON-RPC 2.0 server (`opn mcp`) keeping protocol framing clean on standard output and diagnostics on standard error.
  - Four read-only local tools: `status`, `browser_status`, `tree`, and `logs_read`.
- **Out-of-Scope:**
  - Remote account tools, cloud identity tools, or destructive browser writes via MCP.

## 3. Business Rules

- **BR-1 (Read-Only Local Scope):** Tool calls report only local runtime health (`mode: "local"` in `status`), `browser driver` summary (`browser_status`), filtered workspace directory trees (excluding hidden items and build folders like `node_modules`, `.git`, `target`, `dist`), and `~/.operon/logs/` tails (`1`–`500` lines).
- **BR-2 (Clean Framing):** Diagnostic output never leaks onto standard output so IDE MCP hosts parse JSON-RPC messages reliably.

## 4. Acceptance Scenarios

- **Driver Inspection:** Calling `browser_status` through MCP returns install status, binary path, pinned version, host platform, and local disk size (`status` includes both `mode: "local"` and the browser summary).

## 5. Technical Anchors

- **MCP Dispatch & Tools:** `crates/cli/src/commands/mcp/`.
- **Verification:** `node scripts/local-ci.mjs core`.
