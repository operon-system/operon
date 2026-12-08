---
id: SPEC-0101
title: UI Consistency, Form Density & Overlay Layering
status: implemented
updated: 2026-12-08
depends_on: [SPEC-0100]
---

# SPEC-0101: UI Consistency, Form Density & Overlay Layering

## 1. Purpose

Keep all Desktop and Web Console screens readable, compact, and conflict-free so dropdowns, confirmation dialogs, and tooltips never clip behind navigation chrome or crowd forms with redundant labels.

## 2. Scope

- **In-Scope:**
  - Shared UI primitives, typography tokens, and standard empty states across `micro-apps`.
  - Schema-driven drawers/sheets (`SchemaSheet`) with compact inline help (`?` tooltips) and self-labeled boolean rows (`Switch` vs `SwitchCard`).
  - Strict `0–85` overlay z-index ladder (tooltips/popovers above drawers, drawers above chrome, toasts above all).
- **Out-of-Scope:**
  - Hardcoded arbitrary z-index values (`200`, `99999`) or duplicate custom CSS frameworks outside `@operon-core/*`.

## 3. Business Rules

- **BR-1 (Compact Form Clarity):** Labels stay short (1–3 words); detailed guidance moves to hover `?` tooltips, and dynamic warnings sit under affected fields. Self-labeled controls (`Switch`, `SwitchCard`) never duplicate an outer field label above the row.
- **BR-2 (Predictable Layer Stacking):** Interactive portals (`Select`, `Popover`, `Tooltip`, confirmations) open directly above drawers and sidebar menus without clipping inside scroll regions.
- **BR-3 (Honest Empty States):** Empty lists distinguish `"No <resource> yet"` (unfiltered, at most one primary button) from `"No matching <resource>"` (filtered, offering `"Clear all filters"`).

## 4. Acceptance Scenarios

- **Overlay Portals Above Drawers:** Opening a `Select` dropdown or `?` tooltip inside a side sheet renders above the sheet backdrop without being clipped by layout containers.
- **Clear Boolean Rows:** Toggling a compact setting row shows its label, `?` hint icon, and toggle aligned on one row without extra outer text.

## 5. Technical Anchors

- **Packages:** `console/packages/@core/ui-kit/`, `console/packages/effects/common-ui/src/components/schema-sheet/`, `console/internal/tailwind-config/`.
- **Verification:** `node scripts/local-ci.mjs console`.
