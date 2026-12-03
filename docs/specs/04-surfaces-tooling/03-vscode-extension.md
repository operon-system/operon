---
id: SPEC-0403
title: VS Code Extension (operon-vscode)
status: implemented
updated: 2026-12-02
depends_on: [SPEC-0103, SPEC-0104, SPEC-0402]
---

# SPEC-0403: VS Code Extension (`operon-vscode`)

## Goal

Let developers list, start, and stop `browser profiles`, `tasks`, `daemon` processes, and MCP configuration inside VS Code using `@operon/sdk`.

## Contracts

- **Package & bundle:** [`extensions/vscode/`](../../../extensions/vscode/package.json) depends on `@operon/sdk` (`file:../../console/packages/sdk`) and compiles with `esbuild` to `dist/extension.cjs` (`vscode ^1.93.0`).
- **Views ([`providers.ts`](../../../extensions/vscode/src/providers.ts)):** Activity Bar `operon` shows `operon.profiles`, `operon.tasks`, and `operon.processes`.
- **Commands ([`extension.ts`](../../../extensions/vscode/src/extension.ts)):** `operon.refresh`, `operon.launchProfile`, `operon.stopProfile`, `operon.copyCdpUrl`, `operon.killAllSessions`, `operon.toggleTaskStatus`, `operon.stopProcess`, `operon.configureMcp`, `operon.openConsole`, and `operon.checkConnection`.
- **Auth & live refresh:** `readLocalDaemonToken()` reads `OPERON_DAEMON_TOKEN`, `$DATA_DIR/daemon/daemon.token`, or `~/.operon/daemon/daemon.token`, and passes it to `createOperonClient` + `subscribeOperonEvents` (`SPEC-0103`).
- **MCP setup ([`mcp.ts`](../../../extensions/vscode/src/mcp.ts)):** `buildMcpConfigPatch()` adds `servers.operon = { type: "stdio", command: "operon", args: ["mcp"] }` into `.vscode/mcp.json` without removing existing servers (`SPEC-0402`).

## Verification

- `node scripts/local-ci.mjs vscode` (`typecheck`, `build`, `test`)
