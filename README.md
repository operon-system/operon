<div align="center">

# Operon

Local-first browser manager and Chrome DevTools Protocol (CDP) server in Rust.

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-2024%20Edition-orange?logo=rust)](https://www.rust-lang.org)
[![Docker](https://img.shields.io/badge/Docker-Core%20Stack-2496ED?logo=docker)](docker-compose.yml)
[![Console](https://img.shields.io/badge/Console-Vue%203%20%2B%20Shadcn-4FC08D?logo=vuedotjs)](console/)

[Quickstart](#quickstart) • [Structure](#structure) • [CLI](#cli) • [Docs](docs/README.md) • [Contributing](CONTRIBUTING.md)

</div>

---

## Overview

Operon is a local-first browser manager and Chrome DevTools Protocol (CDP) server written in Rust. It uses a Supabase cloud control plane and a Vue 3 and Tauri v2 Console (`host shell`, `kernel`, `micro-app`).

- **Docs & Specs:** [docs/README.md](docs/README.md)
- **Standard Glossary:** [GLOSSARY.json](GLOSSARY.json)

## Structure

```text
operon/
├── .github/             # Centralized CI/CD workflows
├── crates/              # Rust workspace (cli, browser)
├── supabase/            # Cloud control plane (migrations, config, seeds)
├── console/             # Submodule (operon-system/console) — Vue 3 host shell, micro-apps, Tauri v2
├── docs/                # Glossary, ADRs, specs, index (docs/README.md)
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
- Daemon API: `http://localhost:8765` | Console: `http://localhost:5666`

### Local development
```bash
# Core (Rust)
cargo check --workspace
cargo run -p operon --bin operon -- version

# Console (Frontend / Tauri)
pnpm --dir console install
pnpm --dir console dev          # web
pnpm --dir console dev:desktop  # desktop

# Reset & seed local SQLite for UI acceptance testing
node scripts/db-reset.mjs
```

See [CONTRIBUTING.md](CONTRIBUTING.md) for local CI checks, `db-reset` flags, and Cloudflare or release pipelines.

## CLI

```bash
opn daemon status
opn daemon start --cloud
opn browser launch "Campaign-US" --proxy socks5://127.0.0.1:1080
opn secret list
```

## License

Licensed under MIT. See [LICENSE](LICENSE).
