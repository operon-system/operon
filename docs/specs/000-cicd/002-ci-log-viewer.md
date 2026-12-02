---
id: CICD-002
title: Local CI Log Viewer
status: implemented
updated: 2026-12-02
---

# CICD-002: Local CI Log Viewer

## Goal
Read and inspect local CI logs (`~/.operon/logs/ci/ci-*.log` and `.ci-cache.json`) inside `@operon/actions` (`/actions/runs`) and MCP `logs_read` (`opn mcp`).

## Contracts & Boundaries
- **Allowed paths (`127.0.0.1:8765`):** `GET /api/v1/system/ci-logs` reads only `^ci-[a-z0-9-]+\.log$` and `.ci-cache.json` under `~/.operon/logs/ci/` (or `$DATA_DIR/logs/ci/`), returning `files: []` when missing. `POST /api/v1/system/ci-run` triggers `ALLOWED_CI_SUITES` (`all`, `console`, `core`, `docker`, `glossary`), while CLI runner [`local-ci.mjs`](../../../scripts/local-ci.mjs) also supports the `vscode` suite. `DELETE /api/v1/system/ci-logs` and `DELETE /api/v1/system/ci-logs/{run_id}` remove saved run logs.
- **Isolation:** `@operon/actions` consumes host capabilities only through `@operon/kernel` (never bundles Node `fs` or imports sibling micro-apps).
- **SSOT:** Parser/types in `console/apps/actions/src/{api/ci-logs.ts,stores/ci-logs.ts,views/}`; `daemon` handler in `crates/cli/src/api/handlers/system/ci_logs.rs`; MCP tool in `crates/cli/src/commands/mcp/tools/logs.rs`.

## Verification
- `node scripts/local-ci.mjs all`
