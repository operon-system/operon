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

## 2. Local Dev & Live Testing

- **Fast checks:** `cargo check --workspace --all-targets` · `pnpm --dir console check:type` · `pnpm --dir console desktop:check`
- **Live dev (`daemon` + UI):**
  ```bash
  node scripts/switch.mjs dev --build
  opn daemon start -H 127.0.0.1 -p 8765 -d
  pnpm --dir console dev          # Web (:5320) or pnpm --dir console dev:desktop
  ```
  Use a temporary `DATA_DIR` / `OPERON_HOME` when testing install flows. Restore release binaries with `node scripts/switch.mjs release`.
- **Reset local SQLite (`~/.operon/data/operon.sqlite`):**
  ```bash
  node scripts/db-reset.mjs               # --workspace <id> | --all | --offline
  ```
  Seed fixtures live in [`crates/cli/src/infrastructure/db/seed.rs`](crates/cli/src/infrastructure/db/seed.rs).
- **Desktop updater simulation:**
  ```bash
  pnpm --dir console updater:simulate     # Add -- --server-only --apply-config for live dev:desktop test
  ```

## 3. Local CI & Security Checks

Run before opening a PR against `main`:

```bash
node scripts/local-ci.mjs core          # cargo fmt, clippy -D warnings, cargo test
node scripts/local-ci.mjs console       # release, architecture, circular, type, lint, i18n, test, dep
node scripts/local-ci.mjs glossary      # canonical terms & filenames (GLOSSARY.json)
node scripts/local-ci.mjs docker        # docker compose config -q
node scripts/local-ci.mjs all           # full suite
gitleaks detect --no-banner --redact
```

## 4. Release & Guardrails

- **Console Web (Cloudflare Pages):** Automatic on push to `main` touching `console/**` via `.github/workflows/console-deploy-pages.yml`.
- **Core CLI (`operon` / `opn`):** Push tag `core-v*` (or run `.github/workflows/release.yml`).
- **Desktop App (Tauri):** Trigger `.github/workflows/console-release-prepare.yml` and `console-release.yml` manually (`console-v*` tag trigger paused).
- **Release status:** `node scripts/releases.mjs --commands` & `pnpm --dir console release:check` (commit inside `console/` submodule before root).
- **VPS limits:** Never run `cargo build --release` on low-RAM hosts; keep `target/` disk usage under 85%.
- **Commits:** Follow [Conventional Commits](https://www.conventionalcommits.org/) and canonical terms in [`GLOSSARY.json`](GLOSSARY.json).

## Links

- **Discussions:** [operon-system/operon/discussions](https://github.com/operon-system/operon/discussions)
- **Security:** [SECURITY.md](SECURITY.md)
