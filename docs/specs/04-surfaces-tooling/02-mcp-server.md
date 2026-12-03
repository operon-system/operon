---
id: SPEC-0402
title: Operon MCP Server
status: implemented
updated: 2026-12-02
depends_on: [SPEC-0401]
---

# SPEC-0402: Operon MCP Server

## Goal

Let IDEs and AI tools read local Operon status, directory trees, and `ci log` / `daemon` logs over MCP (`JSON-RPC 2.0` on stdio).

## Contracts

- Command and framing: `operon mcp` (`opn mcp`) in [`commands/mcp/`](../../../crates/cli/src/commands/mcp/mod.rs) uses line-delimited JSON-RPC 2.0 on `stdin` and `stdout` (`protocolVersion: "2024-11-05"`). It writes logs to `stderr` only.
- **Methods:** `initialize`, `ping`, `tools/list`, `tools/call`, `resources/list`, `prompts/list` ([`registry.rs`](../../../crates/cli/src/commands/mcp/registry.rs)). `notifications/*` receive no reply.
- **Tools:**
  - `status`: Cloud `device` identity, `daemon` health (`:8765`), and `browser driver` status ([`status.rs`](../../../crates/cli/src/commands/mcp/tools/status.rs)).
  - `cloud_whoami`: Cloud pairing identity, `device` ID, and active `workspace` ([`status.rs`](../../../crates/cli/src/commands/mcp/tools/status.rs)).
  - `browser_status`: Installed `browser driver` version, path, and disk usage ([`status.rs`](../../../crates/cli/src/commands/mcp/tools/status.rs)).
  - `tree`: Directory tree scan (`depth` default `3`, max `10`; skips `.git`, `node_modules`, `target`, `dist`, `build`, `.turbo`, `.output`, `.next`) ([`tree.rs`](../../../crates/cli/src/commands/mcp/tools/tree.rs)).
  - `logs_read`: Reads `~/.operon/logs/` (`source`: `ci` or `daemon`, optional `suite`, `errors_only`, `search`, `tail` `1`–`500`) ([`logs.rs`](../../../crates/cli/src/commands/mcp/tools/logs.rs)).

## Verification

- `node scripts/local-ci.mjs core`
