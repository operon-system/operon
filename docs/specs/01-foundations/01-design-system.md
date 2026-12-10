---
id: SPEC-0101
title: UI Consistency, Form Density & Overlay Layering
status: implemented
updated: 2026-12-10
depends_on: [SPEC-0100]
---

# SPEC-0101: UI Consistency, Form Density & Overlay Layering

## 1. Purpose

Keep all Desktop and Web Console screens readable, compact, and conflict-free so dropdowns, confirmation dialogs, and tooltips never clip behind navigation chrome or crowd forms with redundant labels.

## 2. Scope

- **In-Scope:**
  - Shared UI primitives, typography tokens, interactive data tables (column resize, header menus, multi-cell selection), and standard empty states across `micro-apps`.
  - Schema-driven forms and side sheets with compact inline help (`?` tooltips) and self-labeled boolean toggles.
  - Predictable overlay layering so menus, tooltips, popovers, drawers, and toasts stack without clipping.
- **Out-of-Scope:**
  - Ad-hoc arbitrary z-index values inside feature screens or duplicate custom CSS frameworks outside shared UI kits.

## 3. Business Rules

- **BR-1 (Compact Form Clarity):** Field labels stay short (1–3 words); detailed guidance lives in hover `?` tooltips, and contextual warnings sit under affected fields. Self-labeled toggle rows never repeat an extra label above the row.
- **BR-2 (Predictable Layer Stacking):** Menus, select dropdowns, popovers, and tooltips render above side drawers and navigation chrome without clipping inside scroll containers.
- **BR-3 (Honest Empty States):** Empty lists distinguish `"No <resource> yet"` (unfiltered, at most one primary button) from `"No matching <resource>"` (filtered, offering `"Clear all filters"`).

## 4. Acceptance Scenarios

- **Overlay Portals Above Drawers:** Opening a dropdown or `?` tooltip inside a side sheet renders directly above the sheet backdrop without clipping.
- **Clear Toggle Rows:** Toggling a setting row shows its label, `?` hint icon, and switch aligned on one compact row.

## 5. Technical Anchors

- **Packages:** `console/packages/@core/`, `console/packages/effects/common-ui/`, `console/internal/tailwind-config/`.
- **Verification:** `node scripts/local-ci.mjs console`.
