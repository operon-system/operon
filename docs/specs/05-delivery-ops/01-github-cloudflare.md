---
id: SPEC-0501
title: GitHub Actions & Cloudflare Deployment
status: implemented
created: 2026-11-20
updated: 2026-11-30
depends_on: []
---

# SPEC-0501: GitHub Actions & Cloudflare Deployment

## Goal
Standardize CI/CD pipelines in `operon-system/operon` across `crates/`, `supabase/`, `docs/`, and `console/`. Use `paths:`-filtered GitHub Actions workflows, Cloudflare Pages deployment, and separate GitHub Variables (`vars.*`) and GitHub Secrets (`secrets.*`).

## Repository Governance
- The `main` branch requires passing CI status checks before merge.
- The repository enforces Conventional Commits for automated releases.
- Shared GitHub Actions live under `.github/actions/` (`setup-desktop/action.yml`) and `.github/workflows/*.yml`.

## Workflows (Centralized in `.github/workflows/`)
- `ci.yml` (`CI: rust workspace`): Runs `gitleaks detect --no-banner --redact`, Rust workspace checks (`cargo fmt`, `cargo clippy`, `cargo test`), and `docker compose config -q`.
- `release.yml` (`Release: Operon CLI`): Builds and publishes `operon` CLI releases on tag `core-v*` or `workflow_dispatch`.
- `console-*.yml`: Runs Console quality (`console-quality.yml`), desktop preview (`console-preview-build.yml`), and desktop releases. `console-deploy-pages.yml` deploys to Cloudflare Pages when a push to `main` changes Console app, package, or build configuration paths. Full Console release mechanics live in [`console/docs/RELEASING.md`](../../../console/docs/RELEASING.md).

## Environment and Secrets Policy
- GitHub Variables (`vars.*`): Non-sensitive build and runtime configuration (such as `VITE_SUPABASE_URL`, `VITE_SUPABASE_ANON_KEY`, `VITE_TURNSTILE_SITE_KEY`). `console-deploy-pages.yml` sets the Cloudflare Pages project (`tuquet-console`).
- GitHub Secrets (`secrets.*`): Sensitive tokens and credentials only (such as `CLOUDFLARE_API_TOKEN`, `CLOUDFLARE_ACCOUNT_ID`, `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`).
