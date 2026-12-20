# Contributing

## 1. Setup

```bash
git clone --recurse-submodules https://github.com/operon-system/operon.git
cd operon
cp .env.example .env
pnpm --dir console install --frozen-lockfile
node scripts/doctor.mjs
cargo check --workspace --all-targets
```

You need Git, Rust (edition 2024), Node 20+, pnpm 9+, and optionally Docker.

## 2. Local Development and Testing

- Fast checks: `cargo check --workspace --all-targets`, `pnpm --dir console check:type`, `pnpm --dir console desktop:check`.
- Live development (`gateway` and Console):
  ```bash
  node scripts/switch.mjs dev --build
  opn gateway start -H 127.0.0.1 -p 8765 -d
  pnpm --dir console dev          # Web (:5320) or dev:desktop
  ```
  Set `DATA_DIR` to use a temporary runtime data folder. Set `OPERON_HOME` when you test installer scripts (`install.ps1` or `install.sh`). Restore release binaries with `node scripts/switch.mjs release`. For standalone Console ports (`5320..5326`), `subsystem.json` checkout, and updater simulation, see [`docs/console/DEVELOPMENT.md`](docs/console/DEVELOPMENT.md).
- Reset local SQLite (`~/.operon/data/operon.sqlite`):
  ```bash
  node scripts/db-reset.mjs               # --workspace <id> | --all | -y|--yes
  ```
  Seed fixtures are in [`crates/cli/src/infrastructure/db/seed.rs`](crates/cli/src/infrastructure/db/seed.rs).

## 3. Local CI and Release Guardrails

Before you open a pull request against `main`, run these commands:

```bash
node scripts/local-ci.mjs all           # secrets, glossary, core, console, vscode, docker
gitleaks detect --no-banner --redact
```

- Status and releases: Run `node scripts/releases.mjs --commands`. GitHub Actions and Cloudflare deploy docs are in [`docs/specs/05-delivery-ops/01-github-cloudflare.md`](docs/specs/05-delivery-ops/01-github-cloudflare.md). Official daily release guide (VN) is in [`docs/RELEASING.vi.md`](docs/RELEASING.vi.md).
- Virtual private server (VPS) limits: Never run `cargo build --release` on low-RAM hosts. Keep `target/` disk usage under 85%.
- Commits: Follow [Conventional Commits](https://www.conventionalcommits.org/) and use canonical terms from [`GLOSSARY.json`](GLOSSARY.json). Commit inside the `console/` submodule before you commit in root.

## Links

- **Discussions:** [operon-system/operon/discussions](https://github.com/operon-system/operon/discussions)
- **Security:** [SECURITY.md](SECURITY.md)
