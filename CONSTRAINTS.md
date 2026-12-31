# Quality and Architectural Constraints Contract

This document defines the strict architecture boundaries, system rules, and quality gates for Operon. Contributors, tools, and AI agents must follow these rules without weakening checks or adding compatibility shims.

---

## 1. Process Lifecycle & State Ownership

### Invariant P1: Single Gateway Instance
- Rule: Only one local `gateway` can bind to `127.0.0.1:8765` and manage `browser driver` binaries at a time.
- Enforcement:
  - CLI and UI clients (Web Console or Desktop app) must make sure that `GET /api/v1/health` does not respond before they start a local `gateway`.
  - If an active `gateway` responds, the client must not start a second `gateway`. The client must connect to the running `gateway`.
  - If a client starts an embedded `gateway`, it must flag that process to prevent state conflicts.

### Invariant P2: Independent UI and Gateway Lifecycles
- Rule: UI clients (Web Console and Desktop app) are decoupled views. Closing, reloading, or crashing a UI client must never stop background `gateway` work.
- Enforcement:
  - Standalone `gateway` processes manage their own lifecycle and queues independently of client connections.
  - Client exit hooks must clean up only client-owned resources. Hooks must never send `SIGTERM` or kill signals to a standalone `gateway`.

### Invariant P3: PID Lock Integrity
- Rule: Only the standalone `gateway` uses PID lock files in `~/.operon/`.
- Enforcement:
  - Before the `gateway` sends a kill signal, it must make sure that the target executable matches the OS process list. This prevents stopping unrelated processes.

---

## 2. Single Source of Truth (SSOT) & Fail-Fast Rules

### Invariant S1: Single Local Storage Root
- Rule: Store system identity files, `browser driver` files, `browser profile` folders, databases, and logs under `~/.operon/` (or `$DATA_DIR/`). Use only the standard directories (`bin/`, `apps/desk/`, `apps/web/`, `browser/`, `data/`, `logs/`, `system/`).
- Enforcement:
  - Do not save state in ungrouped root paths (`~/.operon/workflows`), legacy folders (`~/.tq`, `~/.automa`), or scattered temporary files.

### Invariant S2: Fail-Fast & No Shims
- Rule: Do not use fallback shims (compatibility wrappers), union types, or fallback chains to hide schema drift (database or API mismatches) or missing configuration.
- **Enforcement:**
  - If a required configuration or environment variable is missing, the system must fail fast with a clear error instead of guessing a default.
  - Use canonical terms from [`GLOSSARY.json`](GLOSSARY.json) as reference across code, UI copy, and docs.

---

## 3. Browser Sandbox

### Invariant M1: Local-Only Project Scope
- **Rule:** Operon's core runtime is strictly a **100% local-first** local application. All contributors and agents must keep core runtime fixes and features inside this local-only scope.
- **Exception:** `console/apps/quiz`, `console/apps/landing`, and `console/apps/browsers` stay in `console/` to share base packages, with separate web/cloud CI and deploy workflows.
- **Enforcement:**
  - Do not implement remote account sync, remote login, remote `device` pairing, external error reporting, or remote server fallbacks.
  - Keep CORS and launcher URLs locked to local loopback (`127.0.0.1`, `localhost`, `tauri://`, and browser extensions) with the single exact-match HTTP/SSE exception `https://browser.tuquet.com` (Bearer token required on all non-health routes; no wildcard `*.tuquet.com`; terminal WebSocket stays loopback/Tauri only). Zero silent outbound startup requests.

### Invariant M2: Browser Profile Isolation
- **Rule:** Running `browser profile`s must not leak state or collide with each other.
- **Enforcement:**
  - Fingerprint seeds, screen sizes, and `proxy` settings stay isolated per profile folder.
  - Concurrent `browser session`s use separate debugging ports and user-data directories.

---

## 4. Local-First Storage & Interface Boundaries

### Invariant D1: Zero Remote Runtime Dependencies
- **Rule:** Core domain modules (`gateway`, `browser`, `secret`, `workspace`) must run completely local-only without remote providers or no-op sync shims.
- **Enforcement:**
  - Persist `workspace`, `browser profile`, `proxy pool`, and `task` state strictly in local SQLite (`~/.operon/data/operon.sqlite`).
  - Console workspace and auth state run behind `KernelAuthContext` and `WorkspaceBackend` interfaces (`local_operator` and device-local storage only).

---

## 5. Security and Credential Isolation

### Invariant Z1: Local Encrypted Secrets
- Rule: Never store sensitive credentials (account passwords, proxy credentials, OTP keys) in plaintext on disk or in Git commits.
- Enforcement:
  - The local `secret` store encrypts credential payloads with AES-256-GCM before writing `~/.operon/system/secrets.json` (and `~/.operon/system/.secret_key`).
  - Secret writes serialize under an in-process mutex and write atomically via temp file plus rename.

### Invariant Z2: Shared Local State Root
- Rule: CLI and Console clients must read the same local `gateway` API and `~/.operon/` root across all local tools.
- Enforcement:
  - Clients talk to the local `gateway` HTTP API over `127.0.0.1:8765` (or configured `GATEWAY_PORT`) without embedding remote auth state.

---

## 6. Resource Limits & Quality Gates

### Invariant Q1: Build Resource Limits
- Rule: Keep development and staging hosts (VPS and local machines) stable and responsive.
- Enforcement:
  - Never run `cargo build --release` on low-RAM VPS hosts. Heavy release builds run on GitHub Actions CI/CD runners.
  - Run `cargo check --workspace` for local tests. Clean `target/` build artifacts to keep disk usage at or below 85%.

### Invariant Q2: Required Pre-Push Checks
- Rule: Code merged into `main` must pass automated quality gates.
- Enforcement:
  - Rust toolchain: Rust code must pass `cargo fmt --all -- --check`, `cargo check --workspace --all-targets`, and `cargo clippy --workspace --all-targets -- -D warnings`.
  - Console frontend: Console code must pass `pnpm --dir console check:type` (0 errors) and catalog dependency rules (`"catalog:"`).
  - Security gate: All commits must pass `gitleaks` secret scanning with zero detected leaks.
