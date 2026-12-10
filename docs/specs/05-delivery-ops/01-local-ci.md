---
id: SPEC-0501
title: Local Quality Gates & Delivery Policy
status: implemented
updated: 2026-12-10
depends_on: [SPEC-0100]
---

# SPEC-0501: Local Quality Gates & Delivery Policy

## 1. Purpose

Catch Rust, TypeScript, i18n, terminology, Docker, and secret leaks locally before code reaches `main`, while offloading heavy multi-OS release builds to CI runners.

## 2. Scope

- **In-Scope:**
  - Local CI runner (`glossary`, `core`, `console`, `docker`, `vscode`, `all`, plus workflow/job filters and run log commands).
  - Pre-commit formatting and lint hooks alongside secret scanning (`gitleaks` in GitHub Actions CI, VS Code tasks, and pre-push checks).
  - Keeping heavy release compilation off low-RAM development VPS hosts.
- **Out-of-Scope:**
  - Weakening lint rules (`clippy -D warnings`, `check:type`, `check:glossary`) or adding remote CI dependencies inside product binaries.

## 3. Business Rules

- **BR-1 (No Masked Failures):** Local CI reports any step error accurately as a suite failure and stores UTF-8 run logs under `~/.operon/logs/ci/`, skipping cached green runs unless `--no-cache` is passed.
- **BR-2 (Safe Host Limits):** Heavy release builds stay on GitHub Actions runners so small development hosts stay responsive.

## 4. Acceptance Scenarios

- **Pre-Push Confidence:** Given modified repository code, when running the `all` local CI gate, then Glossary, Rust core, Console checks, VS Code extension compile, and Docker validation all run and fail fast on the first broken gate.

## 5. Technical Anchors

- **Runner & Pipelines:** `scripts/local-ci.mjs`, `lefthook.yml`, `.github/workflows/`.
- **Verification:** `node scripts/local-ci.mjs all`.
