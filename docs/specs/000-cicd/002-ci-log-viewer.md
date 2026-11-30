---
id: CICD-002
title: Local CI Log Viewer
status: implemented
updated: 2026-11-30
---

# CICD-002: Local CI Log Viewer

## Goal
Parse and inspect local CI logs (`~/.operon/logs/ci/ci-*.log` and `.ci-cache.json`) inside `@operon/logs` (`/logs`) and MCP `logs_read` (`opn mcp`).

## Contracts & Boundaries
- **Read-only whitelist (`127.0.0.1:8765`):** `GET /api/v1/system/ci-logs` reads only `^ci-[a-z0-9-]+\.log$` and `.ci-cache.json` under `~/.operon/logs/ci/` (or `$DATA_DIR/logs/ci/`), returning `files: []` when absent. `POST /api/v1/system/ci-run` triggers whitelisted suites only (`all`, `console`, `core`, `docker`, `glossary`).
- **Isolation:** `@operon/logs` consumes host capabilities strictly through `@operon/kernel` (never bundles Node `fs` or imports sibling apps).
- **SSOT:** Parser/types in `console/apps/logs/src/{api/ci-logs.ts,stores/}`; daemon handler in `crates/cli/src/api/handlers/system/ci_logs.rs`; MCP tool in `crates/cli/src/commands/mcp/tools/logs.rs`.

## Verification
- `node scripts/local-ci.mjs all`
