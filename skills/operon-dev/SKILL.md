---
name: operon-dev
description: >-
  Operate daily development, local CI, diagnostics, scaffolding, and stable
  releases in the operon repository (`opn` CLI/Gateway, Vue console, Docker,
  `cli-v*` / `console-v*` tags). Use when maintaining or contributing to the operon repo.
---

# Operon Repo Maintainer Playbook

Use `pnpm ops` at the repository root for an interactive CLI wizard, or run focused commands directly below.

## 1. Daily Ops & Local CI

| Task | Command | Notes |
| :--- | :--- | :--- |
| Interactive menu | `pnpm ops` | TTY wizard covering daily scripts |
| Env diagnostics | `node scripts/doctor.mjs --json` | Checks Rust, pnpm, submodules, Docker, `gh`, `gitleaks` |
| Full local CI | `node scripts/local-ci.mjs all` | Runs `secrets`, `glossary`, `core`, `console`, `vscode`, `docker` in adaptive parallel workers (lint fail-fast) |
| Fast dev CI | `node scripts/local-ci.mjs all --fast` | Runs parallel guards + lint + Turbo `--affected` typecheck + unit tests (skips workbench bundle) |
| Single CI / logs | `node scripts/local-ci.mjs <suite\|logs>` | Reads `~/.operon/logs/ci/` directly |
| Switch `opn` bin | `node scripts/switch.mjs <status\|dev --build\|release>` | Stops gateway and swaps `~/.operon/bin/opn` |
| Reset local DB | `node scripts/db-reset.mjs [-w <id>] [--all] [-y]` | Seeds fixture data via `crates/cli` |
| Check terminology | `node scripts/check-glossary.mjs` | Validates `GLOSSARY.json` & `en-US`/`vi-VN` docs |
| Secret scan | `node scripts/check-secrets.mjs` | Runs `gitleaks` on history + dirty files |
| Root script tests | `pnpm test` | Runs `node --test scripts/__tests__/*.test.mjs` |
| Scaffold app | `pnpm --dir console gen:app <name>` | Generates console micro-app & registers routes |

## 2. Fixing Common Local CI Failures

- **Lint / format (`console`):** run `pnpm --dir console format`, then fix remaining lint errors (`Array#toSorted`, `Response.json`, avoid `!` non-null assertions).
- **OpenAPI drift (`client.test.ts`):** run `pnpm --dir console -F @operon/sdk run generate:openapi`, export types in `console/packages/sdk/src/types.ts`, and add wrappers in `console/packages/sdk/src/client.ts`.
- **i18n (`check:i18n`):** ensure every key exists in both `en-US` and `vi-VN` locale JSONs with no duplicates or hardcoded non-key UI strings.

## 3. Daily Release (`docs/RELEASING.vi.md`)

Operon ships two independent release streams hosted in their own repos: `cli-vX.Y.Z` (Rust CLI/Gateway, operon repo) and `console-vX.Y.Z` (Web/Desktop Console, console repo). GitHub Actions derives versions from tag names — never bump version files manually.

1. **Verify:** run `node scripts/local-ci.mjs all` and confirm exit code `0`.
2. **Commit in order:** commit inside `console/` first, then stage the `console` gitlink and root changes in `operon/` (`git -C console status -s` and `git status -s` must both be empty).
3. **Preview & push tags:**
   ```bash
   node scripts/releases.mjs --next all              # dry-run preview
   node scripts/releases.mjs --next all --push       # or <cli|console> [--minor|--major]
   ```
   *(If proxy blocking occurs, ensure the gateway proxy tunnel is running — `releases.mjs` uses `git spush` when configured.)*
4. **Verify on GitHub:**
   ```bash
   node scripts/releases.mjs --commands
   gh run list --limit 6
   gh release view <tag>
   ```

## 4. Guardrails

- Keep `console` submodule commits ahead of root gitlink commits.
- Respect strict local-only boundaries (`CONSTRAINTS.md`) and domain terms (`GLOSSARY.json`).
- Keep `console/pnpm-lock.yaml` frozen unless dependencies genuinely change.
- For memory-constrained VPS hosts only, follow `skills/low-ram-vps/SKILL.md` for serial/throttled flags (`--serial`, `TURBO_CONCURRENCY=1`, `--threads=1`). Keep standard workstations unthrottled.
