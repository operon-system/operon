<div align="center">

# Operon

Local-first browser manager and Chrome DevTools Protocol (CDP) server in Rust.

[![CI](https://github.com/operon-system/operon/actions/workflows/ci.yml/badge.svg)](https://github.com/operon-system/operon/actions/workflows/ci.yml)
[![Console CI](https://github.com/operon-system/console/actions/workflows/ci-console.yml/badge.svg)](https://github.com/operon-system/console/actions/workflows/ci-console.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-2024%20Edition-orange?logo=rust)](https://www.rust-lang.org)
[![Docker](https://img.shields.io/badge/Docker-Core%20Stack-2496ED?logo=docker)](docker-compose.yml)
[![Console](https://img.shields.io/badge/Console-Vue%203%20%2B%20Shadcn-4FC08D?logo=vuedotjs)](console/)

[Quickstart](#quickstart) • [Structure](#structure) • [CLI](#cli) • [Docs](docs/README.md) • [Contributing](CONTRIBUTING.md)

</div>

---

## Overview

Operon is a free, local-first browser manager and Chrome DevTools Protocol (CDP) server written in Rust. It uses a local SQLite database and a Vue 3 and Tauri v2 `console` (`host shell`, `kernel`, `micro-app`).

- Docs and specs: [docs/README.md](docs/README.md)
- Newcomer workspace Q&A: [docs/WORKSPACE_QNA.md](docs/WORKSPACE_QNA.md)
- Standard glossary: [GLOSSARY.json](GLOSSARY.json)

## Structure

```text
operon/
├── .github/             # Root CI/release workflows (Rust CLI, Docker)
├── crates/              # Rust workspace (cli, browser)
├── console/             # Submodule (operon-system/console): Vue 3 host shell, micro-apps, Tauri v2, Console/Web CI
├── extensions/vscode/   # VS Code companion extension
├── scripts/             # Local ops, CI, and release helper scripts
├── docs/                # ADRs, specs, index (docs/README.md)
├── skills/              # Agent skills (operon, operon-browser, operon-dev)
├── AGENTS.md            # Agent directives & guardrails
├── CONSTRAINTS.md       # Architectural invariants contract
├── GLOSSARY.json        # Reference domain terminology
└── docker-compose.yml   # Local stack
```

## Quickstart

```bash
git clone --recurse-submodules https://github.com/operon-system/operon.git
cd operon
cp .env.example .env
```

### Docker
```bash
docker compose up -d
```
- Gateway API: `http://localhost:8765` | Console: `http://localhost:5666`

### Install CLI (Windows x64)
Release binaries are currently published for Windows x64 only:
```powershell
irm https://github.com/operon-system/operon/releases/latest/download/install.ps1 | iex
opn setup
```

### Local development
```bash
# Core (Rust)
cargo check --workspace
cargo run --bin operon -- version

# Console (Frontend / Tauri)
pnpm --dir console install --frozen-lockfile
pnpm --dir console dev          # web
pnpm --dir console dev:desktop  # desktop

# Reset & seed local SQLite for UI acceptance testing
node scripts/db-reset.mjs

# Open interactive repo operations menu
pnpm ops
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for local CI checks, `db-reset` flags, and release pipelines.

## CLI

```bash
opn setup                                                       # Tailscale HTTPS + QR pair
opn doctor                                                      # Check gateway, token, Tailscale & driver
opn gateway status
opn gateway start -d
opn web
opn mcp                                                         # stdio MCP server (hidden from --help)
opn browser launch "Campaign-US" --proxy socks5://127.0.0.1:1080
opn secret list
```

## Quiz Hub ([quiz.tuquet.com](https://quiz.tuquet.com))

Operon ships a local-first **Quiz** micro-app (`console/apps/quiz`), live at **[quiz.tuquet.com](https://quiz.tuquet.com)** (catalog at **[quiz.tuquet.com/hub](https://quiz.tuquet.com/hub)**):

- **UI (`console/apps/quiz`)**: Built with Vue 3 + Shadcn; stores quizzes, attempts, and installed pack versions locally, and reads published packs from the Quiz Hub API (`VITE_QUIZ_HUB_URL` / `VITE_QUIZ_HUB_KEY`).
- **Content & Backend (`console/apps/quiz/packs`, `console/apps/quiz/supabase`)**: Quiz packs, JSON Schema, Supabase schema/RLS, and auto-versioned CI/CD publishing via `console/scripts/quiz-hub-mcp/server.mjs`.
- **Run locally**: `pnpm --dir console dev:quiz`
- **Publish updated packs to cloud**: Edit `console/apps/quiz/packs/*.json`, run `pnpm --dir console quiz:validate`, then commit (`feat(quiz-packs): ...`) and `git -C console push origin main` (see [console/apps/quiz/README.md](console/apps/quiz/README.md)).

## License

Licensed under MIT. See [LICENSE](LICENSE).
