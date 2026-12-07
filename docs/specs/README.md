# Operon Specifications (`specs_new`)

Product-lifecycle specification tree ordered alphabetically from **Foundations (`01-`)** to **Delivery & Ops (`05-`)**. Each Spec ID (`SPEC-XXYY`) matches its phase folder (`XX`) and spec order (`YY`).

## Build Order

| Phase | Spec ID | File | Summary |
| :--- | :--- | :--- | :--- |
| **01. Foundations** | `SPEC-0100` | [`01-foundations/00-coding-conventions.md`](01-foundations/00-coding-conventions.md) | Coding conventions, `GLOSSARY.json`, and Simple English standards |
| | `SPEC-0101` | [`01-foundations/01-design-system.md`](01-foundations/01-design-system.md) | Core UI boundaries, typography scale, and Shadcn-native z-index ladder (`0`–`85`) |
| | `SPEC-0102` | [`01-foundations/02-data-and-sync.md`](01-foundations/02-data-and-sync.md) | Local SQLite, Supabase migrations, `public.*` RPCs, and encrypted `secret` stores |
| | `SPEC-0103` | [`01-foundations/03-daemon-gateway.md`](01-foundations/03-daemon-gateway.md) | `OperonDbPool` SQLite WAL pool, `daemon.token` auth, OpenAPI SSOT, and SSE |
| | `SPEC-0104` | [`01-foundations/04-operon-sdk.md`](01-foundations/04-operon-sdk.md) | `@operon/sdk` typed client, `createDaemonEndpointFetch`, `subscribeOperonEvents`, and auth headers |
| **02. Platform** | `SPEC-0201` | [`02-platform/01-auth-and-session.md`](02-platform/01-auth-and-session.md) | Desktop loopback pairing, Supabase auth, and session boundary |
| | `SPEC-0202` | [`02-platform/02-workspace.md`](02-platform/02-workspace.md) | Multi-workspace CRUD, `WorkspaceSelector`, and `daemon` switching |
| | `SPEC-0203` | [`02-platform/03-host-shell-kernel.md`](02-platform/03-host-shell-kernel.md) | `@operon/kernel`, `host shell` boundaries, and code route SSOT pointers |
| **03. Core Product** | `SPEC-0301` | [`03-core-product/01-browsers.md`](03-core-product/01-browsers.md) | Antidetect browser core, `ProxyForwarder`, `proxy pool`, CDP contract, cookie I/O, Trash, and Cloud sync |
| | `SPEC-0302` | [`03-core-product/02-tasks-and-jobs.md`](03-core-product/02-tasks-and-jobs.md) | `Task` CRUD and `browser profile` rules; automated `job` execution deferred |
| | `SPEC-0303` | [`03-core-product/03-browser-settings.md`](03-core-product/03-browser-settings.md) | Global `browser session` settings, fixed antidetect `engine`, hardware crash guards, and `grid` / `network` / `lifecycle` rules |
| **04. Surfaces & Tooling** | `SPEC-0401` | [`04-surfaces-tooling/01-cli-overview.md`](04-surfaces-tooling/01-cli-overview.md) | `operon` / `opn` CLI, `daemon :8765`, install scripts, Desktop app, and self-update |
| | `SPEC-0402` | [`04-surfaces-tooling/02-mcp-server.md`](04-surfaces-tooling/02-mcp-server.md) | `operon mcp` stdio server (`status`, `cloud_whoami`, `browser_status`, `tree`, `logs_read`) |
| | `SPEC-0403` | [`04-surfaces-tooling/03-vscode-extension.md`](04-surfaces-tooling/03-vscode-extension.md) | `operon-vscode` extension (`browser profiles`, `tasks`, `daemon` processes, and `.vscode/mcp.json`) |
| **05. Delivery & Ops** | `SPEC-0501` | [`05-delivery-ops/01-github-cloudflare.md`](05-delivery-ops/01-github-cloudflare.md) | GitHub Actions, Gitleaks, Cloudflare Pages, and Secrets policy |
| | `SPEC-0502` | [`05-delivery-ops/02-ci-log-viewer.md`](05-delivery-ops/02-ci-log-viewer.md) | Actions CI log viewer (`@operon/actions`) and MCP `logs_read` |
