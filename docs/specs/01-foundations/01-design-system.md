---
id: SPEC-0101
title: Core Design UI Components, Typography & Shadcn-Native Z-Index Architecture
status: implemented
updated: 2026-12-01
depends_on: []
---

# SPEC-0101: Core Design UI Components, Typography & Shadcn-Native Z-Index Architecture

## 1. Goal and Scope

Define the canonical architecture, token contracts, component boundaries, typography scale, and a Shadcn-native z-index ladder for `operon/console`. `console` uses `@operon-core/shadcn-ui` (`new-york-v4` and `reka-ui`) without Ant Design or Naive UI. All interactive portals stay on Tailwind `z-50`, while shell and chrome stay at `z-45` or below.

---

## 2. Package & Component Boundaries

| Package / Layer | Path | Owns | Modification Rule |
| :--- | :--- | :--- | :--- |
| **Design Tokens** | `console/packages/@core/base/design` | Base CSS variables (`--z-*`, `--radius`, semantic colors, base font variables) and `nprogress.css` | Single Source of Truth for raw CSS design tokens |
| **Tailwind v4 Theme** | `console/internal/tailwind-config/src/theme.css` | `@layer` cascade order, typography scale (`--text-2xs`, `.text-ui-*`), focus ring normalization, `[data-slot]` transform reset | Preferred place for cross-primitive CSS normalization |
| **Upstream Primitives** | `console/packages/@core/ui-kit/shadcn-ui/src/ui/` | Upstream `shadcn-vue` (`new-york-v4` / `reka-ui`) base primitives | **Keep upstream `z-50` intact.** Never hack custom global `1000+` z-index numbers into `src/ui/` |
| **Operon UI Components** | `console/packages/@core/ui-kit/shadcn-ui/src/components/` | Custom wrappers and domain UI (`button/`, `tree/`, `chart-*`, `ai-elements/`, `back-top/`, `spinner/`, etc.) | Build composable domain UI here on top of `src/ui/` |
| **Popup Kit** | `console/packages/@core/ui-kit/popup-ui` | Store-driven `useOperonModal` / `useOperonDrawer` / `alert` wrapping `DialogContent` / `SheetContent` / `AlertDialogContent` | Defaults to upstream `z-50`; explicit `:z-index` prop sets overlay to `zIndex - 1` when passed |
| **Layout & Shell** | `console/packages/@core/ui-kit/layout-ui` & `apps/shell/src/layouts/` | `OperonLayout` (`Header`, `Sidebar`, `Tabbar`, `LayoutContent`) and Tauri `DesktopShell` | `DesktopShell` isolates `.desktop-viewport` via `contain: layout` below `DesktopTitlebar` |

---

## 3. Typography & Ring Contract

- **Font families (`theme.css` & `default.css`):**
  - `--font-sans`: `'Inter'`, system sans-serif fallbacks.
  - `--font-mono`: `'JetBrains Mono'`, `'Fira Code'`, monospace fallbacks.
- Mobile-first semantic scale (`@layer utilities`):
  - `.text-ui-caption`: `12px` (`0.75rem / 1rem`), floor for auxiliary metadata.
  - `.text-ui-label`: `14px` mobile -> `13px` (`>= 640px`), form labels, breadcrumbs, dense controls.
  - `.text-ui-body`: `14px` (`0.875rem / 1.45`), default body copy.
  - `.text-ui-input`: `16px` mobile (prevents mobile zoom) -> `14px` (`>= 640px`).
- **Focus rings:** Unified 1px hairline ring (`hsl(var(--ring) / 65%)`, zero offset halo) via `theme.css`.

---

## 4. Shadcn-Native Z-Index Ladder (SSOT)

All stacking layers follow one compact, monotonic `0–85` scale. **Never import Vben/Antd `200`/`1000`/`2000` constants or arbitrary `999999999` values.**

