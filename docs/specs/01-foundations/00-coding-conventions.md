---
id: SPEC-0100
title: Coding Conventions, Terminology & Simple English Standards
status: implemented
updated: 2026-12-09
depends_on: []
---

# SPEC-0100: Coding Conventions, Terminology & Simple English Standards

## 1. Purpose

Give every contributor and AI tool one starting point for code style, canonical domain terms, and Simple English rules before reading feature specs.

## 2. Scope

- **In-Scope:**
  - Architectural rules covering single local storage, fail-fast checks, and pre-push quality gates.
  - Canonical domain terms and Simple English rules across code comments, UI copy, docs, specs, and product copy.
  - Language toolchains across Rust, TypeScript/Vue Console, and the VS Code extension.
- **Out-of-Scope:**
  - Forcing one identifier casing style across different programming languages.

## 3. Business Rules

- **BR-1 (Canonical Terminology):** Use canonical terms from the project glossary across code, UI text, and docs instead of inventing synonyms.
- **BR-2 (Simple English & Direct Copy):** Keep prose short, active, and free of ornate or vague words checked by the glossary gate.
- **BR-3 (Automated Quality Checks):** Rust, Console UI, and VS Code extension changes must pass workspace formatting, lint, typechecking, and glossary checks before merge.

## 4. Acceptance Scenarios

- **Terminology Gate:** Running the glossary check fails immediately if docs or English UI locales contain forbidden words or drifted terms.

## 5. Technical Anchors

- **SSOT Files:** `CONSTRAINTS.md`, `GLOSSARY.json`, `scripts/check-glossary.mjs`.
- **Verification:** `node scripts/local-ci.mjs glossary --no-cache` and `node scripts/local-ci.mjs all`.
