# CI/CD Secrets & Variables Inventory

Last verified: `2026-12-23`.

This document lists secret and variable **names, scopes, and ownership** across `operon-system` GitHub Actions, Supabase Edge Functions, and Cloudflare Workers/Pages. It never stores secret values, tokens, chat IDs, or client keys — keep raw values in your password manager and platform secret stores.

> Core runtime note: Operon's core runtime (`gateway`, `browser`, `secret`, `workspace`) remains 100% local-first. Cloud secrets below apply strictly to external CI/CD, releases, web micro-sites (`quiz`, `store`), and delivery hooks.

## 1. GitHub Actions (`operon-system` Organization)

All repositories under `operon-system` are **public**. Organization-level secrets and variables MUST use **`--visibility selected`** with the minimal repository list — never `--visibility all`.

### Organization Level (`SELECTED`)

| Type | Name | Repositories | Updated (UTC) | Purpose |
| :--- | :--- | :--- | :--- | :--- |
| Secret | `CLOUDFLARE_ACCOUNT_ID` | `console`, `operon-store`, `storage` | `2026-12-23` | Shared Cloudflare account ID for Pages and Workers deploys |
| Secret | `CLOUDFLARE_API_TOKEN` | `console`, `operon-store`, `storage` | `2026-12-23` | Shared Cloudflare deploy token (rotate every 90 days; prefer scoped Account API Token) |
| Variable | `SUPABASE_URL` | `console`, `operon-store` | `2026-12-23` | Supabase project URL for seed/backend workflows |
| Variable | `VITE_SUPABASE_URL` | `console`, `operon-store` | `2026-12-23` | Public Supabase URL embedded in Vite web bundles |
| Variable | `VITE_SUPABASE_ANON_KEY` | `console`, `operon-store` | `2026-12-23` | Public Supabase publishable key embedded in Vite web bundles |
| Variable | `TELEGRAM_CHAT_ID` | `operon`, `console` | `2026-12-23` | Telegram chat ID for CI logs |
| Variable | `TELEGRAM_ANNOUNCEMENT_CHAT_ID` | `operon`, `console` | `2026-12-23` | Telegram chat ID for release announcements |

### Repository Level

