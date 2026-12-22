set windows-shell := ["pwsh", "-NoLogo", "-Command"]

# List available recipes
default:
    @just --list

# Verify toolchain and git submodule state
check-env:
    @if command -v mise >/dev/null 2>&1; then mise doctor; else echo "mise not installed (using host toolchain):"; rustc --version; node --version; pnpm --version; gitleaks version; docker --version; fi
    git submodule status

# Rust core quality gate (matches .github/workflows/ci.yml)
ci-core:
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace --lib --bins --tests

# Console quality gate (matches console/.github/workflows/ci-console.yml)
ci-console:
    pnpm --dir console release:check
    pnpm --dir console check:architecture
    pnpm --dir console check:circular
    pnpm --dir console check:type
    pnpm --dir console lint
    pnpm --dir console check:i18n
    pnpm --dir console check:cspell
    pnpm --dir console test:unit
    pnpm --dir console check:dep

# Validate Docker Compose configuration
ci-docker:
    docker compose config -q

# Build Docker images and run healthcheck smoke tests
docker-smoke:
    docker compose build
    docker compose up -d --wait --wait-timeout 90
    curl -fsS http://127.0.0.1:8765/api/v1/health
    curl -fsS http://127.0.0.1:5666/ > /dev/null
    docker compose down -v

# Scan Git history and staged changes for secrets (MIT CLI)
ci-secrets:
    gitleaks detect --no-banner --redact

# Verify VS Code companion extension
ci-vscode:
    pnpm --dir extensions/vscode install --frozen-lockfile --offline
    pnpm --dir extensions/vscode typecheck
    pnpm --dir extensions/vscode build
    pnpm --dir extensions/vscode test

# Run root ops script unit tests
ci-scripts:
    node --test scripts/__tests__/*.test.mjs

# Run all local CI checks
ci-all: ci-secrets ci-core ci-console ci-vscode ci-docker ci-scripts

# Release helpers (dry-run by default; pass extra flags like --push or --minor)
release-status:
    node scripts/releases.mjs --commands

release-next target="console" *flags:
    node scripts/releases.mjs --next {{target}} {{flags}}

# Switch local opn binary (status | dev --build | release)
switch mode="status" *flags:
    node scripts/switch.mjs {{mode}} {{flags}}

# Reset and seed local SQLite fixtures
db-reset *flags:
    node scripts/db-reset.mjs {{flags}}
