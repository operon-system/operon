---
id: CLI-001
title: Operon CLI, Install, Desk & Self-Update
status: implemented
updated: 2026-11-30
depends_on: [KERNEL-001, AUTH-001, WORKSPACE-001, DATA-SYNC-001]
---

# CLI-001: Operon CLI (`operon` / `opn`)

## Goal
Ship one local-first CLI (`operon` binary, `opn` alias) and `:8765` `daemon` API for browser execution, secrets, desktop launch, installation, and updates.

## Contracts & SSOT
- **Commands:** Defined in [`crates/cli/src/cli.rs`](../../../crates/cli/src/cli.rs) (`auth`, `daemon`, `automation`, `browser`, `secret`, `web`, `desk`, `update`, `version`, plus hidden `mcp`, `schema`, `env`).
- **SSOT layout (`~/.operon` or `$DATA_DIR`):** `bin/{operon,opn}` (from `[[bin]] name = "operon"`), `apps/desk/` (`Operon.exe`, `version.json`), and runtime dirs `data/`, `system/`, `profiles/`, `logs/`, `browser/`.
- **Install & self-update:** [`install.ps1`](../../../crates/cli/install.ps1) / [`install.sh`](../../../crates/cli/install.sh) verify `SHA256SUMS.txt` strictly before replacing binaries, stop running `daemon` cleanly, register `PATH` + autostart, and start `daemon` unless `--no-daemon`. `opn update` checks `releases/latest` (24h cache) and verifies SHA-256 / Minisign signatures.
- **Desk launch:** `opn desk` checks `:8765/api/v1/health`, launches/installs Desktop from `release-state/updates/<channel>/latest.json` on Windows, and falls back to `--web` on unsupported OSes.

## Verification
- `node scripts/local-ci.mjs core` (`schema_contract` tests Clap ↔ `cli.manifest.json`)
