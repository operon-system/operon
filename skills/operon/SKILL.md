---
name: operon
description: >-
  Install and operate Operon (`opn` CLI, local Gateway, stdio MCP server,
  workspaces, encrypted secrets, skills, memory, and workflow runs). Use when an
  agent needs to check or install `opn`, configure `opn mcp`, start the local
  gateway, or automate local workspaces and workflows. Pair with `operon-browser`
  for anti-detect browser profiles, live-check, and CDP session control.
---

# Operon Official Agent & CLI Guide

Operon is a 100% local-first runtime anchored at `~/.operon/` and local Gateway `127.0.0.1:8765`. Always inspect or verify local state before mutating profiles, secrets, or workflows.

## 1. Check & Install `opn` if Missing

Verify whether `opn` and its local stack are ready first:

```bash
opn --version
```

If `opn` is not installed (`~/.operon/bin/opn`), install from official GitHub Releases:

- **Windows (PowerShell):**
  ```powershell
  irm https://github.com/operon-system/operon/releases/latest/download/install.ps1 | iex
  ```

Ensure the Gateway and isolated Chromium driver are ready before running workflows or browser tools:

```bash
opn gateway status || opn gateway start -d
opn browser status || opn browser install
```

Update CLI, Desktop, and Web Console anytime via `opn update --all -y` (`--desk`, `--web`, `--all`).

## 2. Connect the MCP Server (`opn mcp`)

`opn mcp` runs a local JSON-RPC 2.0 MCP server over stdio. Register it in MCP clients (Claude Desktop, Cursor, Antigravity, etc.):

```json
{
  "mcpServers": {
    "operon": {
      "command": "opn",
      "args": ["mcp"]
    }
  }
}
```

For VS Code (`.vscode/mcp.json`), use `"servers"` with `"type": "stdio"`, `"command": "opn"`, `"args": ["mcp"]`.

**Routing rule:** `status`, `browser_status`, `tree`, and `logs_read` work standalone; all `browser_*`, `skill_*`, `chat_recall`, `memory_*`, and `workflow_*` tools route through `127.0.0.1:8765` and require `opn gateway start -d`.

## 3. Platform MCP Tools (17 Core Tools)

For the 19 browser/CDP tools, activate **`operon-browser`**.

| Domain | Tools | Purpose |
| :--- | :--- | :--- |
| **Diagnostics (4)** | `status`, `browser_status`, `tree`, `logs_read` | Check gateway health, Chromium binary, directory tree, `~/.operon/logs/` (`source`: `ci\|gateway`, `errors_only`) |
| **Skills & Memory (7)** | `skill_list`, `skill_get`, `skill_save`, `chat_recall`, `memory_list`, `memory_save`, `memory_delete` | Search/save workspace `SKILL.md` entries, recall chat history via SQLite FTS5, manage bounded memory (`fact\|preference\|rule`) |
| **Workflows (6)** | `workflow_block_list`, `workflow_block_draft`, `workflow_list`, `workflow_run`, `workflow_run_status`, `workflow_run_approve` | Draft reusable action blocks, list/run pipelines across same-workspace profiles, inspect masked logs, resolve approval gates (`allow\|block`) |

## 4. Direct `opn` CLI Essentials

Choose **MCP** for interactive inspection, workflows, memory, and browser automation; choose **CLI** for installation, updates, secrets, scripting (`--format json`), or when MCP is not attached.

- **Gateway & UI:** `opn gateway start -d | stop | restart -d | status | logs -f | probe`, `opn web` (port `5320`), `opn desk`
- **Remote Pairing & Diagnostics (zero-arg Easy Pair):**
  - Run `opn doctor --format json` first to inspect gateway health, `gateway.token`, active access tokens, Tailscale HTTPS, and Chromium driver readiness (each issue includes a concrete `fix` command).
  - Run `opn setup` (by default offers to install Tailscale, sign in via `tailscale up`, enable `tailscale serve --bg http://127.0.0.1:8765`, and print a phone-scannable QR code + `https://browser.tuquet.com/#...` link; pass `--yes` for non-interactive automation, `--no-tailscale` for loopback-only, or `--open` to launch locally).
  - Manage tokens directly with `opn gateway tokens` and `opn gateway revoke <id>`, or via the **Access Tokens** GUI (includes QR + copy link).
- **Workspaces:** `opn workspace list|current|create "<name>"|switch <slug>|delete <slug> --yes`
- **Secrets (AES-256-GCM):** `opn secret init`, `opn secret set <name> <val|@file|->`, `opn secret list`, `opn secret rm <name>` (reference in blocks/workflows as `{{secrets@name}}`)
