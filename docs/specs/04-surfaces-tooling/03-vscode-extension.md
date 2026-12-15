---
id: SPEC-0403
title: VS Code Extension (operon-vscode)
status: implemented
updated: 2026-12-10
depends_on: [SPEC-0103, SPEC-0104, SPEC-0402]
---

# SPEC-0403: VS Code Extension (`operon-vscode`)

## 1. Purpose

Let developers launch or stop `browser profiles`, copy `cdp` URLs for automation scripts, toggle `tasks`, monitor `gateway` processes, and register `.vscode/mcp.json` directly inside VS Code.

## 2. Scope

- **In-Scope:**
  - VS Code Activity Bar views for Profiles, Tasks, and Processes, plus a live Status Bar connection indicator.
  - Commands to refresh views, launch/stop profiles, copy `wsUrl`, kill active sessions, stop processes, toggle tasks, open Web Console, check gateway health, and patch `.vscode/mcp.json`, configured via extension URL settings.
- **Out-of-Scope:**
  - Direct API wrappers bypassing `@operon/sdk` or overwriting unrelated entries inside `.vscode/mcp.json`.

## 3. Business Rules

- **BR-1 (Additive MCP Registration):** Configuring MCP adds `servers.operon` while preserving existing user-configured entries in `.vscode/mcp.json`.
- **BR-2 (Live Sync via SDK):** The extension authenticates with the local `gateway token` and updates views live via SSE events without polling.

## 4. Acceptance Scenarios

- **One-Click CDP Copy:** Given a running `browser session` in the Profiles view, when the user triggers Copy CDP URL, then its `wsUrl` copies directly to the clipboard.

## 5. Technical Anchors

- **Extension Package:** `extensions/vscode/`.
- **Verification:** `node scripts/local-ci.mjs vscode`.
