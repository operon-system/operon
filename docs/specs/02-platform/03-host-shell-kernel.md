---
id: SPEC-0203
title: Host Shell, Kernel & Frontend Routes
status: implemented
updated: 2026-12-02
depends_on: [SPEC-0101, SPEC-0103, SPEC-0104, SPEC-0201, SPEC-0202]
---

# SPEC-0203: Host Shell, Kernel & Frontend Routes

## Goal
Expose shared host state (`useKernel()`) and `host shell` layout so each `micro-app` stays decoupled from `apps/shell` and sibling apps.

## Contracts
- Strict boundary: Micro-apps consume host state (`auth`, `api`, `events`, `notifications`, `workspace`, with navigation via `events.navigate`) only through `useKernel()` and `@operon/*` shared packages. Outside `host shell`, `useKernel()` returns a fallback mock context.
- SDK and `daemon` auth: Each `micro-app` wraps `kernel.api.localDaemonFetch` with `createDaemonEndpointFetch` ([`SPEC-0104`](../01-foundations/04-operon-sdk.md)). [`host-kernel.ts`](../../../console/apps/shell/src/kernel/host-kernel.ts) loads `daemon.token` via [`daemon-token.ts`](../../../console/apps/shell/src/kernel/daemon-token.ts), retries once on `401`, and passes it to `registerDaemonTokenResolver` in `@operon/kernel` for Server-Sent Events (SSE) (`?token=...`).
- Widget slots: Cross-app controls (`WorkspaceSelector`) mount in `apps/shell` layout slots (`#workspace-selector`) backed by Pinia and `kernel.workspace`.
- Route SSOT: [`core.ts`](../../../console/apps/shell/src/router/routes/core.ts) defines core and auth routes. [`modules/`](../../../console/apps/shell/src/router/routes/modules/) mounts shell routes. Each micro-app `manifest.ts` (`console/apps/{access-tokens,actions,browsers,chat,secrets,system,tasks,workspaces}/src/manifest.ts`) defines child routes.

## Verification
- `node scripts/local-ci.mjs console`
