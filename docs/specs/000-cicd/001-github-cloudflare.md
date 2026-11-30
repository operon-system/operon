---
id: CICD-001
title: GitHub Actions & Cloudflare Deployment
status: implemented
created: 2026-11-20
updated: 2026-11-30
---

# CICD-001: GitHub Actions & Cloudflare Deployment

## Goal
Standardize centralized CI/CD pipelines in the `operon-system/operon` repository (Rust `crates/`, `supabase/`, native `docs/`, and Git submodule `console/` → `operon-system/console`) using GitHub Actions (`submodules: recursive`, `paths:`-filtered workflows), Cloudflare Pages deployment, and clear separation between GitHub Variables (`vars.*`) and GitHub Secrets (`secrets.*`).

## Repository Governance
- Protected `main` branch requiring passing CI status checks before merge.
- Conventional Commits enforced for automated release preparation.
- `CODEOWNERS` and PR/Issue templates maintained under `.github/`.

## Workflows (Centralized in `.github/workflows/`)
- **`ci.yml` (`CI: rust workspace`)**: Runs `gitleaks detect --no-banner --redact`, Rust workspace checks (`cargo check`, `cargo fmt`, `cargo clippy`, tests), and `docker compose config -q`.
- **`release.yml` (`Release: Operon CLI`)**: Builds and publishes `operon` CLI releases on tag `core-v*` or `workflow_dispatch`.
- **`console-*.yml`**: Runs Console quality (`console-quality.yml`), desktop preview (`console-preview-build.yml`), Cloudflare Pages deploy on push to `main` touching `console/**` (`console-deploy-pages.yml`), and desktop release lifecycle. Full Console release mechanics live in [`console/docs/RELEASING.md`](../../../console/docs/RELEASING.md).

## Environment & Secrets Policy
- **GitHub Variables (`vars.*`)**: Non-sensitive build/runtime configuration (e.g. `VITE_SUPABASE_URL`, `VITE_SUPABASE_ANON_KEY`, `VITE_TURNSTILE_SITE_KEY`, Cloudflare project name).
- **GitHub Secrets (`secrets.*`)**: Sensitive tokens and credentials only (e.g. `CLOUDFLARE_API_TOKEN`, `CLOUDFLARE_ACCOUNT_ID`, `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`).
