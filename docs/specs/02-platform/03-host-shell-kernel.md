---
id: SPEC-0203
title: Host Shell, Kernel & Micro-App Boundary
status: implemented
updated: 2026-12-10
depends_on: [SPEC-0101, SPEC-0103, SPEC-0104, SPEC-0201, SPEC-0202]
---

# SPEC-0203: Host Shell, Kernel & Micro-App Boundary

## 1. Purpose

Keep product domains modular and decoupled so browser management, tasks, secrets, tokens, actions, chat, and workspaces can evolve independently inside one unified Web Console and Tauri Desktop workbench.

## 2. Scope

- **In-Scope:**
  - `Host shell` workbench layout (single-level titlebar menubar, sidebar, workspace switcher, command bar, tabs, services status popover, and collapsible bottom workbench panel with Terminal, Output, Processes, and Services tabs) across Desktop and Web modes.
  - `@operon/kernel` runtime bridge exposing active auth, workspace context, daemon transport, navigation, notifications, and live event subscription.
  - Declarative route manifests per `micro-app`.
- **Out-of-Scope:**
  - Direct cross-imports between sibling micro-apps or Node filesystem bundling inside browser UI packages.

## 3. Business Rules

- **BR-1 (Strict Kernel Boundary):** Each `micro-app` reads host state and calls the local `daemon` through the shared kernel bridge and typed SDK. Outside `host shell` (such as unit tests), the kernel supplies an isolated test mock context.
- **BR-2 (Decoupled Desktop & Web Shell):** Closing or refreshing the Desktop app or Web tab never stops running background `daemon` services or active `browser sessions`.
- **BR-3 (Single Route Manifest Per Domain):** Every `micro-app` declares its navigation routes in its own manifest without registering placeholder pages for inactive cloud features.

## 4. Acceptance Scenarios

- **Workspace-Wide Live Sync:** Switching `workspace` in `host shell` notifies every mounted `micro-app` to reload workspace-scoped lists (and closes open profile drawers in `@operon/browsers` to avoid stale cross-workspace edits).

## 5. Technical Anchors

- **Shell & Kernel:** `console/apps/shell/src/kernel/`, `console/apps/shell/src/layouts/`, `console/apps/shell/src/components/common/`, `console/packages/kernel/`.
- **Micro-Apps:** `console/apps/{access-tokens,actions,browsers,chat,secrets,system,tasks,workspaces}/src/manifest.ts`.
- **Verification:** `node scripts/local-ci.mjs console`.
