---
id: SPEC-0401
title: Operon CLI, Installer & Desktop Launcher
status: implemented
updated: 2026-12-09
depends_on: [SPEC-0102, SPEC-0103, SPEC-0201, SPEC-0202]
---

# SPEC-0401: Operon CLI, Installer & Desktop Launcher

## 1. Purpose

Give power users and automation scripts one fast terminal tool (`operon` / `opn`) to start the local `daemon`, install or launch `browser profiles`, switch `workspaces`, manage `secrets`, open the Desktop/Web app, and keep installations verified.

## 2. Scope

- **In-Scope:**
  - Unified CLI (`operon` + `opn` alias) covering `daemon`, `browser`, `workspace`, `secret`, `web`, `update`, `version`, and internal tooling commands (`desk`, `env`, `schema`, `mcp`).
  - Checksum-verified self-updates from GitHub Releases and installer SHA-256 verification when checksum manifests and hash utilities exist.
  - Launching Desktop on Windows (`opn desk`) with fallback to Web Console on other hosts.
- **Out-of-Scope:**
  - Installing corrupted binaries when checksum verification fails.

## 3. Business Rules

- **BR-1 (Verified Install & Updates):** Self-update (`opn update`) strictly verifies SHA-256 digests against the release checksum manifest, and install scripts check SHA-256 digests whenever checksums and OS hash tools are available while stopping running `daemon` processes safely before swapping binaries.
- **BR-2 (Documented Command Contract):** Core `daemon` and `browser` command trees align with the exported CLI schema manifest so docs and automation scripts stay aligned.

## 4. Acceptance Scenarios

- **Desktop Fallback:** Running `opn desk` checks `:8765/api/v1/health`, opens Operon Desktop if installed on Windows (or offers to install it), and falls back to opening the local Web Console when Desktop is absent or `--web` is passed.

## 5. Technical Anchors

- **CLI & Scripts:** `crates/cli/src/`, `crates/cli/schema/`, `crates/cli/install.ps1`, `crates/cli/install.sh`.
- **Verification:** `node scripts/local-ci.mjs core`.
