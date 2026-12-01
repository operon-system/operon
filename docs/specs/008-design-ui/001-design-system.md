---
id: DESIGN-001
title: Core Design UI Components, Typography & Shadcn-Native Z-Index Architecture
status: implemented
updated: 2026-12-01
depends_on: [KERNEL-001]
related_adrs: [ADR-0001]
---

# DESIGN-001: Core Design UI Components, Typography & Shadcn-Native Z-Index Architecture

## 1. Goal & Scope

Define the canonical architecture, token contracts, component boundaries, typography scale, and a SOLID, Shadcn-native z-index ladder for `operon/console`. Because `console` uses `@operon-core/shadcn-ui` (`new-york-v4` / `reka-ui`) exclusively without Ant Design or Naive UI, all interactive portals stay on standard Tailwind **`z-50`** while shell/chrome stays cleanly below **`z-45`**.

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
- **Mobile-first semantic scale (`@layer utilities`):**
  - `.text-ui-caption`: `12px` (`0.75rem / 1rem`) — floor for auxiliary metadata.
  - `.text-ui-label`: `14px` mobile -> `13px` (`>= 640px`) — form labels, breadcrumbs, dense controls.
  - `.text-ui-body`: `14px` (`0.875rem / 1.45`) — default body copy.
  - `.text-ui-input`: `16px` mobile (prevents mobile zoom) -> `14px` (`>= 640px`).
- **Focus rings:** Unified 1px hairline ring (`hsl(var(--ring) / 65%)`, zero offset halo) via `theme.css`.

---

## 4. Shadcn-Native Z-Index Ladder (SSOT)

All stacking layers follow one compact, monotonic `0–85` scale. **Never import Vben/Antd `200`/`1000`/`2000` constants or arbitrary `999999999` values.**

| Tier | Token / Tailwind Class | Value | Owning Components | Architectural Rule |
| :--- | :--- | :--- | :--- | :--- |
| **L0 — Local** | `z-0` – `z-10` | `0`–`10` | Tabs chrome, scroll shadows, segmented indicator, badge, `OperonSpinner` / `OperonLoading`, `layout-sidebar` resize handle (`z-10` inside `<aside>`) | Scoped inside a local `relative`/`fixed` container; never exceeds chrome `z-20` |
| **L1 — Content Overlay** | `--z-content-overlay` / `z-15` | `15` | `layout-content` route loading & `#overlay` slot | Always underneath Header and Sidebar (`15 < 20`) |
| **L2 — Navigation Chrome** | `--z-chrome` (`preferences.app.zIndex`) | `20` (`19`–`25`) | `OperonLayout`: Sidebar (`19`/`21`/`22`), Header & Tabbar & Mobile mask (`20`/`21`), Extra preferences trigger (`z-25`), collapsed Sidebar hover submenu (`z-25`) | Compatible with `zIndex + offset` layout API without occluding `z-50` portals |
| **L3 — Window Titlebar** | `--z-titlebar` / `z-30` | `30` | `DesktopTitlebar`, `DashboardTitlebar` | Sibling above `.desktop-viewport` (`contain: layout`); always below portals |
| **L4 — Inline Floating & Drag** | `--z-sticky` (`40`)<br>`--z-drag-overlay` (`45`) | `40`–`45` | Sticky page headers (`z-20`/`z-40`), table bulk action bars (`z-40`), `OperonBackTop` (`z-40`), `use-sidebar-drag` (`45`) | Floats above page content and chrome; always stays beneath `z-50` portals |
| **L5 — Modal, Sheet & Drawer Surfaces** | `--z-portal` / `z-50` | `50` | `Dialog`, `DialogOverlay`, `DialogScrollContent`, `Sheet`, `SheetOverlay`, `Drawer`, `DrawerOverlay`, `Modal`/`Drawer` defaults | Upstream `shadcn-vue` `z-50` kept untouched; explicit `:z-index` sets overlay to `zIndex - 1` |
| **L5.1–L5.2 — Alert Confirmations** | `--z-alert-overlay` (`51`)<br>`--z-alert` (`52`) | `51`–`52` | `AlertDialogOverlay` (`51`), `AlertDialogContent` (`52`) | Confirm dialogs open cleanly above active `z-50` forms/drawers regardless of DOM order |
| **L6 — Security Lock Screen** | `--z-lock-screen` / `z-53` | `53` | `LockScreen` (`z-53`) | Covers workspace chrome & open L5 modals while letting L5.5/L5.6 floating portals/tooltips stay interactive |
| **L7 — Auth Recovery** | `--z-login-expired` / `z-54` | `54` | `LoginExpiredModal` (`:z-index="54"`) | Fixed deterministic layer above lock-screen & workspace modals while letting nested selects/popovers/tooltips (`55`/`56`) open on top |
| **L5.5–L5.6 — Floating Portals & Tooltips** | `--z-floating` (`55`)<br>`--z-tooltip` (`56`) | `55`–`56` | `Select`, `Popover`, `DropdownMenu*`, `ContextMenu*`, `HoverCard`, `Menubar*`, `Combobox` (`55`), and `Tooltip` (`56`) scoped via `[data-slot].z-50` in `theme.css` | Guaranteed above `Dialog`/`Sheet`/`Drawer` (`50`), `AlertDialog` (`52`), and `LockScreen`/`LoginExpiredModal` (`53`/`54`) regardless of `forceMount` or DOM order, while allowing explicit `z-*` overrides via `twMerge` (e.g. Sidebar submenu `z-25`) |
| **L8 — System Toast & Progress** | `--z-toast` (`80`)<br>`--z-progress` (`85`) | `80`–`85` | `Toaster` (`vue-sonner` inline `--z-toast`), `#nprogress` (`var(--z-progress)`) | Always remains visible above modals and auth overlays |
| **L9 — Non-Interactive Transitions** | `9999` / `2147483646` | `9999` / `2147483646` | HTML pre-hydration splash (`default-loading.html`: `9999`), `::view-transition-new(root)` (`theme.css`: `z-2147483646`) | Strictly reserved for non-interactive boot/theme frames |

