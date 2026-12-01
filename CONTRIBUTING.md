# Contributing

## 1. Setup

```bash
git clone --recurse-submodules https://github.com/operon-system/operon.git
cd operon
cp .env.example .env
pnpm --dir console install
node scripts/doctor.mjs
cargo check --workspace --all-targets
```

Requires **Git**, **Rust** (edition 2024), **Node 20+**, **pnpm 9+**, and optionally **Docker**.

## 2. Local Dev & Testing

- **Fast checks:** `cargo check --workspace --all-targets` · `pnpm --dir console check:type` · `pnpm --dir console desktop:check`
- **Live dev (`daemon` + Console):**
  ```bash
  node scripts/switch.mjs dev --build
  opn daemon start -H 127.0.0.1 -p 8765 -d
  pnpm --dir console dev          # Web (:5320) or dev:desktop
  ```
  Use `DATA_DIR` for a temporary runtime data folder and `OPERON_HOME` when testing installer scripts (`install.ps1` / `install.sh`). Restore release binaries with `node scripts/switch.mjs release`. For standalone Console ports (`5320..5325`), `subsystem.json` checkout, and updater simulation, see [`console/docs/DEVELOPMENT.md`](console/docs/DEVELOPMENT.md).
- **Reset local SQLite (`~/.operon/data/operon.sqlite`):**
  ```bash
  node scripts/db-reset.mjs               # --workspace <id> | --all | --offline
  ```
  Seed fixtures live in [`crates/cli/src/infrastructure/db/seed.rs`](crates/cli/src/infrastructure/db/seed.rs).

## 3. Local CI & Release Guardrails

Run before opening a PR against `main`:

```bash
node scripts/local-ci.mjs all           # glossary, core, console, docker
gitleaks detect --no-banner --redact
```

- **Status & releases:** `node scripts/releases.mjs --commands`. Centralized GitHub Actions & Cloudflare deploy live in [`docs/specs/000-cicd/001-github-cloudflare.md`](docs/specs/000-cicd/001-github-cloudflare.md); Console release lifecycle lives in [`console/docs/RELEASING.md`](console/docs/RELEASING.md).
- **VPS limits:** Never run `cargo build --release` on low-RAM hosts; keep `target/` disk usage under 85%.
- **Commits:** Follow [Conventional Commits](https://www.conventionalcommits.org/) and canonical terms in [`GLOSSARY.json`](GLOSSARY.json) (commit inside `console/` submodule before root).

## Links

- **Discussions:** [operon-system/operon/discussions](https://github.com/operon-system/operon/discussions)
- **Security:** [SECURITY.md](SECURITY.md)
