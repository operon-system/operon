---
id: SPEC-0104
title: Typed Daemon Client SDK (@operon/sdk)
status: implemented
updated: 2026-12-09
depends_on: [SPEC-0103]
---

# SPEC-0104: Typed Daemon Client SDK (`@operon/sdk`)

## 1. Purpose

Keep every TypeScript client aligned with the local `daemon` API so field mismatches and `schema drift` are caught at typecheck time instead of breaking forms or sessions at runtime.

## 2. Scope

- **In-Scope:**
  - One shared typed API + SSE client consumed by `host shell`, every `micro-app`, and the VS Code extension.
  - Typed API errors exposing HTTP status, message, and daemon error details.
  - Code generation from the daemon's OpenAPI specification.
- **Out-of-Scope:**
  - Hand-written duplicate daemon REST clients inside micro-apps (only standalone dev mocks and external LLM streaming in Chat call network endpoints directly).

## 3. Business Rules

- **BR-1 (OpenAPI Single Source of Truth):** Whenever backend routes or fields change, regenerating SDK types keeps Console and extensions in sync.
- **BR-2 (Uniform Auth & Host Bridging):** Micro-apps share automatic bearer auth headers and `401` token refresh without duplicating auth logic.

## 4. Acceptance Scenarios

- **Schema Change Detection:** Removing or renaming a daemon response field surfaces an immediate TypeScript error in Console during typecheck.

## 5. Technical Anchors

- **Package & Schema:** `console/packages/sdk/`, `crates/cli/openapi.json`.
- **Verification:** `pnpm --dir console --filter @operon/sdk build && node scripts/local-ci.mjs console`.
