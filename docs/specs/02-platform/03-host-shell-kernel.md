---
id: SPEC-0203
title: Host Shell, Kernel & Micro-App Boundary
status: implemented
updated: 2026-12-08
depends_on: [SPEC-0101, SPEC-0103, SPEC-0104, SPEC-0201, SPEC-0202]
---

# SPEC-0203: Host Shell, Kernel & Micro-App Boundary

## 1. Purpose

Keep product domains modular and decoupled so browser management, tasks, secrets, tokens, actions, chat, and workspaces can evolve independently inside one unified Web Console and Tauri Desktop workbench.

## 2. Scope

- **In-Scope:**
  - `Host shell` layout chrome (`DesktopShell`, sidebar, header `WorkspaceSelector`, `CommandCenter`, tabbar).
  - `@operon/kernel` runtime bridge (`useKernel()`) exposing active auth, workspace context, daemon transport, navigation, notifications, and live SSE subscription.
  - Declarative route manifests per `micro-app`.
- **Out-of-Scope:**
  - Direct cross-imports between sibling micro-apps or Node filesystem bundling inside browser UI packages.

## 3. Business Rules

- **BR-1 (Strict Kernel Boundary):** Each `micro-app` reads host state and calls the local `daemon` strictly through `useKernel()` and `@operon/sdk`. Outside `host shell` (such as unit tests), `useKernel()` supplies a clean test mock context.
- **BR-2 (Decoupled Desktop & Web Shell):** Closing or refreshing the Desktop app or Web tab never stops running background `daemon` services or active `browser sessions`.
- **BR-3 (Single Route Manifest Per Domain):** Every `micro-app` declares its navigation routes in its own `manifest.ts` without registering stale placeholder pages for inactive cloud features.

## 4. Acceptance Scenarios

- **Workspace-Wide Live Sync:** Switching `workspace` in the header slot notifies every mounted `micro-app`, closes open item drawers to avoid stale cross-workspace edits, and reloads active lists.

## 5. Technical Anchors

- **Shell & Kernel:** `console/apps/shell/src/kernel/`, `console/packages/kernel/`.
- **Micro-Apps:** `console/apps/{access-tokens,actions,browsers,chat,secrets,system,tasks,workspaces}/src/manifest.ts`.
- **Verification:** `node scripts/local-ci.mjs console`.
