# Operon Documentation

Contracts, glossary, ADRs, and delivery specs for `operon-system/operon`.

## Core Contracts

- [`CONSTRAINTS.md`](../CONSTRAINTS.md) — Core rules (process isolation, local storage, RLS/Vault, CI gates).
- [`GLOSSARY.md`](GLOSSARY.md) & [`GLOSSARY.json`](../GLOSSARY.json) — Canonical domain terms (`node scripts/check-glossary.mjs`).
- [`CONTRIBUTING.md`](../CONTRIBUTING.md) — Setup, local dev, `db-reset`, updater simulation, local CI, and releases.

## Architecture Decisions (`adr/`)

- [ADR-0001: Kernel Architecture & Micro-App Isolation](adr/0001-kernel-architecture.md)
- [ADR-0003: Canonical Workspace Terminology](adr/0003-workspace-term.md)
- [ADR-0004: Single Local SQLite Ownership](adr/0004-dual-local-db-boundary.md)

## Specifications & Status (`specs/`)

| Area | Spec | Status | Summary |
| :--- | :--- | :--- | :--- |
| **CI/CD** | [`000-cicd/001-github-cloudflare.md`](specs/000-cicd/001-github-cloudflare.md) | `implemented` | GitHub Actions, Gitleaks, Cloudflare Pages, and Secrets policy |
| **CI/CD** | [`000-cicd/002-ci-log-viewer.md`](specs/000-cicd/002-ci-log-viewer.md) | `implemented` | CI log viewer (`@operon/logs`) & MCP `logs_read` |
| **Kernel** | [`001-kernel/001-shell.md`](specs/001-kernel/001-shell.md) | `implemented` | `@operon/kernel`, `host shell` boundaries & code route SSOT pointers |
| **Auth** | [`002-auth/001-session.md`](specs/002-auth/001-session.md) | `draft` | Desktop loopback pairing implemented; offline session cache & revocation planned |
| **Workspace** | [`003-workspace/001-management.md`](specs/003-workspace/001-management.md) | `implemented` | Multi-workspace CRUD, `WorkspaceSelector` & daemon switching |
| **Sync & Cloud** | [`004-data-sync/001-erd-sync.md`](specs/004-data-sync/001-erd-sync.md) | `implemented` | Local SQLite, 3 Supabase migrations, `public.*` RPCs & Secret Store (next: `supabase db reset` runtime check) |
| **CLI** | [`005-cli/001-overview.md`](specs/005-cli/001-overview.md) | `implemented` | `operon` / `opn` CLI, `daemon :8765`, install scripts, `desk` & `update` |
| **Browsers** | [`006-browsers/001-crud.md`](specs/006-browsers/001-crud.md) | `implemented` | `browser profile` CRUD API, SQLite & orphan directory recovery |
| **Browsers** | [`006-browsers/002-antidetect-runtime.md`](specs/006-browsers/002-antidetect-runtime.md) | `implemented` | `browser driver` download, store & resolution |
| **Browsers** | [`006-browsers/003-console-ui.md`](specs/006-browsers/003-console-ui.md) | `implemented` | `/browsers/index` UI & SSE updates |
| **Tasks** | [`007-tasks/001-tasks-and-jobs.md`](specs/007-tasks/001-tasks-and-jobs.md) | `implemented` | `task` ↔ `browser profile` ↔ `job` rules (next: run `job` from `/tasks/index`, 1 active `job` per profile) |
