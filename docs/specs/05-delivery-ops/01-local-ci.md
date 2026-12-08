---
id: SPEC-0501
title: Local Quality Gates & Delivery Policy
status: implemented
updated: 2026-12-08
depends_on: [SPEC-0100]
---

# SPEC-0501: Local Quality Gates & Delivery Policy

## 1. Purpose

Catch Rust, TypeScript, i18n, terminology, Docker, and secret leaks locally before code reaches `main`, while offloading heavy multi-OS release binaries to CI runners.

## 2. Scope

- **In-Scope:**
  - Pre-push local checks via `node scripts/local-ci.mjs` (`glossary`, `core`, `console`, `docker`, `vscode`, `all`).
  - Pre-commit secret scanning (`gitleaks`) blocking leaked keys in Git history.
  - Local verification before committing, keeping VPS hosts safe from heavy release compilation.
- **Out-of-Scope:**
  - Weakening lint rules (`clippy -D warnings`, `check:type`, `check:glossary`) or adding remote CI runtime dependencies inside product binaries.

## 3. Business Rules

- **BR-1 (No Masked Failures):** Running `local-ci` suites reports any single failure accurately as a suite failure, saving UTF-8 logs under `~/.operon/logs/ci/`.
- **BR-2 (Safe Host Limits):** Heavy `cargo build --release` builds stay on GitHub Actions runners so small development hosts stay responsive.

## 4. Acceptance Scenarios

- **Pre-Push Confidence:** Running `node scripts/local-ci.mjs all` passes Glossary, Rust core, Console quality + unit tests, and Docker compose validation before pushing to remote.

## 5. Technical Anchors

- **Runner & Pipelines:** `scripts/local-ci.mjs`, `.github/workflows/`.
- **Verification:** `node scripts/local-ci.mjs all`.
