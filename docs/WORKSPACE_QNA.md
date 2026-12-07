# Workspace Q&A: Micro-App Scope and System Principles

This guide explains how a `workspace` works across Operon, which modules follow the active `workspace`, and which rules stay fixed across the system.

```mermaid
flowchart TB
  DB["SQLite SSOT (workspaces + active_workspace_id)"] --> DMN["Local daemon (127.0.0.1:8765)"]
  DMN --> KRN["host shell + kernel.workspace.activeId"]
  KRN -->|Workspace-Scoped| SC["@operon/browsers (Profiles, Proxies, Trash, Live SSE)<br/>@operon/tasks · @operon/chat AI tools · @operon/workspaces"]
  KRN -.->|Machine-Global| GL["Browsers Drivers Tab · @operon/actions<br/>@operon/system · Active browser sessions"]
```

## 1. Workspace Basics

### What is a workspace and does it cost money?
A `workspace` is an isolated local container that keeps `browser profile`, `proxy pool`, `task`, and activity records separate per project or client. Operon is 100% free and offline-first, so there are no paid plans, billing limits, or required Cloud accounts. First database startup creates one default `workspace` (`is_default = true`, random UUID v4, name `"Local Workspace"`, slug `"local"`).

### Where does workspace state live and how do UI and CLI sync?
`~/.operon/data/operon.sqlite` is the Single Source of Truth (tables `workspaces` and `system_settings['active_workspace_id']`). The `host shell`, every `micro-app`, and `opn workspace` read and write the same SQLite database through the local `daemon` (`127.0.0.1:8765`).

When you switch a `workspace` in UI, `host shell` calls `POST /api/v1/system/workspaces/switch`. The `daemon` writes SQLite and emits SSE `workspace_switched`, then `kernel.workspace` and `opn:workspace-changed` refresh all open views. If the `daemon` stops, CLI `opn workspace` edits SQLite directly while Console clears `activeWorkspaceId` (`''`) in read-only fail-fast mode without creating fake fallback IDs.

### What happens to running browsers when you switch workspaces?
Open detail drawers close so you do not edit stale items, and scoped lists reload for the new `workspace`. Background `browser session` processes keep running. By default `@operon/browsers` sets `scope = 'workspace'` and shows only profiles in the active `workspace`.

### What is locked on the default workspace and what does deleting a custom workspace remove?
The startup default `workspace` (`is_default = true`) is locked permanently: you cannot delete it (`409 Conflict`), change its `status` from `'active'`, or edit its `name` or `slug`. Both `daemon` and `opn workspace delete` also block deleting the last remaining `workspace` or any `workspace` with running `browser session` processes (`409 Conflict`).

Deleting a non-default `workspace` requires the exact `slug` in UI or `--yes` in CLI. Deletion removes owned `browsers`, `proxies`, `tasks`, `browser_activity_logs`, disk `prf_*` folders, and the workspace `default_profile` key.

## 2. Scope Across Every Micro-App

| Module | Route | Scope | Behavior on `workspace` change |
| :--- | :--- | :--- | :--- |
| `@operon/browsers` (`Profiles`, `Proxies`, `Trash`, `Live SSE`) | `/browsers/index` | Workspace | Reloads rows, KPIs, and SSE filters for `activeWorkspaceId`. New items, CSV import, and `autoDetect` target it. |
| `@operon/browsers` (`Drivers` tab) | `/browsers/index` | Machine-Global | Uses shared Chromium binaries in `~/.operon/browser/runtimes/`. |
| `@operon/tasks` | `/tasks/index` | Workspace | Reloads `tasks` and browser dropdown items for `activeWorkspaceId`. |
| `@operon/chat` | `/chat` | Tool-Scoped | AI tools `list_browser_profiles` and `list_tasks` filter by `kernel.workspace.activeId`. `/workspaces` switches context. |
| `@operon/workspaces` | `/workspaces` | Workspace Admin | Lists, creates, edits, switches, and deletes workspaces. Locks edit/delete controls on `is_default` rows. |
| `@operon/actions` | `/actions/runs` | Machine-Global | Runs local CI and reads `~/.operon/logs/ci/` across the machine. |
| `@operon/system` | `/system/*` | Machine-Global | Manages local `secret` store, `daemon` settings, and host status. Displays `Current Workspace ID` for context. |
| `apps/shell` Core and Analytics | `/dashboard/analytics` | Host Coordinator | Titlebar, `CommandCenter`, `StatusBar`, and Analytics count workspaces and pair UI with `daemon`. |

### Can you move a browser profile to another workspace?
Yes. In `@operon/browsers`, the Detail Inspector shows `Move to workspace` when two or more workspaces exist. Moving a `browser profile` updates `workspace_id`, unlinks cross-workspace `tasks` (`SPEC-0302`), and updates per-workspace `default_profile`.

### Which commands manage workspaces from the terminal?
Run `opn workspace list`, `opn workspace current`, `opn workspace create "<name>"`, `opn workspace switch <slug>`, or `opn workspace delete <slug> --yes`.

## 3. Seven Cross-Cutting Principles

1. Independent lifecycles (`P1`, `P2`): One `daemon` owns `:8765`. Closing or reloading UI never stops running `browser session` processes.
2. Single storage root (`S1`, `Z2`): All local binaries, profiles, SQLite data, secrets, and logs live under `~/.operon/`. CLI and UI share the same API and database.
3. Host boundary (`kernel`): `host shell` and `@operon/kernel` own active workspace, auth, and SSE state. Micro-apps read `kernel.workspace` without private global copies.
4. Process isolation (`M2`): Each `browser profile` (`prf_*`) uses its own user data folder, `fingerprint` PRNG seed, cookies, and `cdp` port across all workspaces.
5. Fail-fast (`S2`): Missing configuration or schema drift fails fast. No fake `'local-default'` ID or hidden `localStorage` fallback masks an offline `daemon`.
6. Local encrypted secrets (`Z1`): `SecretStore` encrypts `~/.operon/system/secrets.json` with AES-256-GCM. List APIs hide plaintext passwords.
7. Offline-first core with optional Cloud ports (`D1`): Core runs without network access. `ProfileSyncPort` defaults to `NoopProfileSync` and stays independent of remote Cloud code.
