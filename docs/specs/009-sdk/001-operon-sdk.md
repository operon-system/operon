---
id: SDK-001
title: Operon TypeScript SDK (@operon/sdk)
status: implemented
updated: 2026-12-02
depends_on: [DAEMON-001, KERNEL-001]
---

# SDK-001: Operon TypeScript SDK (`@operon/sdk`)

## Goal

Give every TypeScript client (`host shell`, `micro-app`s, and `extensions/vscode`) one typed client for local `daemon` (`:8765`) instead of raw `fetch` calls.

## Contracts

- **Types SSOT:** `pnpm --filter @operon/sdk generate:openapi` builds [`src/openapi.d.ts`](../../../console/packages/sdk/src/openapi.d.ts) from [`openapi.json`](../../../crates/cli/openapi.json); [`package.json`](../../../console/packages/sdk/package.json) bundles ESM, CJS, and `.d.*` with `tsdown`.
- **Client & errors ([`src/index.ts`](../../../console/packages/sdk/src/index.ts)):** `createOperonClient` exposes typed `daemon` routes against `DEFAULT_DAEMON_URL` (`http://127.0.0.1:8765`) and throws `OperonApiError(status, message, details)` on errors.
- **Auth headers (`resolveClientHeaders`):** Reads optional `token` (`AuthTokenProvider`), adds `Authorization: Bearer <token>`, and sets `Content-Type: application/json` only when a body is sent.
- **`kernel` bridge (`createDaemonEndpointFetch`):** Adapts `kernel.api.localDaemonFetch` to `fetch` so every `micro-app` uses `createOperonClient` while keeping `host shell` token retry and unit test mocks working.
- **SSE (`subscribeOperonEvents` in [`src/sse.ts`](../../../console/packages/sdk/src/sse.ts)):** Connects to `/api/v1/events` with `Authorization: Bearer <token>`, `Last-Event-ID`, and exponential backoff (`1500ms`–`15000ms`) in both browser and Node.js.

## Verification

- `pnpm --dir console --filter @operon/sdk build`
- `node scripts/local-ci.mjs console` & `node scripts/local-ci.mjs vscode`
