---
id: SPEC-0401
title: Operon CLI, Installer & Desktop Launcher
status: implemented
updated: 2026-12-08
depends_on: [SPEC-0102, SPEC-0103, SPEC-0201, SPEC-0202]
---

# SPEC-0401: Operon CLI, Installer & Desktop Launcher

## 1. Purpose

Give power users and automation scripts one fast terminal tool (`operon` / `opn`) to start the local `daemon`, install or launch `browser profiles`, switch `workspaces`, manage `secrets`, open the Desktop/Web app, and keep installations verified.

## 2. Scope

- **In-Scope:**
  - Unified binary (`operon` + `opn` alias) managing `daemon`, `browser`, `workspace`, `secret`, `web`, `desk`, `update`, and `mcp`.
  - Checksum-verified installation (`SHA256SUMS.txt`) and self-update checks from GitHub Releases.
  - Launching Tauri `desktop` on Windows (`opn desk`) with fallback to Web Console on other hosts.
- **Out-of-Scope:**
  - Installing unverified binaries when checksum validation fails.

## 3. Business Rules

- **BR-1 (Verified Install & Updates):** Install scripts and `opn update` check SHA-256 digests whenever checksums exist and stop running `daemon` processes safely before swapping binaries.
- **BR-2 (Single Command Contract):** CLI flags and subcommands match `cli.manifest.json` so documentation and scripts stay synchronized.

## 4. Acceptance Scenarios

- **Desktop Fallback:** Running `opn desk` checks `:8765/api/v1/health`, launches `Operon.exe` if present on Windows, or opens Web Console where `desktop` is absent.

## 5. Technical Anchors

- **CLI & Scripts:** `crates/cli/src/cli.rs`, `crates/cli/install.ps1`, `crates/cli/install.sh`.
- **Verification:** `node scripts/local-ci.mjs core`.
