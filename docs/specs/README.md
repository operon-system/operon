# Operon Specifications (`specs`)

Product-lifecycle specification tree ordered from **Foundations (`01-`)** to **Delivery & Ops (`05-`)**. Each Spec ID (`SPEC-XXYY`) acts as a product quality commitment written in Simple English ([`GLOSSARY.json`](../../GLOSSARY.json)).

## Spec Standard (Anti-Hallucination Contract)

Every specification separates **what the product guarantees** from **how files implement it**:

1. **Purpose:** The user outcome and business problem solved.
2. **Scope:** Explicit **In-Scope**, **Out-of-Scope**, and **Deferred** boundaries so contributors and AI tools never restore removed cloud features or invent unbuilt automation.
3. **Business Rules:** Numbered rules (`BR-1`, `BR-2`, ...), ownership boundaries, precedence order, and blocking errors (`409` / `429`).
4. **Acceptance Scenarios:** Observable behaviors using user actions and outcomes.
5. **Technical Anchors:** Short SSOT directory pointers and local verification commands separated from business prose.

## Build Order

| Phase | Spec ID | File | Status | Business Commitment |
| :--- | :--- | :--- | :--- | :--- |
| **01. Foundations** | `SPEC-0100` | [`01-foundations/00-coding-conventions.md`](01-foundations/00-coding-conventions.md) | `implemented` | Canonical terms, Simple English rules, and workspace quality gates |
| | `SPEC-0101` | [`01-foundations/01-design-system.md`](01-foundations/01-design-system.md) | `implemented` | Consistent visual tokens, compact forms, interactive tables, empty states, and overlay layering |
| | `SPEC-0102` | [`01-foundations/02-data-and-sync.md`](01-foundations/02-data-and-sync.md) | `implemented` | 100% local SQLite storage and AES-256-GCM encrypted secrets under `~/.operon/` |
| | `SPEC-0103` | [`01-foundations/03-local-gateway.md`](01-foundations/03-local-gateway.md) | `implemented` | Single local HTTP gateway (`:8765`), bearer token guard, live SSE events, and PTY terminal WebSocket |
| | `SPEC-0104` | [`01-foundations/04-operon-sdk.md`](01-foundations/04-operon-sdk.md) | `implemented` | One typed TypeScript client (`@operon/sdk`) matching the local API schema |
| **02. Platform** | `SPEC-0201` | [`02-platform/01-auth-and-session.md`](02-platform/01-auth-and-session.md) | `implemented` | Single local operator identity with zero remote account or multi-tenant roles |
| | `SPEC-0202` | [`02-platform/02-workspace.md`](02-platform/02-workspace.md) | `implemented` | Multi-workspace project isolation, locked default workspace, and live context switch |
| | `SPEC-0203` | [`02-platform/03-host-shell-kernel.md`](02-platform/03-host-shell-kernel.md) | `implemented` | Decoupled workbench shell, bottom panel, non-blocking offline tables, and `@operon/kernel` boundary |
| | `SPEC-0204` | [`02-platform/04-secrets-tokens-and-chat.md`](02-platform/04-secrets-tokens-and-chat.md) | `implemented` | Local secret store, revocable access tokens, and workspace-aware AI chat |
| | `SPEC-0205` | [`02-platform/05-workspace-skills.md`](02-platform/05-workspace-skills.md) | `implemented` | Portable `SKILL.md` workspace procedures with on-demand disclosure and version refinement |
| | `SPEC-0206` | [`02-platform/06-sqlite-fts5-memory.md`](02-platform/06-sqlite-fts5-memory.md) | `implemented` | SQLite FTS5 cross-session recall and bounded workspace memory entries |
| **03. Core Product** | `SPEC-0301` | [`03-core-product/01-browsers.md`](03-core-product/01-browsers.md) | `implemented` | Drivers, profiles, bulk edits, portable ZIP bundles, stealth audit, proxy tunnels, cookies, and trash |
| | `SPEC-0302` | [`03-core-product/02-tasks-and-jobs.md`](03-core-product/02-tasks-and-jobs.md) | `implemented` | Workspace task management linked to browser profiles; automated playback deferred |
| | `SPEC-0303` | [`03-core-product/03-browser-settings.md`](03-core-product/03-browser-settings.md) | `implemented` | Global admission caps, multi-monitor window grid, fail-closed flag, and unified stop cache cleanup |
| | `SPEC-0304` | [`03-core-product/04-browser-launch-behavior.md`](03-core-product/04-browser-launch-behavior.md) | `partial` | Missing-driver auto-download, rollback recovery, batch launch caps, and fail-closed launch checks |
| | `SPEC-0305` | [`03-core-product/05-hybrid-workflows.md`](03-core-product/05-hybrid-workflows.md) | `in_progress` | Hybrid action-block workflows, DevTools capture, `v1 -> v2` self-healing, `vault://` injection, and `ApprovalGate` runs |
| **04. Surfaces & Tooling** | `SPEC-0401` | [`04-surfaces-tooling/01-cli-overview.md`](04-surfaces-tooling/01-cli-overview.md) | `implemented` | Local `opn` CLI, desktop launcher, verified installation, and self-update |
| | `SPEC-0402` | [`04-surfaces-tooling/02-mcp-server.md`](04-surfaces-tooling/02-mcp-server.md) | `implemented` | Local stdio MCP server for IDE and AI control across status, logs, browser profiles, and live sessions |
| | `SPEC-0403` | [`04-surfaces-tooling/03-vscode-extension.md`](04-surfaces-tooling/03-vscode-extension.md) | `implemented` | VS Code extension for profiles, tasks, local processes, and MCP setup |
| **05. Delivery & Ops** | `SPEC-0501` | [`05-delivery-ops/01-local-ci.md`](05-delivery-ops/01-local-ci.md) | `implemented` | Mandatory pre-push local CI checks across Rust, Console, VS Code, Glossary, and Docker |
| | `SPEC-0502` | [`05-delivery-ops/02-ci-log-viewer.md`](05-delivery-ops/02-ci-log-viewer.md) | `implemented` | In-console local CI log runner and inspection viewer (`@operon/actions`) |
