# Operon Documentation

Contracts, glossary, ADRs, and delivery specs for `operon-system/operon`.

## Core Contracts

- [`CONSTRAINTS.md`](../CONSTRAINTS.md) — Core rules (process isolation, local storage, RLS/Vault, CI gates).
- [`GLOSSARY.json`](../GLOSSARY.json) — Canonical domain terms & naming rules (`node scripts/check-glossary.mjs`).
- [`CONTRIBUTING.md`](../CONTRIBUTING.md) — Setup, local dev, `db-reset`, updater simulation, local CI, and releases.

## Architecture Decisions (`adr/`)

- [ADR-0001: Kernel Architecture & Micro-App Isolation](adr/0001-kernel-architecture.md)
- [ADR-0003: Canonical Workspace Terminology](adr/0003-workspace-term.md)
- [ADR-0004: Single Local SQLite Ownership](adr/0004-dual-local-db-boundary.md)

## Specifications & Status (`specs/`)

| Area | Spec | Status | Summary |
| :--- | :--- | :--- | :--- |
| **CI/CD** | [`000-cicd/001-github-cloudflare.md`](specs/000-cicd/001-github-cloudflare.md) | `implemented` | GitHub Actions, Gitleaks, Cloudflare Pages, and Secrets policy |
| **CI/CD** | [`000-cicd/002-ci-log-viewer.md`](specs/000-cicd/002-ci-log-viewer.md) | `implemented` | Actions CI log viewer (`@operon/actions`) & MCP `logs_read` |
| **Kernel** | [`001-kernel/001-shell.md`](specs/001-kernel/001-shell.md) | `implemented` | `@operon/kernel`, `host shell` boundaries & code route SSOT pointers |
| **Auth** | [`002-auth/001-session.md`](specs/002-auth/001-session.md) | `draft` | Desktop loopback pairing implemented; offline session cache & revocation planned |
| **Workspace** | [`003-workspace/001-management.md`](specs/003-workspace/001-management.md) | `implemented` | Multi-workspace CRUD, `WorkspaceSelector` & daemon switching |
| **Sync & Cloud** | [`004-data-sync/001-erd-sync.md`](specs/004-data-sync/001-erd-sync.md) | `implemented` | Local SQLite, Supabase migrations, `public.*` RPCs & Encrypted Secrets (next: `supabase db reset` check) |
| **CLI** | [`005-cli/001-overview.md`](specs/005-cli/001-overview.md) | `implemented` | `operon` / `opn` CLI, `daemon :8765`, install scripts, Desktop app & self-update |
| **Daemon** | [`005-cli/002-daemon-gateway.md`](specs/005-cli/002-daemon-gateway.md) | `implemented` | `OperonDbPool` SQLite WAL pool, `daemon.token` auth, OpenAPI SSOT & SSE |
| **MCP** | [`005-cli/003-mcp-server.md`](specs/005-cli/003-mcp-server.md) | `implemented` | `operon mcp` stdio server (`status`, `cloud_whoami`, `browser_status`, `tree`, `logs_read`) |
| **Browsers** | [`006-browsers/001-browsers.md`](specs/006-browsers/001-browsers.md) | `implemented` | Antidetect browser core, `ProxyForwarder`, Proxy Pool, CDP contract, Cookie I/O, Trash & Cloud sync |
| **Tasks** | [`007-tasks/001-tasks-and-jobs.md`](specs/007-tasks/001-tasks-and-jobs.md) | `implemented` | `Task` CRUD ↔ `browser profile` rules implemented; automated `job` execution deferred |
| **Design UI** | [`008-design-ui/001-design-system.md`](specs/008-design-ui/001-design-system.md) | `implemented` | Core UI boundaries, typography scale & Shadcn-native z-index ladder (`0`–`85`) |
| **SDK** | [`009-sdk/001-operon-sdk.md`](specs/009-sdk/001-operon-sdk.md) | `implemented` | `@operon/sdk` typed client, `createDaemonEndpointFetch`, `subscribeOperonEvents` & auth headers |
| **VS Code** | [`010-extensions/001-vscode.md`](specs/010-extensions/001-vscode.md) | `implemented` | `operon-vscode` extension (`browser profile`s, `task`s, `daemon` processes & `.vscode/mcp.json`) |