| Repository | Type | Name | Updated (UTC) | Purpose |
| :--- | :--- | :--- | :--- | :--- |
| `operon-system/operon` | Secret | `TELEGRAM_BOT_TOKEN` | `2026-12-17` | Release/CI notification bot (kept repo-scoped until rotated into Org) |
| `operon-system/console` | Secret | `OPERON_DEPLOY_KEY` | `2026-11-04` | Console deploy key (retained until external callers are audited) |
| `operon-system/console` | Secret | `SUPABASE_ACCESS_TOKEN` | `2026-12-20` | Runs Quiz Packs SQL migrations in CI |
| `operon-system/console` | Secret | `SUPABASE_SECRET_KEY` | `2026-12-20` | Publishes Quiz Packs (bypasses RLS) |
| `operon-system/console` | Secret | `TAURI_SIGNING_PRIVATE_KEY` | `2026-12-21` | Signs desktop updater bundles (recommended: move to `release-build` env scoped to `console-v*` tags) |
| `operon-system/console` | Secret | `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | `2026-12-21` | Passphrase for the desktop updater signing key |
| `operon-system/console` | Secret | `TELEGRAM_BOT_TOKEN` | `2026-12-17` | Release notification bot (kept repo-scoped until rotated into Org) |
| `operon-system/console` | Variable | `SUPABASE_PROJECT_REF` | `2026-12-20` | Project reference for Quiz Packs migration workflow |
| `operon-system/console` | Variable | `VITE_QUIZ_HUB_KEY` | `2026-12-20` | Public publishable key embedded in Quiz Web, `opn web`, and `opn desk` |
| `operon-system/console` | Variable | `VITE_QUIZ_HUB_URL` | `2026-12-20` | Public Supabase URL embedded in Quiz Web, `opn web`, and `opn desk` |
| `operon-system/operon-store` | — | *(inherits all 4 from Org)* | `2026-12-23` | No repo-level duplicates |
| `operon-system/storage` | — | *(inherits both CF secrets from Org)* | `2026-12-23` | Fork/Docker upstream workflows never trigger (`fork: false`) |

`operon-system/operon` environment `release-build` is intentionally empty (desktop signing runs in `operon-system/console`).

### Personal Repository (Outside `operon-system` Org)

| Repository | Type | Name | Updated (UTC) | Purpose |
| :--- | :--- | :--- | :--- | :--- |
| `tuquet/tuquet.com` | Secret | `TELEGRAM_BOT_TOKEN` | `2026-10-02` | Personal site workflow notifications |
| `tuquet/tuquet.com` | Secret | `TELEGRAM_CHAT_ID` | `2026-10-02` | Personal site notification target |

## 2. Supabase Edge Function Secrets (Production)

| Group | Name | Updated (UTC) | Purpose |
| :--- | :--- | :--- | :--- |
| Custom | `CRON_SECRET` | `2026-12-23` | Bearer auth for `POST /cron/daily-digest` |
| Custom | `RESEND_API_KEY` | `2026-12-22` | Transactional email sending via Resend |
| Custom | `SEPAY_WEBHOOK_KEY` | `2026-12-23` | `Apikey` auth for `POST /webhooks/sepay` |
| Custom | `TELEGRAM_ANNOUNCEMENT_CHAT_ID` | `2026-12-22` | General announcement Telegram channel |
| Custom | `TELEGRAM_BOT_TOKEN` | `2026-12-22` | Order and cron alert bot |
| Custom | `TELEGRAM_NOTIFICATION_CHAT_ID` | `2026-12-22` | Admin/payment notification Telegram channel |
| Custom | `VAULT_ENCRYPTION_KEY` | `2026-12-22` | AES-256-GCM key for License Vault |
| System | `SUPABASE_ANON_KEY` | `2026-12-22` | Managed by Supabase |
| System | `SUPABASE_DB_URL` | `2026-12-22` | Managed by Supabase |
| System | `SUPABASE_JWKS` | `2026-12-22` | Managed by Supabase |
| System | `SUPABASE_PUBLISHABLE_KEYS` | `2026-12-22` | Managed by Supabase |
| System | `SUPABASE_SECRET_KEYS` | `2026-12-22` | Managed by Supabase |
| System | `SUPABASE_SERVICE_ROLE_KEY` | `2026-12-22` | Managed by Supabase |
| System | `SUPABASE_URL` | `2026-12-22` | Managed by Supabase |

## 3. Cloudflare Workers & Pages

### Workers

| Worker | Updated (UTC) | Binding Name | Binding Type | Purpose |
| :--- | :--- | :--- | :--- | :--- |
| `tuquet-docs-redirect` | `2026-12-14` | *(none)* | — | Docs redirect |
| `tuquet-error-relay` | `2026-10-24` | `TELEGRAM_BOT_TOKEN` | `secret_text` | Error relay Telegram bot |
| `tuquet-error-relay` | `2026-10-24` | `WEBHOOK_SECRET` | `secret_text` | Inbound webhook verification |
| `tuquet-error-relay` | `2026-10-24` | `TELEGRAM_CHAT_ID` | `plain_text` | Error relay destination chat |
| `tuquet-hooks` | `2026-12-23` | `SEPAY_UPSTREAM_URL` | `plain_text` | SePay webhook proxy (`hooks.tuquet.com`, source in `operon-system/operon-store/workers/hooks`) |

### Pages Projects

| Project | Production Branch | Deployed By |
| :--- | :--- | :--- |
| `tuquet-quiz` | `main` | `operon-system/console` (`deploy-quiz.yml`) |
| `operon-store` | `main` | `operon-system/operon-store` (`deploy-store.yml`) |
| `tuquet-console` | `main` | Console / web deployment |
| `tuquet-storage` | `main` | `operon-system/storage` (`deploy-cloudflare-pages.yml`) |
| `operon-account` | `main` | Account site (no auto-deploy workflow yet) |

## 4. Operational Hygiene & Rotation Rules

1. Never store private keys (`SERVICE_ROLE`, `SECRET_KEY`, API tokens) under `VITE_*` variables — Vite embeds them into client bundles.
2. Rotate shared Org secrets (`CLOUDFLARE_API_TOKEN`) once at Org level; avoid copying them back to individual repos (repo values override Org values).
3. Restrict `console` environment `release-build` deployment tags to `console-v*` before moving `TAURI_SIGNING_*` into it.
4. Keep `gitleaks` enabled in pre-commit and CI checks.
5. Re-run `gh secret list` / `gh variable list` and `supabase secrets list` (names only) after every rotation and update the table date above.
