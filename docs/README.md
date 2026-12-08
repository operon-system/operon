# Operon Documentation

Contracts, glossary, and delivery specs for `operon-system/operon`.

## Core Contracts

- [`CONSTRAINTS.md`](../CONSTRAINTS.md): Core rules for process isolation, local storage, Row-Level Security (RLS), Vault, and CI gates.
- [`GLOSSARY.json`](../GLOSSARY.json): Canonical domain terms and Simple English rules (`node scripts/check-glossary.mjs`).
- [`ASSEMBLY_CHECKLIST.md`](ASSEMBLY_CHECKLIST.md): Visual component assembly map and UI/Logic acceptance checklist across Foundation, Shell, Micro-Apps, and CLI/Tooling.
- [`WORKSPACE_QNA.md`](WORKSPACE_QNA.md): Newcomer Q&A covering Workspace behavior, micro-app scope boundaries, and cross-cutting system principles.
- [`QNA.md`](QNA.md): Complete module-by-module Q&A for the 100% offline build (no Cloud Sync, no Supabase).
- [`CONTRIBUTING.md`](../CONTRIBUTING.md): Setup, local development, `db-reset`, updater simulation, local CI, and releases.

## Specifications and Status (`specs/`)

Full lifecycle index: [`specs/README.md`](specs/README.md).

| Phase | Spec ID | File | Status | Summary |
| :--- | :--- | :--- | :--- | :--- |
| **01. Foundations** | `SPEC-0100` | [`01-foundations/00-coding-conventions.md`](specs/01-foundations/00-coding-conventions.md) | `implemented` | Coding conventions, `GLOSSARY.json`, and Simple English standards |
| | `SPEC-0101` | [`01-foundations/01-design-system.md`](specs/01-foundations/01-design-system.md) | `implemented` | Core UI boundaries, typography scale, and Shadcn-native z-index ladder (`0`–`85`) |
| | `SPEC-0102` | [`01-foundations/02-data-and-sync.md`](specs/01-foundations/02-data-and-sync.md) | `implemented` | Local SQLite, Supabase migrations, `public.*` RPCs, and encrypted `secret` stores |
| | `SPEC-0103` | [`01-foundations/03-daemon-gateway.md`](specs/01-foundations/03-daemon-gateway.md) | `implemented` | `OperonDbPool` SQLite WAL pool, `daemon.token` auth, OpenAPI SSOT, and SSE |
| | `SPEC-0104` | [`01-foundations/04-operon-sdk.md`](specs/01-foundations/04-operon-sdk.md) | `implemented` | `@operon/sdk` typed client, `createDaemonEndpointFetch`, `subscribeOperonEvents`, and auth headers |
| **02. Platform** | `SPEC-0201` | [`02-platform/01-auth-and-session.md`](specs/02-platform/01-auth-and-session.md) | `draft` | Desktop loopback pairing, Supabase auth, and session boundary |
| | `SPEC-0202` | [`02-platform/02-workspace.md`](specs/02-platform/02-workspace.md) | `implemented` | Multi-workspace CRUD, `WorkspaceSelector`, and `daemon` switching |
| | `SPEC-0203` | [`02-platform/03-host-shell-kernel.md`](specs/02-platform/03-host-shell-kernel.md) | `implemented` | `@operon/kernel`, `host shell` boundaries, and code route SSOT pointers |
| **03. Core Product** | `SPEC-0301` | [`03-core-product/01-browsers.md`](specs/03-core-product/01-browsers.md) | `implemented` | Antidetect browser core, `ProxyForwarder`, `proxy pool`, Chrome DevTools Protocol (CDP) contract, cookie I/O, and Trash (Cloud sync inactive in 100% offline build) |
| | `SPEC-0302` | [`03-core-product/02-tasks-and-jobs.md`](specs/03-core-product/02-tasks-and-jobs.md) | `implemented` | `Task` CRUD and `browser profile` rules; automated `job` execution deferred |
| | `SPEC-0303` | [`03-core-product/03-browser-settings.md`](specs/03-core-product/03-browser-settings.md) | `implemented` | Global `browser session` settings, fixed antidetect `engine`, hardware crash guards, and `grid` / `network` / `lifecycle` rules |
| **04. Surfaces & Tooling** | `SPEC-0401` | [`04-surfaces-tooling/01-cli-overview.md`](specs/04-surfaces-tooling/01-cli-overview.md) | `implemented` | `operon` / `opn` CLI, `daemon :8765`, install scripts, Desktop app, and self-update |
| | `SPEC-0402` | [`04-surfaces-tooling/02-mcp-server.md`](specs/04-surfaces-tooling/02-mcp-server.md) | `implemented` | `opn mcp` stdio server (`status`, `browser_status`, `tree`, `logs_read`) |
| | `SPEC-0403` | [`04-surfaces-tooling/03-vscode-extension.md`](specs/04-surfaces-tooling/03-vscode-extension.md) | `implemented` | `operon-vscode` extension (`browser profiles`, `tasks`, `daemon` processes, and `.vscode/mcp.json`) |
| **05. Delivery & Ops** | `SPEC-0501` | [`05-delivery-ops/01-github-cloudflare.md`](specs/05-delivery-ops/01-github-cloudflare.md) | `implemented` | GitHub Actions, Gitleaks, Cloudflare Pages, and Secrets policy |
| | `SPEC-0502` | [`05-delivery-ops/02-ci-log-viewer.md`](specs/05-delivery-ops/02-ci-log-viewer.md) | `implemented` | Actions CI log viewer (`@operon/actions`) and MCP `logs_read` |
