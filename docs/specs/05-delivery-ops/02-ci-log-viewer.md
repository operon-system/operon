---
id: SPEC-0502
title: Local CI Log Viewer
status: implemented
updated: 2026-12-02
depends_on: [SPEC-0103, SPEC-0203, SPEC-0402, SPEC-0501]
---

# SPEC-0502: Local CI Log Viewer

## Goal
Read and inspect local CI logs (`~/.operon/logs/ci/ci-*.log` and `.ci-cache.json`) inside `@operon/actions` (`/actions/runs`) and MCP `logs_read` (`opn mcp`).

## Contracts and Boundaries
- Allowed paths (`127.0.0.1:8765`): `GET /api/v1/system/ci-logs` reads `^ci-[a-z0-9-]+\.log$`, `.ci-cache.json`, `runs/history.json`, and `runs/run-*.log` under `~/.operon/logs/ci/` (or `$DATA_DIR/logs/ci/`). If none exist, it returns `files: []`. `GET /api/v1/system/ci-logs/{run_id}` fetches a saved run log. `POST /api/v1/system/ci-run` triggers `ALLOWED_CI_SUITES` (`all`, `console`, `core`, `docker`, `glossary`), while [`local-ci.mjs`](../../../scripts/local-ci.mjs) also supports the `vscode` `ci suite`. `DELETE /api/v1/system/ci-logs` and `DELETE /api/v1/system/ci-logs/{run_id}` remove saved run logs.
- Isolation: `@operon/actions` consumes host capabilities only through `@operon/kernel` (never bundles Node `fs` or imports sibling micro-apps).
- Single Source of Truth (SSOT) paths:
  - Log parser and types: `console/apps/actions/src/utils/ci-log-parser.ts`
  - API wrappers and `@operon/sdk` type re-exports: `console/apps/actions/src/api/ci-logs.ts`
  - Store and views: `console/apps/actions/src/{stores/ci-logs.ts,views/}`
  - `daemon` handler: `crates/cli/src/api/handlers/system/ci_logs.rs`
  - MCP tool: `crates/cli/src/commands/mcp/tools/logs.rs`

## Verification
- `node scripts/local-ci.mjs all`
