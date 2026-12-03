# Plan 003: Harden Tauri WebView navigation allowlist, client role fallback, and expired-session router guard

> **Executor instructions**: Follow this plan step by step. Run every
> verification command and confirm the expected result before moving to
> the next step. If anything in the "STOP conditions" section occurs, stop and
> report — do not improvise. When done, update the status row for this plan
> in `plans/README.md` — unless a reviewer dispatched you and told you they
> maintain the index.
>
> **Drift check (run first)**:
> `git -C console diff --stat 4cd6415..HEAD -- apps/shell/src-tauri/src/lib.rs apps/shell/src/store/auth.ts apps/shell/src/router/guard.ts`
> If any in-scope file changed since this plan was written, compare the
> "Current state" excerpts against the live code before proceeding; on a
> mismatch, treat it as a STOP condition.

## Status

- **Priority**: P1
- **Effort**: S
- **Risk**: LOW
- **Depends on**: none
- **Category**: security
- **Planned at**: commit `7c7a3dd8` (`console` `4cd6415`), 2026-12-03

## Why this matters

Three S-effort flaws in `console/apps/shell` weaken security boundaries or strand users on expired sessions:
1. Tauri's `on_navigation` explicitly permits `javascript:` URLs inside a WebView with `withGlobalTauri: true`, exposing Tauri IPC commands to `javascript:` navigation links.
2. `authLogin` in `apps/shell/src/store/auth.ts` falls back to `['superadmin']` when `userInfo?.roles` is missing instead of failing closed to `[]`.
3. `guard.ts` aborts navigation (`return false`) when `handleSessionExpired()` returns `'modal'`, even though `handleSessionExpired()` never opens the login modal (`setLoginExpired(true)`), leaving users stuck on expired tokens.

## Current state

- `console/apps/shell/src-tauri/src/lib.rs:181-189`:
  ```rust
  .on_navigation(move |url| {
      let scheme = url.scheme();
      let host = url.host_str().unwrap_or("");
      log_to_file("DEBUG", &format!("[navigation] url={} scheme={} host={}", url.as_str(), scheme, host));

      // Allow internal browser pseudoprotocols & resource schemes (about:blank, data:, blob:)
      if scheme == "about" || scheme == "data" || scheme == "blob" || scheme == "javascript" {
          return true;
      }
  ```
- `console/apps/shell/src/store/auth.ts:113-117`:
  ```ts
  const { accessibleMenus, accessibleRoutes } = await generateAccess({
    roles: userInfo?.roles || ['superadmin'],
    router,
    routes: accessRoutes,
  });
  ```
- `console/apps/shell/src/store/auth.ts:193-199`:
  ```ts
  async function handleSessionExpired(): Promise<'modal' | 'redirect'> {
    clearAccessCache();
    setBugsinkUser(null);
    accessStore.setAccessToken(null);
    accessStore.setRefreshToken(null);
    return 'modal';
  }
  ```
- `console/apps/shell/src/router/guard.ts:150-158`:
  ```ts
  if (accessStore.accessToken && isJwtTokenExpired(accessStore.accessToken)) {
    const refreshedToken = await tryRefreshSupabaseToken();
    if (!refreshedToken) {
      const mode = await authStore.handleSessionExpired();
      if (mode === 'modal') {
        return false;
      }
    }
  }
  ```

## Commands you will need

| Purpose | Command | Expected on success |
|---|---|---|
| Console typecheck | `pnpm --dir console check:type` | exit 0 |
| Console unit tests | `pnpm --dir console test:unit` | all pass |
| Console full CI | `node scripts/local-ci.mjs console` | exit 0 |
| Tauri Rust check | `cargo check --manifest-path console/apps/shell/src-tauri/Cargo.toml` | exit 0 |

## Scope

**In scope** (the only files you should modify):
- `console/apps/shell/src-tauri/src/lib.rs`
- `console/apps/shell/src/store/auth.ts`
- `console/apps/shell/src/router/guard.ts`
- Unit test files in `console/apps/shell/src/**/__tests__/`

**Out of scope** (do NOT touch):
- `console/apps/shell/src-tauri/tauri.conf.json` — CSP changes are out of scope.
- `console/packages/kernel/` — SSE token transport is a separate plan.

