# Quality and Architectural Constraints Contract

This document defines the strict architecture boundaries, system rules, and quality gates for Operon. Contributors, tools, and AI agents must follow these rules without weakening checks or adding compatibility shims.

---

## 1. Process Lifecycle & State Ownership

### Invariant P1: Single Daemon Instance
- Rule: Only one local `daemon` can bind to `127.0.0.1:8765` and manage `browser driver` binaries at a time.
- Enforcement:
  - CLI and UI clients (Web Console or Desktop app) must make sure that `GET /api/v1/health` does not respond before they start a local `daemon`.
  - If an active `daemon` responds, the client must not start a second `daemon`. The client must connect to the running `daemon`.
  - If a client starts an embedded `daemon`, it must flag that process to prevent state conflicts.

### Invariant P2: Independent UI and Daemon Lifecycles
- Rule: UI clients (Web Console and Desktop app) are decoupled views. Closing, reloading, or crashing a UI client must never stop background `daemon` work.
- Enforcement:
  - Standalone `daemon` processes manage their own lifecycle and queues independently of client connections.
  - Client exit hooks must clean up only client-owned resources. Hooks must never send `SIGTERM` or kill signals to a standalone `daemon`.

### Invariant P3: PID Lock Integrity
- Rule: Only the standalone `daemon` uses PID lock files in `~/.operon/`.
- Enforcement:
  - Before the `daemon` sends a kill signal, it must make sure that the target executable matches the OS process list. This prevents stopping unrelated processes.

---

## 2. Single Source of Truth (SSOT) & Fail-Fast Rules

### Invariant S1: Single Local Storage Root
- Rule: Store system identity files, `browser driver` files, `browser profile` folders, databases, and logs under `~/.operon/` (or `$DATA_DIR/`). Use only the standard directories (`bin/`, `apps/desk/`, `browser/`, `data/`, `logs/`, `system/`).
- Enforcement:
  - Do not save state in ungrouped root paths (`~/.operon/workflows`), legacy folders (`~/.tq`, `~/.automa`), or scattered temporary files.

### Invariant S2: Fail-Fast & No Shims
- Rule: Do not use fallback shims (compatibility wrappers), union types, or fallback chains to hide schema drift (database or API mismatches) or missing configuration.
- **Enforcement:**
  - If a required configuration or environment variable is missing, the system must fail fast with a clear error instead of guessing a default.
  - Use canonical terms and Simple English rules from [`GLOSSARY.json`](GLOSSARY.json) across code, UI copy, docs, and business content.

---

## 3. Job Queue & Browser Sandbox

### Invariant M1: Lease-Based Job Claiming
- **Rule:** `device`s claim `job`s through non-blocking database transactions with time limits.
- **Enforcement:**
  - `device`s claim `job`s with `FOR UPDATE SKIP LOCKED`.
  - Each running `job` holds a `lease_expires_at` deadline. If a `device` disconnects or stalls, expired `job`s return for another `device` to claim without double runs.

### Invariant M2: Browser Profile Isolation
- **Rule:** Running `browser profile`s must not leak state or collide with each other.
- **Enforcement:**
  - Fingerprint seeds, screen sizes, and `proxy` settings stay isolated per profile folder.
  - Concurrent `browser session`s use separate debugging ports and user-data directories.

---

## 4. Cloud Database & Storage Rules (Supabase / Postgres)

### Invariant D1: Public RPC Layer
- **Rule:** Clients and `device`s must never query or write private schemas (`operon`, `secrets`) directly.
- **Enforcement:**
  - All cloud calls go through `public.*` RPC functions.
  - User-facing RPCs run as `SECURITY INVOKER` so Postgres Row-Level Security (RLS) checks the caller JWT.

### Invariant D2: Connection Pooling
- **Rule:** `device` connections must not exhaust Postgres connection limits.
- **Enforcement:**
  - Enrolled `device`s connect through the Transaction Pooler (Port 6543 / Supavisor).
  - Direct Session access (Port 5432) is only for migrations, seeds, and admin checks.

### Invariant D3: Migrations Only
- Rule: Store database schemas only in versioned SQL files. Do not edit schemas manually in the dashboard.
- Enforcement:
  - All tables, RLS policies, functions, and triggers are in `supabase/migrations/`.
  - Schema changes must pass local tests before Staging or Production deploy.

---

## 5. Security and Credential Isolation

### Invariant Z1: Client-Side Encrypted Secrets
- Rule: Never store sensitive credentials (account passwords, proxy credentials, OTP keys) in plaintext on disk, in Git commits, or in raw database columns.
- Enforcement:
  - Supabase Vault Key-Encryption-Keys (KEK) and per-`workspace` Data-Encryption-Keys (DEK) encrypt cloud-stored `secret` values.
  - Only enrolled `device`s with valid X25519 keys (`.device_key`) decrypt device `secret` values in memory.

### Invariant Z2: Shared Identity and Session Revocation
- Rule: CLI and Desktop app must share the same verified identity state across all local tools.
- Enforcement:
  - Desktop app and CLI share `~/.operon/system/.identity.json`.
  - Signing out or revoking a session on any client invalidates local authentication tokens across all local tools.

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
