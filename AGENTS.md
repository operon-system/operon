# Operon — Agent Directives

> **Contracts:** [`./CONSTRAINTS.md`](./CONSTRAINTS.md) (invariants) · [`./GLOSSARY.json`](./GLOSSARY.json) (mandatory domain terms). Never weaken or bypass assertions.

## 1. Architecture

Two decoupled planes:
1. **Device-Local Execution Plane:** Local `daemon` (`opn`, `:8765`) handling Chromium hardware sandboxing, `browser profile` / `browser session` isolation, and offline runs.
2. **Cloud Orchestration Plane:** Supabase Postgres handling multi-`workspace` state, `SKIP LOCKED` job leases, and Vault KEK/DEK encryption.

**Precedence:** `CONSTRAINTS.md` → `GLOSSARY.json` → DDL Schemas → `docs/specs/` & `docs/adr/` → Submodule `AGENTS.md` → Agent reasoning.
- **Anti-Hallucination & Fail-Fast:** Never invent CLI flags, columns, or endpoints; never add shims or fallback chains to hide schema drift.

## 2. Subsystems

| Subsystem | Path | Stack | Role |
| :--- | :--- | :--- | :--- |
| **CLI** | `./crates/cli` | Rust (Axum, Clap, Tokio) | `operon` binary (`opn` alias), `daemon` API (`:8765`). |
| **Daemon** | `./crates/daemon` | Rust (Tokio, PostgREST) | Process supervisor & cloud `job` claim loop. |
| **Browser** | `./crates/browser` | Rust (CDP, PRNG) | Stealth Chromium launcher & `browser profile` isolation. |
| **Cloud** | `./supabase` | Supabase (Postgres, RLS, Vault) | Control plane migrations, `public.*` RPCs, seeds & SQL checks. |
| **Console** | `./console` | Vue 3, Shadcn, Tauri v2 | `host shell`, `kernel`, `micro-app` modules (`operon-system/console`). |
| **Docs** | `./docs` | Markdown, Kanban | Glossary, ADRs, specs, index (`docs/README.md`). |
| **CI/CD** | `./.github` | GitHub Actions | Centralized workflows for Rust, `console`, Docker. |

## 3. Local CI/CD & Verification

Run locally before pushing (mirrors `.github/workflows/ci.yml` & `console-quality.yml`; tasks in [`.vscode/tasks.json`](./.vscode/tasks.json) invoke [`scripts/local-ci.mjs`](./scripts/local-ci.mjs) and write UTF-8 logs to `~/.operon/logs/ci/ci-<target>.log`, follow with `Get-Content "$env:USERPROFILE/.operon/logs/ci/ci-core.log" -Encoding utf8 -Wait`):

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
  node scripts/releases.mjs --commands # check CLI (core-v*) / Desktop (console-v*) releases & install commands
  ```

## 4. Guardrails

- **Minimal change:** Smallest diff that solves the task; no unrelated refactoring.
- **Commit & push:** When finishing a coding task, only commit locally with `git commit --no-verify`; only push when the user explicitly requests it in the latest prompt. Never deploy without explicit user instruction.
- **VPS limits (3.8GB RAM / 2 Cores):** **NEVER** run `cargo build --release` on host; clean `target/` if disk $> 85\%$.
- **Progressive discovery:** Inspect `./GLOSSARY.json`, `./supabase/`, or `./console/AGENTS.md` only when working in that domain.
