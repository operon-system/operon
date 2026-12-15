---
id: SPEC-0104
title: Typed Gateway Client SDK (@operon/sdk)
status: implemented
updated: 2026-12-10
depends_on: [SPEC-0103]
---

# SPEC-0104: Typed Gateway Client SDK (`@operon/sdk`)

## 1. Purpose

Keep every TypeScript client aligned with the local `gateway` API so field mismatches and `schema drift` fail at typecheck time instead of breaking runtime workflows.

## 2. Scope

- **In-Scope:**
  - Shared typed HTTP + SSE client consumed by `host shell`, every `micro-app`, and the VS Code extension.
  - Typed API errors exposing HTTP status, message, and gateway error details.
  - Type generation directly from the gateway OpenAPI specification.
- **Out-of-Scope:**
  - Hand-written duplicate gateway REST clients inside micro-apps (only standalone dev mocks and external LLM streaming in Chat call network endpoints directly).

## 3. Business Rules

- **BR-1 (OpenAPI Single Source of Truth):** Whenever backend routes or payloads change, regenerating SDK types keeps Console and extensions synchronized.
- **BR-2 (Uniform Auth & Error Normalization):** Clients share automatic bearer header injection, `401` token refresh handling, and consistent typed API errors without duplicating request logic.

## 4. Acceptance Scenarios

- **Schema Change Detection:** Given a renamed or removed gateway response field in OpenAPI, when Console typechecking runs, then the mismatched consumer fails immediately at compile time.

## 5. Technical Anchors

- **Package & Schema:** `console/packages/sdk/`, `crates/cli/openapi.json`.
- **Verification:** `pnpm --dir console --filter @operon/sdk build && node scripts/local-ci.mjs console`.
