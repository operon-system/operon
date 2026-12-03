---
id: SPEC-0401
title: Operon CLI, Install, Desk & Self-Update
status: implemented
updated: 2026-11-30
depends_on: [SPEC-0102, SPEC-0103, SPEC-0201, SPEC-0202]
---

# SPEC-0401: Operon CLI (`operon` / `opn`)

## Goal
Provide one local-first CLI (`operon` binary, `opn` alias) and `:8765` `daemon` API for `browser session` launch, `secret` management, Desktop app launch, installation, and updates.

## Contracts & SSOT
- **Commands:** Defined in [`crates/cli/src/cli.rs`](../../../crates/cli/src/cli.rs) (`auth`, `daemon`, `browser`, `secret`, `web`, `update`, `version`, plus hidden `desk`, `mcp`, `schema`, `env`).
- **SSOT layout (`~/.operon/` via `$DATA_DIR` at runtime, `$OPERON_HOME` during install):** `bin/{operon,opn}` (from `[[bin]] name = "operon"`), `apps/desk/` (`Operon.exe`, `version.json`), and runtime folders `data/`, `system/`, `logs/`, `browser/{profiles,runtimes}/`.
- Install and self-update: [`install.ps1`](../../../crates/cli/install.ps1) (`-NoDaemon`) and [`install.sh`](../../../crates/cli/install.sh) (`--no-daemon`) make sure that `SHA256SUMS.txt` matches before replacing binaries, stop running `daemon` processes, register `PATH` and autostart, and start `daemon` unless skipped. `opn update` queries GitHub `releases/latest` directly and falls back to the cache on network error. Background update checks use a 24h TTL. If optional SHA-256 checksums exist, `opn update` makes sure that they match.
- Desktop app launch: `opn desk` pings `:8765/api/v1/health`. On Windows, it launches or installs the Desktop app from `release-state/updates/<channel>/latest.json`. On other OSes, it falls back to `--web`.

## Verification
- `node scripts/local-ci.mjs core` (`schema_contract` tests Clap ↔ `cli.manifest.json`)