### 4.1 Core Stacking Invariants

1. **Chrome ceiling (`<= 45`):** No persistent navigation bar, sidebar, titlebar, sticky toolbar, bulk action bar, or inline spinner may use `z >= 50`.
2. **Shadcn Portal Baseline (`z-50`):** Do not patch individual `PopoverContent`, `SelectContent`, or `DropdownMenuContent` call sites with custom global classes (`z-popup` was removed).
3. **Desktop Viewport Isolation:** `DesktopShell` wraps routes inside `.desktop-viewport { contain: layout; }` so fixed layout regions never leak over `DesktopTitlebar`, while `<Teleport to="body">` portals render at the root `<body>` level (`z-50`+).
4. **Explicit Override Separation:** When a custom `:z-index` prop (`!== undefined`) is passed to `DialogContent`, `DialogScrollContent`, `AlertDialogContent`, or `SheetContent`, its backdrop renders at `zIndex - 1` so backdrop and content never share the same stacking index.

---

## 5. Known Stacking Risks & Mitigation Guardrails (Header, Drawer & Sidebar)

Audit of the current `console` implementation identified the following concrete stacking risks to watch before modifying layout, sidebar, header, or drawer code:

| Area | Verified Risk in Codebase | Status & Behaviour | Required Guardrail |
| :--- | :--- | :--- | :--- |
| **Preferences Cache (`preferences.ts`)** | Legacy cached `app.zIndex: 200` (`> 45`) in `localStorage` used to override `defaultPreferences.app.zIndex = 20`. | **Mitigated** (`preferences.ts` now deletes cached `zIndex > 45` during init). | Keep `zIndex <= 45` migration in `PreferenceManager` so Chrome never exceeds L4. |
| **Sidebar vs. Header (`operon-layout.vue`, `header.vue`)** | `sidebarZIndex` (`21` in `sidebar-nav`, `22` in `mixed-nav`) is **higher** than `headerZIndex` (`20`/`21`), and `div[data-layout-region="header"]` applies `overflow-hidden` + `transform: translate3d(...)`. | **Architectural invariant** — inline (non-portaled) Header options/menus get clipped and occluded by `<aside>` (`z-21`) during hover-to-expand or by Sidebar hover submenus (`z-25`). | Every interactive dropdown/options popover inside Header (`UserDropdown`, `Notification`, `TitlebarMenubar`, `WorkspaceSelector`) **must** use Reka UI Portal (`<body>`) so `[data-slot].z-50` elevates it to **L5.5 (`55`)**. |
| **Collapsed Sidebar Submenu (`sub-menu.vue`)** | `<OperonHoverCard :open="true">` keeps its portal mounted (required so nested children register `active` state) and relies strictly on `'z-25'` overriding `HoverCardContent`'s `z-50` via `twMerge`. | **Architectural invariant** — dropping `'z-25'` or changing `[data-slot='hover-card-content'].z-50` in `theme.css` promotes Sidebar submenus to **L5.5 (`55`)**, matching Header dropdowns. | Keep `'z-25'` explicitly on `SubMenu`'s `OperonHoverCard` and preserve `.z-50` scoping in `theme.css` (`25 < 55`). |
| **Sidebar Drag & Mobile Mask (`use-sidebar-drag.ts`, `operon-layout.vue`)** | `useSidebarDrag` mounts a fixed full-screen div at `--z-drag-overlay` (`45`) on `document.body`; mobile mask uses `20` and `<aside>` uses `21`. | If drag cleanup fails, a transparent `z-45` layer blocks Header (`20`) and Titlebar (`30`); non-modal `z-55` Header popovers remain above mobile sidebar (`21`). | Always call `endDrag()` on unmount (`layout-sidebar.vue` does) and keep drag overlay `<= 45`. |
| **Direct `SheetContent` / `AlertDialogContent` Callers** | Callers omitting `:open` or `modal` on `*Content` previously missed `SheetOverlay` / `AlertDialogOverlay`. | **Mitigated** (`useResolvedDialogLayer` falls back to `injectDialogRootContext` `open`/`modal`, and `DialogContent`/`SheetContent`/`AlertDialogContent` no longer cast omitted `open` to `false`). | Pass `:modal="false"` explicitly on non-modal sheets/modals; never rely on implicit `undefined -> false` casting. |
| **Custom `:z-index` on Drawers & `ui/drawer`** | `theme.css` fixes nested Popover/Select/Menu portals at `55` (`--z-floating`) and Tooltip at `56`. `ui/drawer` (`DrawerContent`/`DrawerOverlay`) also now supports `:z-index` (`overlay = zIndex - 1`). | Passing `:z-index >= 55` to a Drawer/Sheet/Modal traps its own inner `Select`/`Popover`/`Tooltip` **underneath** the Drawer. | Keep custom Drawer/Modal `:z-index <= 54`, and keep backdrop at `zIndex - 1`. |
| **`appendToMain: true` & `SheetHeader` Close Button** | `OperonDrawer` (`appendToMain: true`) teleports into `#__vben_main_content` (`position: absolute; z-50`), whose parent `<main>` creates no stacking context. `SheetContent` renders `DialogClose` at `top-4 right-4`. | With `appendToMain: true`, overlay covers `<main>` while the panel (`z-50`) overlaps `LayoutHeader` (`z-20`); `SheetHeader` without `pr-11`/`pr-12` (`preferences-drawer.vue` fixed with `pr-12`) collides with `X`. | Isolate `<main>` or scope drawer `zIndex < headerZIndex` for content-contained drawers, and reserve `pr-11`/`pr-12` or `showCloseButton="false"` on custom `SheetHeader`. |

---

## 6. Verification

```bash
pnpm --dir console check
pnpm --dir console test:unit
pnpm --dir console build:shell
```
