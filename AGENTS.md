# Operon Agent Directives

Contracts: [`./CONSTRAINTS.md`](./CONSTRAINTS.md) (invariants) and [`./GLOSSARY.json`](./GLOSSARY.json) (domain terms and Simple English rules for code, UI, docs, and business content). Never weaken or bypass assertions.

## 1. Architecture

One local-only plane:
1. Device-Local Plane: The local `gateway` (`opn`, `:8765`) handles Chromium hardware isolation, `browser profile` or `browser session` runs, local SQLite storage, AES-256-GCM secrets, and local-only work.

Strict Local-only Scope Rule: Operon ships strictly as a **100% local-first** local application. Cloud Sync, Supabase auth, Postgres RLS, remote `device` locks, external crash trackers, and non-local backends are out of scope. Never add, restore, or fix features outside this local local-only boundary unless the user updates this contract.

Precedence: `CONSTRAINTS.md` -> `GLOSSARY.json` -> DDL Schemas -> `docs/specs/` -> Submodule `AGENTS.md` -> Agent reasoning.
- Anti-hallucination and fail-fast: Never invent CLI flags, columns, or endpoints. Never add shims or fallback chains to hide schema drift.

## 2. Subsystems

| Subsystem | Path | Stack | Role |
| :--- | :--- | :--- | :--- |
| CLI / Gateway | `./crates/cli` | Rust (Axum, Clap, Tokio) | `operon` binary (`opn` alias), local `gateway` API (`:8765`), and SQLite storage. |
| Browser | `./crates/browser` | Rust (CDP, PRNG) | Stealth Chromium launcher, proxy bridge, cookies, and `browser profile` isolation. |
| Console | `./console` | Vue 3, Shadcn, Tauri v2 | `host shell`, `kernel`, `micro-app` modules (`operon-system/console`). |
| Docs | `./docs` | Markdown, Kanban | Glossary, specs, index (`docs/README.md`). |
| CI/CD | `./.github` | GitHub Actions | Centralized CI pipelines for Rust, `console`, and Docker. |

## 3. Local CI/CD and Verification

Before you push, run these checks locally (they mirror `.github/workflows/ci.yml` (operon) and `console/.github/workflows/ci-console.yml`). Tasks in [`.vscode/tasks.json`](./.vscode/tasks.json) run [`scripts/local-ci.mjs`](./scripts/local-ci.mjs) and write UTF-8 `ci log` files to `~/.operon/logs/ci/ci-<target>.log`. Follow a log with `Get-Content "$env:USERPROFILE/.operon/logs/ci/ci-core.log" -Encoding utf8 -Wait`:

- **Quick check (per-edit):**
  - Core: `cargo check --workspace --all-targets`
  - Console: `pnpm --dir console check:type`
- **Local CI (`ci: core`, `ci: console`, `ci: docker`, `ci: all`):**
  ```bash
  node scripts/local-ci.mjs core     # fmt, clippy -D warnings, cargo test
  node scripts/local-ci.mjs console  # release:check, check:architecture/circular/type/i18n/dep, lint, test:unit
  node scripts/local-ci.mjs docker   # docker compose config -q
  node scripts/local-ci.mjs all      # runs glossary, core, console, docker in sequence without masking failures
  node scripts/local-ci.mjs logs     # summarize ~/.operon/logs/ci/ci-*.log and show recent failure tails
  node scripts/doctor.mjs            # verify submodules, toolchains, .env, and docker
  node scripts/releases.mjs --commands # check CLI (cli-v*) / Console (console-v*) releases & install commands
  ```

## 4. Guardrails

- Minimal change: Make the smallest diff that solves the task. Do not refactor unrelated code.
- Commit and push: After you finish a coding task, commit locally with `git commit --no-verify`. Push only when the user explicitly asks you to push in the latest prompt. Never deploy without explicit user instruction.
- Low-RAM VPS limits (only on memory-constrained VPS hosts — see `./skills/low-ram-vps/SKILL.md`): Never run `cargo build --release` on a small VPS host, clean `target/` when disk space runs low, and pass `--serial` / `TURBO_CONCURRENCY=1` / `--threads=1`. On standard dev workstations, run full host concurrency without throttling.
- Progressive discovery: Inspect `./GLOSSARY.json`, `./supabase/`, or `./console/AGENTS.md` only when working in that domain.