## Git workflow

- Branch inside `console/`: `advisor/003-harden-console-tauri-nav-and-auth-guard`
- Commit message style: `fix(shell): block javascript: navigation, fail-closed roles, and fix expired session guard`
- Do NOT push unless instructed.

## Steps

### Step 1: Remove `javascript:` from Tauri `on_navigation` allowlist
In `console/apps/shell/src-tauri/src/lib.rs:187`:
- Extract the URL allowlist check into a pure helper `fn is_allowed_navigation_url(url: &tauri::Url) -> bool` (or `&url::Url`).
- Remove `|| scheme == "javascript"` so `javascript:` URLs return `false`.
- Add a Rust `#[cfg(test)]` unit test verifying `about:blank`, `tauri://localhost`, `http://127.0.0.1:8765`, and `http://localhost:5173` return `true`, while `javascript:alert(1)` returns `false`.

**Verify**: `cargo test --manifest-path console/apps/shell/src-tauri/Cargo.toml` → exit 0, tests pass.

### Step 2: Fail closed on missing `userInfo.roles` in `auth.ts`
In `console/apps/shell/src/store/auth.ts:114`:
- Replace `roles: userInfo?.roles || ['superadmin']` with `roles: userInfo?.roles ?? []` (matching `guard.ts:211`).

**Verify**: `pnpm --dir console check:type` → exit 0.

### Step 3: Fix expired-session navigation in `guard.ts`
In `console/apps/shell/src/router/guard.ts:150-158`:
- Remove the `if (mode === 'modal') { return false; }` early abort after `await authStore.handleSessionExpired();` so navigation continues into the normal unauthenticated/cloud-access check (`handleUnauthenticatedNavigation`, which opens the login modal via `setLoginExpired(true)` only for `requiresCloudAccess` routes and allows local-operator routes to render).
- Inspect `handleUnauthenticatedNavigation` in `guard.ts` to confirm it calls `accessStore.setLoginExpired(true)` when `requiresCloudAccess` is true; if not, ensure `setLoginExpired(true)` is called there.

**Verify**: `pnpm --dir console check:type` → exit 0.

### Step 4: Add Vitest unit tests for `auth.ts` and `guard.ts`
- Add unit tests in `console/apps/shell/src/store/__tests__/` and/or `console/apps/shell/src/router/__tests__/` verifying:
  1. `authLogin` with `userInfo` missing `roles` passes `[]` (never `['superadmin']`) to `generateAccess`.
  2. Navigating with an expired `accessToken` when `tryRefreshSupabaseToken()` returns `null` clears tokens and does not silently return `false` on local routes (and opens login modal on `requiresCloudAccess` routes).

**Verify**: `node scripts/local-ci.mjs console` → exit 0.

## Test plan

- Rust unit test in `console/apps/shell/src-tauri/src/lib.rs` for `is_allowed_navigation_url`.
- Vitest unit tests for `auth.ts` role fallback and `guard.ts` expired-token navigation.
- Verification: `node scripts/local-ci.mjs console` → exit 0.

## Done criteria

- [ ] `javascript:` scheme is rejected in `console/apps/shell/src-tauri/src/lib.rs`.
- [ ] `userInfo?.roles ?? []` is used in `console/apps/shell/src/store/auth.ts`.
- [ ] Expired-token navigation in `console/apps/shell/src/router/guard.ts` no longer aborts without opening login modal or falling back to local mode.
- [ ] `cargo test --manifest-path console/apps/shell/src-tauri/Cargo.toml` exits 0.
- [ ] `node scripts/local-ci.mjs console` exits 0.
- [ ] `plans/README.md` status row updated to `DONE`.

## STOP conditions

Stop and report back (do not improvise) if:
- Any excerpt in "Current state" does not match the live file.
- `handleUnauthenticatedNavigation` in `guard.ts` behaves differently from expected (e.g., already handles `mode === 'modal'` differently).
- `node scripts/local-ci.mjs console` fails twice after a reasonable fix attempt.

## Maintenance notes

- If any future feature needs an external OAuth URL opened from Tauri, route it through `@tauri-apps/plugin-opener` rather than adding schemes to `on_navigation`.
