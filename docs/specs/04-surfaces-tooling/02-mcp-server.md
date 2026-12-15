---
id: SPEC-0402
title: Operon Local MCP Server
status: implemented
updated: 2026-12-14
depends_on: [SPEC-0401, SPEC-0301]
---

# SPEC-0402: Operon Local MCP Server

## 1. Purpose

Let IDEs and AI assistants inspect local Operon runtime health, project files, and local logs, and manage local `browser profiles` and live `browser sessions` over stdio JSON-RPC (`opn mcp`).

## 2. Scope

- **In-Scope:**
  - Stdio JSON-RPC 2.0 server (`opn mcp`) keeping protocol frames strictly on standard output and diagnostics on standard error.
  - Read-only local tools: `status`, `browser_status`, `tree`, and `logs_read`.
  - Full local browser management tools routed strictly through the active local `gateway` (`127.0.0.1:8765`): profile CRUD and `trash` recovery (`browser_list`, `browser_get`, `browser_create`, `browser_update`, `browser_delete`, `browser_restore`), session and window control (`browser_launch`, `browser_stop`, `browser_focus`, `browser_tile`, `browser_sync`), and `cdp` tab/page operations (`browser_tabs`, `browser_navigate`, `browser_screenshot`, `browser_evaluate`, `browser_interact`, `browser_cookies`, `browser_clear_storage`).
- **Out-of-Scope:**
  - Remote account tools, cloud identity tools, or bypassing the local `gateway` to spawn isolated browsers out-of-band.

## 3. Business Rules

- **BR-1 (Local Scope & Single-Gateway Routing):** Tool calls act strictly inside the local host (`~/.operon/` and `127.0.0.1:8765`). Browser profile and session mutations must pass through the active `gateway` HTTP API so admission limits, SQLite state, and PID locks stay consistent across CLI, Console, and MCP clients.
- **BR-2 (Soft-Delete Default on Delete):** `browser_delete` moves profiles into `trash` by default and deletes permanently only when `permanent: true` is passed explicitly.
- **BR-3 (Clean Protocol Framing):** Diagnostic logs never print to standard output so IDE MCP hosts parse JSON-RPC messages reliably.

## 4. Acceptance Scenarios

- **Driver & Status Inspection:** Given an MCP client calling `opn mcp`, when invoking `browser_status` or `status`, then it receives valid JSON containing local driver install state, paths, version, platform, and `mode: "local"`.
- **Full Browser Session Control:** Given an active local `gateway`, when an AI assistant calls `browser_launch`, `browser_navigate`, `browser_interact`, and `browser_screenshot`, then the running Chromium session navigates, interacts over `cdp`, and returns a valid image block without spawning duplicate gateways.

## 5. Technical Anchors

- **MCP Dispatch & Tools:** `crates/cli/src/commands/mcp/`.
- **Verification:** `node scripts/local-ci.mjs core`.