| Tier | Token / Tailwind Class | Value | Owning Components | Architectural Rule |
| :--- | :--- | :--- | :--- | :--- |
| L0: Local | `z-0` – `z-10` | `0`–`10` | Tabs chrome, scroll shadows, segmented indicator, badge, `OperonSpinner` / `OperonLoading`, `layout-sidebar` resize handle (`z-10` inside `<aside>`) | Scoped inside a local `relative` or `fixed` container. Never exceeds chrome `z-20`. |
| L1: Content Overlay | `--z-content-overlay` / `z-15` | `15` | `layout-content` route loading and `#overlay` slot | Always underneath Header and Sidebar (`15 < 20`). |
| L2: Navigation Chrome | `--z-chrome` (`preferences.app.zIndex`) | `20` (`19`–`25`) | `OperonLayout`: Sidebar (`19`/`21`/`22`), Header, Tabbar, and Mobile mask (`20`/`21`), Extra preferences trigger (`z-25`), collapsed Sidebar hover submenu (`z-25`) | Compatible with `zIndex + offset` layout API without hiding `z-50` portals. |
| L3: Window Titlebar | `--z-titlebar` / `z-30` | `30` | `DesktopTitlebar`, `DashboardTitlebar` | Sibling above `.desktop-viewport` (`contain: layout`). Always below portals. |
| L4: Inline Floating and Drag | `--z-sticky` (`40`)<br>`--z-drag-overlay` (`45`) | `40`–`45` | Sticky page headers (`z-20`/`z-40`), table bulk action bars (`z-40`), `OperonBackTop` (`z-40`), `use-sidebar-drag` (`45`) | Floats above page content and chrome. Always stays beneath `z-50` portals. |
| L5: Modal, Sheet and Drawer Surfaces | `--z-portal` / `z-50` | `50` | `Dialog`, `DialogOverlay`, `DialogScrollContent`, `Sheet`, `SheetOverlay`, `Drawer`, `DrawerOverlay`, `Modal`/`Drawer` defaults | Upstream `shadcn-vue` `z-50` stays untouched. Explicit `:z-index` sets overlay to `zIndex - 1`. |
| L5.1–L5.2: Alert Confirmations | `--z-alert-overlay` (`51`)<br>`--z-alert` (`52`) | `51`–`52` | `AlertDialogOverlay` (`51`), `AlertDialogContent` (`52`) | Confirm dialogs open above active `z-50` forms and drawers regardless of DOM order. |
| L6: Security Lock Screen | `--z-lock-screen` / `z-53` | `53` | `LockScreen` (`z-53`) | Covers workspace chrome and open L5 modals while letting L5.5 and L5.6 portals stay interactive. |
| L7: Auth Recovery | `--z-login-expired` / `z-54` | `54` | `LoginExpiredModal` (`:z-index="54"`) | Fixed layer above lock-screen and workspace modals. Nested selects, popovers, and tooltips (`55`–`56`) open on top. |
| L5.5–L5.6: Floating Portals and Tooltips | `--z-floating` (`55`)<br>`--z-tooltip` (`56`) | `55`–`56` | `Select`, `Popover`, `DropdownMenu*`, `ContextMenu*`, `HoverCard`, `Menubar*`, `Combobox` (`55`), and `Tooltip` (`56`) scoped via `[data-slot].z-50` in `theme.css` | Guaranteed above `Dialog`/`Sheet`/`Drawer` (`50`), `AlertDialog` (`52`), and `LockScreen`/`LoginExpiredModal` (`53`/`54`). Explicit `z-*` overrides still work via `twMerge` (for example, Sidebar submenu `z-25`). |
| L8: System Toast and Progress | `--z-toast` (`80`)<br>`--z-progress` (`85`) | `80`–`85` | `Toaster` (`vue-sonner` inline `--z-toast`), `#nprogress` (`var(--z-progress)`) | Always visible above modals and auth overlays. |
| L9: Non-Interactive Transitions | `9999` / `2147483646` | `9999` / `2147483646` | HTML pre-hydration splash (`default-loading.html`: `9999`), `::view-transition-new(root)` (`theme.css`: `z-2147483646`) | Reserved for non-interactive boot and theme frames. |

### 4.1 Core Stacking Invariants

1. Chrome ceiling (`<= 45`): Persistent navigation bars, sidebars, titlebars, sticky toolbars, bulk action bars, and inline spinners must not use `z >= 50`.
2. Shadcn Portal Baseline (`z-50`): Do not patch individual `PopoverContent`, `SelectContent`, or `DropdownMenuContent` call sites with custom global classes (`z-popup` was removed).
3. Desktop Viewport Isolation: `DesktopShell` wraps routes inside `.desktop-viewport { contain: layout; }` so fixed layout regions never leak over `DesktopTitlebar`, while `<Teleport to="body">` portals render at the root `<body>` level (`z-50`+).
4. Explicit Override Separation: When a caller passes a custom `:z-index` prop (`!== undefined`) to `DialogContent`, `DialogScrollContent`, `AlertDialogContent`, or `SheetContent`, its backdrop renders at `zIndex - 1`. Backdrop and content never share the same stacking index.

---

## 5. Known Stacking Risks & Mitigation Guardrails (Header, Drawer & Sidebar)

Audit of the current `console` implementation identified the following concrete stacking risks to watch before modifying layout, sidebar, header, or drawer code:

