---
id: CLI-001
title: Operon CLI, Install, Desk & Self-Update
status: implemented
created: 2026-11-20
updated: 2026-11-30
depends_on: [KERNEL-001, AUTH-001, WORKSPACE-001, DATA-SYNC-001]
---

# CLI-001: Operon CLI (`operon` / `opn`)

## Goal
Provide one local-first CLI (`operon` binary, `opn` alias) and `daemon` API (`127.0.0.1:8765`) for browser automation, tasks, secrets, UI launching, installation, and updates.

## 1. Command Surface
- **Ops:** `auth` (Cloud login & workspace binding), `secret` (local + Vault secret store), `update` (CLI & Desktop self-update), `version` (`-v`/`-V`/`--version`).
- **UI & Daemon:** `web` (Web `host shell`), `desk` (Operon Desktop launcher/auto-install; `--web` fallback), `daemon` (start/stop/status for `:8765` HTTP/SSE/WS API).
- **Domains:** `browser` (`browser driver` store & `browser profile` sandbox), `automation` (workflows & execution).
- **Internal:** `mcp` (JSON-RPC 2.0 stdio tools including `logs_read`), `schema` (codegen inspect), `env` (switch `.env`).

## 2. Binaries & SSOT Folders (`~/.operon` / `$DATA_DIR`)
| Item | Path | Notes |
| :--- | :--- | :--- |
| **CLI Binary** | `bin/operon[.exe]` + alias `bin/opn[.exe]` | Built from `[[bin]] name = "operon"`. |
| **Desktop App** | `apps/desk/` (`Operon.exe`, `version.json`) | Tauri `host shell` installed on demand by `opn desk`. |
| **Runtime Data** | `data/`, `system/`, `profiles/`, `logs/`, `browser/` | Strict SSOT folder layout (`CONSTRAINTS.md` S1). |

## 3. Install (`install.ps1` / `install.sh`), `desk` & `update`
- **Assets (`operon-system/operon`):** CLI (`core-v*`) ships `operon-<os>-<arch>[.exe]`, installers, and `SHA256SUMS.txt`. Desktop (`console-v*`) ships signed NSIS/portable builds plus `updates/<channel>/latest.json` on branch `release-state`.
- **Installer (`install.*`):** Downloads binary + `SHA256SUMS.txt`, aborts immediately on SHA-256 mismatch, stops any active `daemon`, installs `operon` + `opn` into `~/.operon/bin`, adds to user `PATH`, registers user autostart, and starts `daemon` unless `--no-daemon` is set.
- **`opn desk`:** Ensures `daemon` is healthy on `http://127.0.0.1:${DAEMON_PORT:-8765}/api/v1/health`, launches `Operon.exe` (or auto-installs from `release-state/updates/<channel>/latest.json` on supported Windows targets), and falls back to `--web` on unsupported OSes.
- **`opn update`:** Checks `operon-system/operon/releases/latest` (24h cache), verifies SHA-256 / Minisign signature before replacing CLI or Desktop (`--desk`, `--all`, `--yes`), stops active processes safely, and prompts to restart `daemon` if previously running.
