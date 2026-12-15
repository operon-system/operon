---
id: SPEC-0401
title: Operon CLI, Installer & Desktop Launcher
status: implemented
updated: 2026-12-10
depends_on: [SPEC-0102, SPEC-0103, SPEC-0201, SPEC-0202]
---

# SPEC-0401: Operon CLI, Installer & Desktop Launcher

## 1. Purpose

Give power users and automation scripts one fast terminal tool (`operon` / `opn`) to manage the local `gateway`, `browser profiles`, `workspaces`, `secrets`, Desktop/Web launch, and verified self-updates.

## 2. Scope

- **In-Scope:**
  - Unified CLI (`operon` + `opn` alias) covering `gateway`, `browser`, `workspace`, `secret`, `web`, `update`, `version`, and internal tooling commands (`desk`, `env`, `schema`, `mcp`).
  - SHA-256 verified self-updates (`opn update`) and installer checksum checks when release checksum manifests and OS hash utilities exist.
  - Launching Desktop on Windows (`opn desk`) with fallback to local Web Console on other hosts.
- **Out-of-Scope:**
  - Installing unverified binaries when SHA-256 checksum validation fails.

## 3. Business Rules

- **BR-1 (Verified Install & Updates):** Self-update (`opn update`) enforces SHA-256 checksums strictly, install scripts verify digests whenever checksums and OS hash tools exist, and upgrades stop running `gateway` processes safely before swapping binaries.
- **BR-2 (Synchronized Command Contract):** Core `gateway` and `browser` command trees align with the exported CLI schema manifest so docs and scripts remain reliable.

## 4. Acceptance Scenarios

- **Desktop Fallback:** Given `:8765/api/v1/health`, when an operator runs `opn desk`, then Operon opens `Operon.exe` if present on Windows (or offers install) and opens local Web Console when Desktop is absent or `--web` is passed.

## 5. Technical Anchors

- **CLI & Scripts:** `crates/cli/src/`, `crates/cli/schema/`, `crates/cli/install.ps1`, `crates/cli/install.sh`.
- **Verification:** `node scripts/local-ci.mjs core`.
