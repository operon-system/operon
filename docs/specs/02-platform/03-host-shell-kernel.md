---
id: SPEC-0203
title: Host Shell, Kernel & Micro-App Boundary
status: implemented
updated: 2026-12-10
depends_on: [SPEC-0101, SPEC-0103, SPEC-0104, SPEC-0201, SPEC-0202]
---

# SPEC-0203: Host Shell, Kernel & Micro-App Boundary

## 1. Purpose

Keep product domains modular and decoupled so micro-apps evolve independently inside one unified Web Console and Desktop workbench without tightly coupling UI and background services.

## 2. Scope

- **In-Scope:**
  - `Host shell` workbench layout (single-level titlebar menubar, sidebar, workspace switcher, command bar, tabs, services status popover, and collapsible bottom workbench panel with Terminal, Output, Processes, and Services tabs).
  - `@operon/kernel` runtime bridge exposing auth, workspace context, gateway transport, navigation, notifications, and live event subscription.
  - Declarative route manifests per `micro-app` and shared offline UI resilience.
- **Out-of-Scope:**
  - Direct cross-imports between sibling micro-apps or Node filesystem bundling inside browser UI packages.

## 3. Business Rules

- **BR-1 (Strict Kernel Boundary):** Each `micro-app` reads host state and calls the local `gateway` strictly through the kernel bridge and typed SDK; outside `host shell` (such as unit tests), the kernel supplies an isolated test mock context.
- **BR-2 (Decoupled Shell Lifecycle):** Closing or refreshing the Desktop window or Web tab never stops running background `gateway` processes or open `browser sessions`; reopening reconnects to live state.
- **BR-3 (Single Route Manifest Per Domain):** Every `micro-app` registers its own routes in its manifest without dead placeholder pages for inactive cloud features.
- **BR-4 (Non-Blocking Offline UI):** Micro-apps (`@operon/browsers`, `@operon/tasks`, and sibling views) always render normal views and standard empty table states while the `gateway` is offline, showing service health in the status bar popover and failing mutations gracefully.

## 4. Acceptance Scenarios

- **Workspace Switch Sync:** Given open micro-apps inside `host shell`, when the operator changes the active `workspace`, then mounted micro-apps reload workspace-scoped lists (and `@operon/browsers` closes open profile drawers to avoid cross-workspace edits).
- **Offline Table Availability:** Given the local `gateway` is stopped, when the operator opens `/browsers` or `/tasks`, then normal tables and navigation render without blocking screens while the status bar indicates the stopped service.

## 5. Technical Anchors

- **Workbench & Kernel:** `console/apps/workbench/src/kernel/`, `console/apps/workbench/src/layouts/`, `console/apps/workbench/src/components/common/`, `console/packages/kernel/`.
- **Micro-Apps:** `console/apps/{access-tokens,actions,browsers,chat,secrets,system,tasks,workspaces}/src/manifest.ts`.
- **Verification:** `node scripts/local-ci.mjs console`.
