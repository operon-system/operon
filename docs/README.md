# Operon Documentation Index

Architectural contracts, domain glossary, ADRs, and delivery specs for `operon-system/operon`.

## Core Contracts & Planning

- [`CONSTRAINTS.md`](../CONSTRAINTS.md) — Non-negotiable system invariants (process isolation, SSOT storage, RLS/Vault, CI gates).
- [`GLOSSARY.md`](GLOSSARY.md) & [`GLOSSARY.json`](../GLOSSARY.json) — Canonical domain terms and file naming conventions (`node scripts/check-glossary.mjs`).
- [`ROADMAP.md`](ROADMAP.md) — Delivery status tracker across specs.

## Architecture Decision Records (`adr/`)

- [ADR-0001: Host Shell & Kernel Architecture](adr/0001-kernel-architecture.md)
- [ADR-0003: Canonical Workspace Terminology](adr/0003-workspace-term.md)
- [ADR-0004: Single Local SQLite Ownership](adr/0004-dual-local-db-boundary.md)

## Specifications (`specs/`)

| Area | Spec | Summary |
| :--- | :--- | :--- |
| **CI/CD** | [`000-cicd/001-github-cloudflare.md`](specs/000-cicd/001-github-cloudflare.md) | GitHub Actions, OSS Gitleaks, Cloudflare Pages & Secrets policy |
| **CI/CD** | [`000-cicd/002-ci-log-viewer.md`](specs/000-cicd/002-ci-log-viewer.md) | Local CI log viewer (`@operon/logs`) & MCP reader |
| **Kernel** | [`001-kernel/001-shell.md`](specs/001-kernel/001-shell.md) | `@operon/kernel` & `host shell` contract |
| **Kernel** | [`001-kernel/002-frontend-routes.md`](specs/001-kernel/002-frontend-routes.md) | Route manifests & micro-app navigation |
| **Auth** | [`002-auth/001-session.md`](specs/002-auth/001-session.md) | Session handoff & RLS boundary |
| **Workspace** | [`003-workspace/001-management.md`](specs/003-workspace/001-management.md) | Multi-workspace CRUD & switching |
| **Sync & Cloud** | [`004-data-sync/001-erd-sync.md`](specs/004-data-sync/001-erd-sync.md) | Single SQLite SSOT, Supabase RPC perimeter & Vault contract |
| **CLI** | [`005-cli/001-overview.md`](specs/005-cli/001-overview.md) | `operon` / `opn` CLI & daemon API (`:8765`) |
| **CLI** | [`005-cli/002-install-and-desk.md`](specs/005-cli/002-install-and-desk.md) | Install scripts, `opn desk` & self-update |
| **Browsers** | [`006-browsers/001-crud.md`](specs/006-browsers/001-crud.md) | `browser profile` CRUD API & SQLite contract |
| **Browsers** | [`006-browsers/002-antidetect-runtime.md`](specs/006-browsers/002-antidetect-runtime.md) | Chromium launcher, fingerprint PRNG & drivers |
| **Browsers** | [`006-browsers/003-console-ui.md`](specs/006-browsers/003-console-ui.md) | `/browsers` Console UI & SSE live panel |
| **Tasks** | [`007-tasks/001-tasks-and-jobs.md`](specs/007-tasks/001-tasks-and-jobs.md) | Task ↔ Browser assignment & Job execution |
