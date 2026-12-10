---
id: SPEC-0101
title: UI Consistency, Form Density & Overlay Layering
status: implemented
updated: 2026-12-10
depends_on: [SPEC-0100]
---

# SPEC-0101: UI Consistency, Form Density & Overlay Layering

## 1. Purpose

Keep all Desktop and Web Console screens readable, compact, and conflict-free so interactive controls never clip, crowd forms, or mislead users on empty states.

## 2. Scope

- **In-Scope:**
  - Shared UI primitives, typography tokens, interactive data tables (column resizing, header menus, multi-cell selection), and standard empty states across `micro-apps`.
  - Schema-driven forms and side sheets with compact inline help (`?` tooltips) and self-labeled toggle rows.
  - Predictable overlay stacking across menus, tooltips, popovers, drawers, and toasts.
- **Out-of-Scope:**
  - Feature-level business rules or ad-hoc z-index overrides inside product views outside shared UI tokens.

## 3. Business Rules

- **BR-1 (Compact Form Clarity):** Field labels stay short (1–3 words); detailed guidance lives in hover `?` tooltips, contextual warnings appear beneath affected fields, and self-labeled switch rows never duplicate an outer field label.
- **BR-2 (Predictable Layer Stacking):** Menus, select dropdowns, popovers, and tooltips render above side drawers and navigation chrome without clipping inside scroll regions.
- **BR-3 (Honest Empty States):** Empty lists distinguish `"No <resource> yet"` (unfiltered, at most one primary action) from `"No matching <resource>"` (filtered, offering `"Clear all filters"`).

## 4. Acceptance Scenarios

- **Overlay Portals Above Drawers:** Given an open form side sheet, when a user opens a select dropdown or `?` tooltip, then the popup renders above the drawer backdrop without clipping.
- **Clear Toggle Rows:** Given a schema-driven boolean setting, when displayed in a form, then its label, `?` hint, and switch align on one compact row with zero repeated label above it.

## 5. Technical Anchors

- **Packages:** `console/packages/@core/`, `console/packages/effects/common-ui/`, `console/internal/tailwind-config/`.
- **Verification:** `node scripts/local-ci.mjs console`.