| Area | Verified Risk in Codebase | Status & Behaviour | Required Guardrail |
| :--- | :--- | :--- | :--- |
| **Preferences Cache (`preferences.ts`)** | Legacy cached `app.zIndex: 200` (`> 45`) in `localStorage` used to override `defaultPreferences.app.zIndex = 20`. | **Mitigated** (`preferences.ts` now deletes cached `zIndex > 45` during init). | Keep `zIndex <= 45` migration in `PreferenceManager` so Chrome never exceeds L4. |
| Sidebar vs. Header (`operon-layout.vue`, `header.vue`) | `sidebarZIndex` (`21` in `sidebar-nav`, `22` in `mixed-nav`) is higher than `headerZIndex` (`20`/`21`), and `div[data-layout-region="header"]` applies `overflow-hidden` and `transform: translate3d(...)`. | Architectural invariant: inline (non-portaled) Header options and menus get clipped by `<aside>` (`z-21`) during hover-to-expand or by Sidebar hover submenus (`z-25`). | Every interactive dropdown or options popover inside Header (`UserDropdown`, `Notification`, `TitlebarMenubar`, `WorkspaceSelector`) must use Reka UI Portal (`<body>`) so `[data-slot].z-50` raises it to L5.5 (`55`). |
| **Collapsed Sidebar Submenu (`sub-menu.vue`)** | `<OperonHoverCard :open="true">` keeps its portal mounted (required so nested children register `active` state) and relies strictly on `'z-25'` overriding `HoverCardContent`'s `z-50` via `twMerge`. | **Architectural invariant** — dropping `'z-25'` or changing `[data-slot='hover-card-content'].z-50` in `theme.css` promotes Sidebar submenus to **L5.5 (`55`)**, matching Header dropdowns. | Keep `'z-25'` explicitly on `SubMenu`'s `OperonHoverCard` and preserve `.z-50` scoping in `theme.css` (`25 < 55`). |
| **Sidebar Drag & Mobile Mask (`use-sidebar-drag.ts`, `operon-layout.vue`)** | `useSidebarDrag` mounts a fixed full-screen div at `--z-drag-overlay` (`45`) on `document.body`; mobile mask uses `20` and `<aside>` uses `21`. | If drag cleanup fails, a transparent `z-45` layer blocks Header (`20`) and Titlebar (`30`); non-modal `z-55` Header popovers remain above mobile sidebar (`21`). | Always call `endDrag()` on unmount (`layout-sidebar.vue` does) and keep drag overlay `<= 45`. |
| **Direct `SheetContent` / `AlertDialogContent` Callers** | Callers omitting `:open` or `modal` on `*Content` previously missed `SheetOverlay` / `AlertDialogOverlay`. | **Mitigated** (`useResolvedDialogLayer` falls back to `injectDialogRootContext` `open`/`modal`, and `DialogContent`/`SheetContent`/`AlertDialogContent` no longer cast omitted `open` to `false`). | Pass `:modal="false"` explicitly on non-modal sheets/modals; never rely on implicit `undefined -> false` casting. |
| **Custom `:z-index` on Drawers & `ui/drawer`** | `theme.css` fixes nested Popover/Select/Menu portals at `55` (`--z-floating`) and Tooltip at `56`. `ui/drawer` (`DrawerContent`/`DrawerOverlay`) also now supports `:z-index` (`overlay = zIndex - 1`). | Passing `:z-index >= 55` to a Drawer/Sheet/Modal traps its own inner `Select`/`Popover`/`Tooltip` **underneath** the Drawer. | Keep custom Drawer/Modal `:z-index <= 54`, and keep backdrop at `zIndex - 1`. |
| **`appendToMain: true` & `SheetHeader` Close Button** | `OperonDrawer` (`appendToMain: true`) teleports into `#__operon_main_content` (`ELEMENT_ID_MAIN_CONTENT`, `position: absolute; z-50`), whose parent `<main>` creates no stacking context. `SheetContent` renders `DialogClose` at `top-4 right-4`. | With `appendToMain: true`, overlay covers `<main>` while the panel (`z-50`) overlaps `LayoutHeader` (`z-20`); `SheetHeader` without `pr-11`/`pr-12` (`preferences-drawer.vue` fixed with `pr-12`) collides with `X`. | Isolate `<main>` or scope drawer `zIndex < headerZIndex` for content-contained drawers, and reserve `pr-11`/`pr-12` or `showCloseButton="false"` on custom `SheetHeader`. |

---

## 6. Empty Table & State Contract

All table and list empty states (`DataTable`, `Browsers`, `Tasks`, `Actions`) must follow one uniform structure using `@operon-core/shadcn-ui` `Empty`:

1. **No icons:** Omit `<EmptyMedia>` in table/list empty states (`EmptyHeader` contains text only).
2. **Height and frame:** Use `<Empty class="min-h-[200px]">` inside `DataTable`, and `<Empty class="min-h-[200px] border">` when standalone outside a table.
3. **Copy structure:**
   - **Empty collection (`!isFiltered`):** `<EmptyTitle>` uses `"No <resource> yet"` (e.g. `"No browser profiles yet"`, `"No tasks yet"`, `"No workflow runs yet"`), paired with a 1-sentence `<EmptyDescription>` (e.g. `"Create a task to start."`).
   - **Filtered empty (`isFiltered`):** `<EmptyTitle>` uses `"No matching <resource>"` paired with `<EmptyDescription>` (`"No <resource> match your search."`).
4. **Action gating:** Render `"Clear all filters"` (`variant="outline"`, `size="sm"`) only when `isFiltered` is true. When `!isFiltered`, render at most one primary creation/run `<Button size="sm" variant="outline">` (or none).

---

## 7. Verification

```bash
pnpm --dir console check
pnpm --dir console test:unit
pnpm --dir console build:shell
```
