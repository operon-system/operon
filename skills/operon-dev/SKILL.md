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
| Env diagnostics | `just check-env` | Runs `mise doctor` + `git submodule status` |
| Full local CI | `just ci-all` | Runs `secrets`, `core`, `console`, `vscode`, `docker`, `scripts` |
| Single CI suite | `just ci-<core\|console\|docker\|secrets\|vscode\|scripts>` | Matches GitHub Actions directly (`scripts/local-ci.mjs` remains for `POST /api/v1/system/ci-run`) |
| Docker smoke test | `just docker-smoke` | Builds images and runs `--wait` healthchecks |
| Switch `opn` bin | `just switch <status\|dev --build\|release>` | Stops gateway and swaps `~/.operon/bin/opn` |
| Reset local DB | `just db-reset [-w <id>] [--all] [-y]` | Seeds fixture data via `crates/cli` |
| Secret scan | `just ci-secrets` | Runs `gitleaks detect --no-banner --redact` |
| Root script tests | `pnpm test` | Runs `node --test scripts/__tests__/*.test.mjs` |
| Scaffold app | `pnpm --dir console gen:app <name>` | Generates console micro-app & registers routes |

## 2. Fixing Common Local CI Failures

- **Lint / format (`console`):** run `pnpm --dir console format`, then fix remaining lint errors (`Array#toSorted`, `Response.json`, avoid `!` non-null assertions).
- **OpenAPI drift (`client.test.ts`):** run `pnpm --dir console -F @operon/sdk run generate:openapi`, export types in `console/packages/sdk/src/types.ts`, and add wrappers in `console/packages/sdk/src/client.ts`.
- **i18n (`check:i18n`):** ensure every key exists in both `en-US` and `vi-VN` locale JSONs with no duplicates or hardcoded non-key UI strings.

## 3. Continuous Push & On-Demand Release (`docs/RELEASING.vi.md`)

Operon ships two independent release streams hosted in their own repos: `cli-vX.Y.Z` (Rust CLI/Gateway, operon repo) and `console-vX.Y.Z` (Web/Desktop Console, console repo). GitHub Actions derives versions from tag names — never bump version files manually.

### A. Continuous Push to `main` (Default after every task)
1. **Verify:** run `just ci-all` and confirm exit code `0`.
2. **Commit & push in order:** commit and push `console/` to `origin/main` first, then bump the `console` gitlink and root changes in `operon/`, commit, and push `operon/` to `origin/main` (`git -C console status -s` and `git status -s` must both be empty).

### B. Tag & Release (Only when explicitly requested by user)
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
- Always push verified commits to `origin/main` in every environment; reserve `cli-v*` / `console-v*` tag pushes and manual deploys strictly for explicit user release requests.
- Respect strict local-only boundaries (`CONSTRAINTS.md`) and domain terms (`GLOSSARY.json`).
- Keep `console/pnpm-lock.yaml` frozen unless dependencies genuinely change.
- For memory-constrained VPS hosts only, follow `skills/low-ram-vps/SKILL.md` for serial/throttled flags (`--serial`, `TURBO_CONCURRENCY=1`, `--threads=1`). Keep standard workstations unthrottled.
