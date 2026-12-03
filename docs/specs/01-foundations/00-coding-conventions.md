---
id: SPEC-0100
title: Coding Conventions, Terminology & Simple English Standards
status: implemented
updated: 2026-12-03
depends_on: []
---

# SPEC-0100: Coding Conventions, Terminology & Simple English Standards

## Goal
Give every contributor and AI tool one starting point for code style, canonical domain terms, and Simple English rules before reading feature specs.

## Contracts & SSOT
- **Architectural invariants:** [`CONSTRAINTS.md`](../../../CONSTRAINTS.md) defines process isolation, single local storage root (`~/.operon/`), fail-fast rules (no fallback shims), and pre-push gates.
- **Canonical domain terms & writing rules:** [`GLOSSARY.json`](../../../GLOSSARY.json) defines `terms[]` and `writingRules` (`simpleEnglish`, `avoidWords`, `preferPairs`) enforced across code comments, UI copy, docs, specs, and business content.
- **Language idioms:**
  - Rust (`crates/`): `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` (snake_case modules/functions, PascalCase types).
  - TypeScript & Vue (`console/`, `extensions/`): `pnpm --dir console check:type` and `vsh lint` (PascalCase `.vue` components, camelCase TS helpers).
  - SQL (`supabase/migrations/`): versioned migrations only; `snake_case` tables and `public.*` RPCs.

## Verification
- `node scripts/local-ci.mjs glossary --no-cache`
- `node scripts/local-ci.mjs all`
