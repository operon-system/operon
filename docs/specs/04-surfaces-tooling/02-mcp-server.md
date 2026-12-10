---
id: SPEC-0402
title: Operon Local MCP Server
status: implemented
updated: 2026-12-10
depends_on: [SPEC-0401]
---

# SPEC-0402: Operon Local MCP Server

## 1. Purpose

Let IDEs and AI coding assistants inspect local Operon runtime health, installed `browser drivers`, project files, and local logs over stdio JSON-RPC (`opn mcp`).

## 2. Scope

- **In-Scope:**
  - Stdio JSON-RPC 2.0 server (`opn mcp`) keeping protocol frames strictly on standard output and diagnostics on standard error.
  - Four read-only local tools: `status`, `browser_status`, `tree`, and `logs_read`.
- **Out-of-Scope:**
  - Remote account tools, cloud identity tools, or destructive browser mutations via MCP.

## 3. Business Rules

- **BR-1 (Read-Only Local Scope):** Tool calls inspect only local runtime health (`mode: "local"` in `status`), `browser driver` summary (`browser_status`), filtered workspace directory trees (excluding hidden items and build folders), and bounded `~/.operon/logs/` tails (`1`–`500` lines).
- **BR-2 (Clean Protocol Framing):** Diagnostic logs never print to standard output so IDE MCP hosts parse JSON-RPC messages reliably.

## 4. Acceptance Scenarios

- **Driver & Status Inspection:** Given an MCP client calling `opn mcp`, when invoking `browser_status` or `status`, then it receives valid JSON containing local driver install state, paths, version, platform, and `mode: "local"`.

## 5. Technical Anchors

- **MCP Dispatch & Tools:** `crates/cli/src/commands/mcp/`.
- **Verification:** `node scripts/local-ci.mjs core`.
