---
id: SPEC-0100
title: Coding Conventions, Terminology & Simple English Standards
status: implemented
updated: 2026-12-10
depends_on: []
---

# SPEC-0100: Coding Conventions, Terminology & Simple English Standards

## 1. Purpose

Give every contributor and AI tool one starting point for code style, canonical domain terms, and Simple English rules across the project.

## 2. Scope

- **In-Scope:**
  - Architectural rules covering single local storage, fail-fast checks, and pre-push quality gates.
  - Canonical domain terms and Simple English rules across code comments, UI copy, docs, specs, and product copy.
  - Workspace formatting, lint, and typecheck gates across Rust, Console UI, and the VS Code extension.
- **Out-of-Scope:**
  - Forcing one identifier casing style across different programming languages.

## 3. Business Rules

- **BR-1 (Canonical Terminology):** All specs, docs, UI locales, and product copy use canonical terms from the project glossary instead of inventing synonyms.
- **BR-2 (Simple English & Direct Copy):** Prose stays short, active, and free of ornate or vague words banned by the glossary check.
- **BR-3 (Language Quality Gates):** Rust, Console UI, and VS Code changes must pass workspace formatting, lint, typechecking, and glossary checks before merge.

## 4. Acceptance Scenarios

- **Terminology Gate:** Given a spec or English UI locale file with a forbidden ornate word, when the glossary check runs, then the check fails immediately and points to the exact file and line.

## 5. Technical Anchors

- **SSOT Files:** `CONSTRAINTS.md`, `GLOSSARY.json`, `scripts/check-glossary.mjs`.
- **Verification:** `node scripts/local-ci.mjs glossary --no-cache` and `node scripts/local-ci.mjs all`.
