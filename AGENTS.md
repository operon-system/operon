# Operon Agent Directives

Contracts: [`./CONSTRAINTS.md`](./CONSTRAINTS.md) (invariants). Reference terminology: [`./GLOSSARY.json`](./GLOSSARY.json) (passive reference doc). Never weaken or bypass assertions.

## 1. Architecture

One local-only plane:
1. Device-Local Plane: The local `gateway` (`opn`, `:8765`) handles Chromium hardware isolation, `browser profile` or `browser session` runs, local SQLite storage, AES-256-GCM secrets, and local-only work.

Strict Local-only Scope Rule: Operon's core runtime ships strictly as a **100% local-first** local application. Cloud Sync, Supabase auth, Postgres RLS, remote `device` locks, external crash trackers, and non-local backends are out of scope for core runtime (`gateway`, `browser`, `secret`, `workspace`). Exception: `console/apps/quiz` and `console/apps/landing` remain inside `console/` to share base packages with their own separate web/cloud CI workflows. Never add, restore, or fix cloud features inside core runtime unless the user updates this contract.

Precedence: `CONSTRAINTS.md` -> DDL Schemas -> `docs/specs/` -> Submodule `AGENTS.md` -> `GLOSSARY.json` -> Agent reasoning.
- Anti-hallucination and fail-fast: Never invent CLI flags, columns, or endpoints. Never add shims or fallback chains to hide schema drift.

## 2. Subsystems

| Subsystem | Path | Stack | Role |
| :--- | :--- | :--- | :--- |
| CLI / Gateway | `./crates/cli` | Rust (Axum, Clap, Tokio) | `operon` binary (`opn` alias), local `gateway` API (`:8765`), and SQLite storage. |
| Browser | `./crates/browser` | Rust (CDP, PRNG) | Stealth Chromium launcher, proxy bridge, cookies, and `browser profile` isolation. |
| Console | `./console` | Vue 3, Shadcn, Tauri v2 | `host shell`, `kernel`, `micro-app` modules (`operon-system/console`). |
| Docs | `./docs` | Markdown, Kanban | Glossary, specs, index (`docs/README.md`). |
| CI/CD | `./.github` + `./console/.github` | GitHub Actions | Root CI/release for Rust/Docker (`.github/workflows/`); Console/web/quiz CI & releases (`console/.github/workflows/`). |

## 3. Local CI/CD and Verification

Before you push, run checks locally via [`justfile`](./justfile) (toolchain pinned in [`mise.toml`](./mise.toml)):

- **Quick check (per-edit):**
  - Core: `cargo check --workspace --all-targets`
  - Console: `pnpm --dir console check:type`
- **Local CI (`just --list`):**
  ```bash
  just check-env      # mise doctor + git submodule status
  just ci-core        # fmt, clippy -D warnings, cargo test
  just ci-console     # full Frontend quality gate
  just ci-docker      # docker compose config -q (or `just docker-smoke` for build + healthcheck)
  just ci-secrets     # gitleaks detect --no-banner --redact
  just ci-all         # runs all suites (secrets, core, console, vscode, docker, scripts)
  just release-status # check CLI (cli-v*) / Console (console-v*) releases & install commands
  ```
  *(`scripts/local-ci.mjs` is kept solely as the backend runner for `POST /api/v1/system/ci-run` and Console Actions logs under `~/.operon/logs/ci/`.)*

## 4. Guardrails

- Minimal change: Make the smallest diff that solves the task. Do not refactor unrelated code.
- Commit and push (continuous `main` flow, all environments): After you finish a coding task and pass local checks, commit with git hooks enabled (`git commit`) and push to `origin/main` immediately — do not leave unpushed local commits behind. Always commit and push inside `console/` before bumping and pushing the `console` gitlink in `operon/`. Use `--no-verify` only when a hook fails due to an environment issue, and explain why. If `git push` is blocked by remote permissions (`HTTP 403`) or branch protection, report the exact block.
- Release & deploy gate: **Never** create or push release tags (`cli-v*`, `console-v*`, `v*`), run `node scripts/releases.mjs ... --push`, publish GitHub releases, or trigger manual deployments unless the user explicitly asks to release in the latest prompt.
- Secrets & release guardrails: Never commit `.env` or secrets. CLI releases (`cli-v*`) are **Windows x64 only** (`install.ps1`). Never rename the `Frontend quality` job in `console/.github/workflows/ci-console.yml` (required branch-protection check).
- Low-RAM VPS limits (only on memory-constrained VPS hosts — see `./skills/low-ram-vps/SKILL.md`): Never run `cargo build --release` on a small VPS host, clean `target/` when disk space runs low, and pass `--serial` / `TURBO_CONCURRENCY=1` / `--threads=1`. On standard dev workstations, run full host concurrency without throttling.
- Progressive discovery: Inspect `./GLOSSARY.json`, `./console/AGENTS.md`, or `./console/apps/quiz/supabase/` only when working in that domain.
