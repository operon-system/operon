# Development

Use the Node version in `.node-version` and the `packageManager` pnpm version in `package.json`.

## Web & standalone micro-apps

Web mode needs neither Rust nor the private desktop subsystem. Configure `apps/workbench/.env` (never commit secrets).

```sh
pnpm install --frozen-lockfile
pnpm dev:web          # Full shell (port 5320)
pnpm dev:actions      # Standalone mock-host apps (ports 5321..5326)
pnpm dev:browsers
pnpm dev:chat
pnpm dev:system
pnpm dev:tasks
pnpm dev:workspaces
```

## Desktop (Windows)

Requires Rust MSVC, C++ build tools, WebView2, and `operon-system/operon`:

- Inside the parent `operon` repo (`operon/console/`), Rust crates already live at `../..` (`../../crates/`).
- In a standalone `console` checkout, clone `operon-system/operon` at the commit pinned in `subsystem.json`:

```powershell
$s = Get-Content subsystem.json -Raw | ConvertFrom-Json
git clone "git@github.com:$($s.repository).git" $s.path
git -C $s.path checkout --detach $s.revision
pnpm desktop:check
pnpm dev:desktop
```

When bumping `subsystem.json`, verify with `pnpm desktop:check` and commit `subsystem.json` alongside console changes.

## Local updater simulation

```sh
pnpm updater:simulate                                # Self-contained CLI test
pnpm updater:simulate --server-only --apply-config   # Live server for pnpm dev:desktop (Ctrl+C restores tauri.conf.json)
```

See [Releasing](../RELEASING.vi.md#5-mô-phỏng-updater-local) for release governance and signing details.
