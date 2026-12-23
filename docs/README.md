# Operon Documentation

Contracts, glossary, and delivery specs for `operon-system/operon`.

## Core Contracts

- [`CONSTRAINTS.md`](../CONSTRAINTS.md): Core rules for process isolation, local storage, local auth, and CI gates.
- [`GLOSSARY.json`](../GLOSSARY.json): Canonical domain terms and Simple English rules (`node scripts/check-glossary.mjs`).
- [`ASSEMBLY_CHECKLIST.md`](ASSEMBLY_CHECKLIST.md): Visual component assembly map and UI/Logic acceptance checklist across Foundation, Shell, Micro-Apps, and CLI/Tooling.
- [`WORKSPACE_QNA.md`](WORKSPACE_QNA.md): Newcomer Q&A covering Workspace behavior, micro-app scope boundaries, and cross-cutting system principles.
- [`QNA.md`](QNA.md): Complete module-by-module Q&A for the 100% local build.
- [`CONTRIBUTING.md`](../CONTRIBUTING.md): Setup, local development, `db-reset`, updater simulation, local CI, and releases.
- [`RELEASING.vi.md`](RELEASING.vi.md): Hướng dẫn quy trình release hàng ngày bằng tiếng Việt (CLI `cli-v*` & Console `console-v*`).
- [`CI_SECRETS.md`](CI_SECRETS.md): Danh mục tên, phạm vi và quy tắc luân chuyển secrets/variables trên GitHub Org, Supabase và Cloudflare (không chứa giá trị bí mật).
- Console guides: [`console/ARCHITECTURE.md`](console/ARCHITECTURE.md), [`console/DEVELOPMENT.md`](console/DEVELOPMENT.md), [`console/SIDEBAR.md`](console/SIDEBAR.md).

## Specifications and Status (`specs/`)

Full lifecycle index and Business-First Spec Standard: [`specs/README.md`](specs/README.md).

| Phase | Spec ID | File | Status | Business Commitment |
| :--- | :--- | :--- | :--- | :--- |
| **01. Foundations** | `SPEC-0100` | [`01-foundations/00-coding-conventions.md`](specs/01-foundations/00-coding-conventions.md) | `implemented` | Canonical terms, Simple English rules, and workspace quality gates |
| | `SPEC-0101` | [`01-foundations/01-design-system.md`](specs/01-foundations/01-design-system.md) | `implemented` | Consistent visual tokens, compact forms, interactive tables, empty states, and overlay layering |
| | `SPEC-0102` | [`01-foundations/02-data-and-sync.md`](specs/01-foundations/02-data-and-sync.md) | `implemented` | 100% local SQLite storage and AES-256-GCM encrypted secrets under `~/.operon/` |
| | `SPEC-0103` | [`01-foundations/03-local-gateway.md`](specs/01-foundations/03-local-gateway.md) | `implemented` | Single local HTTP gateway (`:8765`), bearer token guard, live SSE events, and PTY terminal WebSocket |
| | `SPEC-0104` | [`01-foundations/04-operon-sdk.md`](specs/01-foundations/04-operon-sdk.md) | `implemented` | One typed TypeScript client (`@operon/sdk`) matching the local API schema |
| **02. Platform** | `SPEC-0201` | [`02-platform/01-auth-and-session.md`](specs/02-platform/01-auth-and-session.md) | `implemented` | Single local operator identity with zero remote account or multi-tenant roles |
| | `SPEC-0202` | [`02-platform/02-workspace.md`](specs/02-platform/02-workspace.md) | `implemented` | Multi-workspace project isolation, locked default workspace, and live context switch |
| | `SPEC-0203` | [`02-platform/03-host-shell-kernel.md`](specs/02-platform/03-host-shell-kernel.md) | `implemented` | Decoupled workbench shell, bottom panel, non-blocking offline tables, and `@operon/kernel` boundary |
| | `SPEC-0204` | [`02-platform/04-secrets-tokens-and-chat.md`](specs/02-platform/04-secrets-tokens-and-chat.md) | `implemented` | Local secret store, revocable access tokens, and workspace-aware AI chat |
| | `SPEC-0205` | [`02-platform/05-workspace-skills.md`](specs/02-platform/05-workspace-skills.md) | `implemented` | Portable `SKILL.md` workspace procedures with on-demand disclosure and version refinement |
| | `SPEC-0206` | [`02-platform/06-sqlite-fts5-memory.md`](specs/02-platform/06-sqlite-fts5-memory.md) | `implemented` | SQLite FTS5 cross-session recall and bounded workspace memory entries |
| **03. Core Product** | `SPEC-0301` | [`03-core-product/01-browsers.md`](specs/03-core-product/01-browsers.md) | `implemented` | Drivers, profiles, live window/tab control, input sync, stealth audit, proxy tunnels, cookies, and trash |
| | `SPEC-0302` | [`03-core-product/02-tasks-and-jobs.md`](specs/03-core-product/02-tasks-and-jobs.md) | `implemented` | Workspace task management linked to browser profiles; automated playback deferred |
| | `SPEC-0303` | [`03-core-product/03-browser-settings.md`](specs/03-core-product/03-browser-settings.md) | `implemented` | Global admission caps, multi-monitor window grid, fail-closed flag, and unified stop cache cleanup |
| | `SPEC-0304` | [`03-core-product/04-browser-launch-behavior.md`](specs/03-core-product/04-browser-launch-behavior.md) | `partial` | Missing-driver auto-download, rollback recovery, batch launch caps, and fail-closed launch checks |
| | `SPEC-0305` | [`03-core-product/05-hybrid-workflows.md`](specs/03-core-product/05-hybrid-workflows.md) | `in_progress` | Hybrid action-block workflows, DevTools capture, `v1 -> v2` self-healing, `vault://` injection, and `ApprovalGate` runs |
| **04. Surfaces & Tooling** | `SPEC-0401` | [`04-surfaces-tooling/01-cli-overview.md`](specs/04-surfaces-tooling/01-cli-overview.md) | `implemented` | Local `opn` CLI, desktop launcher, verified installation, and self-update |
| | `SPEC-0402` | [`04-surfaces-tooling/02-mcp-server.md`](specs/04-surfaces-tooling/02-mcp-server.md) | `implemented` | Local stdio MCP server for IDE and AI control across status, logs, browser profiles, and live sessions |
| | `SPEC-0403` | [`04-surfaces-tooling/03-vscode-extension.md`](specs/04-surfaces-tooling/03-vscode-extension.md) | `implemented` | VS Code extension for profiles, tasks, local processes, and MCP setup |
| **05. Delivery & Ops** | `SPEC-0501` | [`05-delivery-ops/01-local-ci.md`](specs/05-delivery-ops/01-local-ci.md) | `implemented` | Mandatory pre-push local CI checks across Rust, Console, VS Code, Glossary, and Docker |
| | `SPEC-0502` | [`05-delivery-ops/02-ci-log-viewer.md`](specs/05-delivery-ops/02-ci-log-viewer.md) | `implemented` | In-console local CI log runner and inspection viewer (`@operon/actions`) |
