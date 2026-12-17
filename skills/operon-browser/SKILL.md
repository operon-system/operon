---
name: operon-browser
description: >-
  Automate anti-detect Chromium profiles, multi-domain live session checks,
  cookies, proxies, window tiling/sync, and humanized CDP actions in Operon via
  MCP or `opn browser`. Use when checking logged-in accounts, running browser
  tasks, capturing screenshots, or managing isolated profiles.
---

# Operon Anti-Detect Browser & CDP Playbook

Use **`operon`** first if `opn` is not installed or local Gateway (`127.0.0.1:8765`) is stopped (`opn gateway start -d` + `opn browser install`).

## 1. Token-Saving Triage Flow (Before Launching Chrome)

Never launch Chrome blindly across many profiles. Triage with MCP first:

1. **Discover profiles:** call `browser_list` (filter by `workspaceId`, `status`, `search`, `group`).
2. **Offline DB pre-check:** call `browser_check_live` with `offlineOnly: true` to inspect cookie DBs without spawning browsers (`100` = `unverified` cookies present, `404` = `no_session`).
3. **Full live check (only unverified candidates):** call `browser_check_live` (`id` or `ids`, `domains` e.g. `["facebook.com"]`):
   - `200` (`live`) -> proceed with `browser_launch` or `workflow_run`.
   - `401` (`logged_out`) or `403` (`checkpoint`: `FB_CP_956`, `FB_CP_282`, `FB_CP_2FA`) -> skip automation and report status to the user.
   - `404` (`no_session`) -> import cookies (`browser_cookies`) or launch headed for manual sign-in.

## 2. Browser & CDP MCP Tools (19 Tools)

| Category | Tools | Key Parameters & Notes |
| :--- | :--- | :--- |
| **Profiles (7)** | `browser_list`, `browser_get`, `browser_create`, `browser_update`, `browser_delete`, `browser_restore`, `browser_check_live` | `browser_delete` soft-deletes to trash unless `permanent: true`; `browser_create`/`update` accept `proxy`, `timezone`, `runtimeVersion`, `startupUrls`, `fingerprintConfig` |
| **Sessions & Windows (5)** | `browser_launch`, `browser_stop`, `browser_focus`, `browser_tile`, `browser_sync` | `browser_launch` (`id`, `headless`, `startUrl`, `proxy`); `browser_sync` (`action`: `status\|start\|stop`, `masterId`, `slaveIds`); `browser_tile` (`windowState`: `normal\|minimized`) |
| **CDP Page & State (7)** | `browser_tabs`, `browser_navigate`, `browser_interact`, `browser_evaluate`, `browser_screenshot`, `browser_cookies`, `browser_clear_storage` | `browser_navigate` (`goto\|new_tab\|reload\|back\|forward\|activate\|close`); `browser_interact` (`click\|type\|scroll\|press_key`, `selector`, `index`, `text`); `browser_screenshot` returns an image block |

## 3. Direct `opn browser` CLI Commands

Use CLI for portable profile archives, proxy probing, extensions, or shell pipelines:

- **Drivers:** `opn browser install [ver]`, `opn browser search --remote`, `opn browser list`, `opn browser use <ver>`, `opn browser path`
- **Profiles & Archives:** `opn browser profile list --format json`, `opn browser profile create "<name>" --os windows|macos|linux --proxy socks5://127.0.0.1:1080`, `opn browser profile inspect <id>`, `opn browser profile test-proxy <id> --json`, `opn browser profile pack|unpack <id>` (`.tar.zst` + SHA-256)
- **Sessions & CDP:** `opn browser launch <id> [--cdp] [--headless] [--proxy <url>] [--json]`, `opn browser ps`, `opn browser tabs <id>`, `opn browser nav <id> <url> [--new-tab|--reload|--back|--forward]`, `opn browser screenshot <id> [-o <path>] [--format jpeg|png] [--full-page]`, `opn browser focus <id>`, `opn browser tile`, `opn browser stop <id|--all>`
- **Cookies, Extensions & Stealth:** `opn browser cookies export|import <id> [-f json|netscape]`, `opn browser ext list|catalog|install|enable|launch`, `opn browser verify [url]`
