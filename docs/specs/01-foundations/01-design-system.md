---
id: SPEC-0101
title: Core Design UI Components, Typography & Shadcn-Native Z-Index Architecture
status: implemented
updated: 2026-12-07
depends_on: []
---

# SPEC-0101: Core Design UI Components, Typography & Shadcn-Native Z-Index Architecture

## 1. Goal and Scope

Define UI package boundaries, typography tokens, empty states, and a `0–85` z-index ladder for `console`. Interactive portals stay on `z-50` while `host shell` chrome stays at `z-45` or below.

## 2. Package Boundaries

| Layer | Path | Owns | Rule |
| :--- | :--- | :--- | :--- |
| Design Tokens | `console/packages/@core/base/design` | Base CSS variables (`--z-*`, `--radius`, semantic colors) | SSOT for raw design tokens |
| Tailwind Theme | `console/internal/tailwind-config/src/theme.css` | `@layer` order, typography (`--text-2xs`, `.text-ui-*`), focus rings | Shared CSS normalization layer |
| Upstream Primitives | `console/packages/@core/ui-kit/shadcn-ui/src/ui/` | Upstream `shadcn-vue` (`new-york-v4`, `reka-ui`) | Keep upstream `z-50` intact |
| Domain Components | `console/packages/@core/ui-kit/shadcn-ui/src/components/` | Custom UI wrappers (`button/`, `tree/`, `chart-*`, `spinner/`) | Build domain UI on top of `src/ui/` |
| Popup Kit | `console/packages/@core/ui-kit/popup-ui` | `useOperonModal`, `useOperonDrawer`, `alert` | Defaults to `z-50` and sets custom backdrop to `zIndex - 1` |
| Layout & Shell | `console/packages/@core/ui-kit/layout-ui`, `apps/shell/src/layouts/` | `OperonLayout` and Tauri `DesktopShell` | `contain: layout` isolates `.desktop-viewport` below titlebar |

## 3. Typography and Focus Rings

1. Font variables set `--font-sans` to `'Inter'` and `--font-mono` to `'JetBrains Mono'`.
2. Semantic classes scale mobile-first: `.text-ui-caption` (`12px`), `.text-ui-label` (`14px` -> `13px`), `.text-ui-body` (`14px`), and `.text-ui-input` (`16px` -> `14px`).
3. Focus rings use a 1px hairline ring (`hsl(var(--ring) / 65%)`) with zero offset halo.

## 4. Shadcn-Native Z-Index Ladder

Never use `200`, `1000`, or `999999999` values.

| Tier | Token / Class | Value | Owning Components | Rule |
| :--- | :--- | :--- | :--- | :--- |
| L0 Local | `z-0` to `z-10` | `0–10` | Tabs, shadows, badges, `OperonSpinner`, sidebar handle | Stays under chrome `z-20`. |
| L1 Content Overlay | `--z-content-overlay` | `15` | `layout-content` loader and `#overlay` | Stays under Header and Sidebar. |
| L2 Navigation Chrome | `--z-chrome` (`app.zIndex`) | `20` (`19–25`) | `OperonLayout` Sidebar (`19/21/22`), Header, Tabbar, SubMenu HoverCard (`25`) | Never exceeds `45`. `PreferenceManager` drops cached values above `45`. |
| L3 Titlebar | `--z-titlebar` | `30` | `DesktopTitlebar`, `DashboardTitlebar` | Sibling above `.desktop-viewport`. |
| L4 Inline Floating & Drag | `--z-sticky`, `--z-drag-overlay` | `40–45` | Sticky headers, bulk bars, `OperonBackTop`, `use-sidebar-drag` (`45`) | Always call `endDrag()` on unmount. |
| L5 Modals & Drawers | `--z-portal` (`z-50`) | `50` | `Dialog`, `Sheet`, `Drawer` | Pass `:modal="false"` for non-modal sheets. Keep custom `:z-index <= 54` with `pr-11` or `pr-12` on headers. |
| L5.1–L5.2 Confirmations | `--z-alert-overlay`, `--z-alert` | `51–52` | `AlertDialogOverlay`, `AlertDialogContent` | Opens above L5 surfaces. |
| L6–L7 Lock & Recovery | `--z-lock-screen`, `--z-login-expired` | `53–54` | `LockScreen` (`53`), `LoginExpiredModal` (`54`) | Covers L5 modals while L5.5+ menus stay clickable. |
| L5.5–L5.6 Popovers & Tooltips | `--z-floating`, `--z-tooltip` | `55–56` | `[data-slot].z-50` Portals (`Select`, `Popover`, `DropdownMenu`, `55`), `Tooltip` (`56`) | Header dropdowns must portal to `body` so `<aside>` (`21`) never clips them. |
| L8 System Feedback | `--z-toast`, `--z-progress` | `80–85` | `Toaster` (`80`), `#nprogress` (`85`) | Renders above all interactive layers. |
| L9 Boot & Theme | `9999`, `2147483646` | `9999+` | `default-loading.html`, `::view-transition-new(root)` | Reserved for non-interactive frames. |

## 5. Empty State Contract and Verification

All `DataTable` and standalone lists use `@operon-core/shadcn-ui` `Empty` without `<EmptyMedia>` icons (`min-h-[200px]`, `border` when standalone). Titles use `"No <resource> yet"` when unfiltered or `"No matching <resource>"` when filtered (`Clear all filters` shown only when filtered). At most one primary button appears when unfiltered.

```bash
pnpm --dir console check
pnpm --dir console test:unit
pnpm --dir console build:shell
```
