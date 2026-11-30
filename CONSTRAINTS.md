# Quality and Architectural Constraints Contract

This document codifies the non-negotiable architectural boundaries, system invariants, and quality gates for the Operon project. All contributors, automated tools, and AI agents must strictly uphold these contracts without weakening assertions or introducing shims.

---

## 1. Process Lifecycle & State Ownership

### Invariant P1: Single-Instance Engine Arbitration
- **Principle:** Exactly one automation runtime engine may bind to the local loopback management interface (`127.0.0.1:8765`) and manipulate browser hardware drivers at any given moment.
- **Enforcement:**
  - Any auxiliary surface (Desktop Desktop GUI / CLI client) must perform pre-flight health discovery prior to binding.
  - If an active daemon responds, the secondary surface must forfeit spawning an internal engine and seamlessly attach in **Client View Mode**.
  - Embedded engine instances must be explicitly flagged to prevent background state collisions.

### Invariant P2: Asymmetric Lifecycle Isolation
- **Principle:** Presentation surfaces (UI/Tauri) are decoupled consumer views; their termination, reload, or crash must never interrupt background execution workloads.
- **Enforcement:**
  - Standalone daemon processes manage their own lifecycle and continuous job queues independently of client connections.
  - Client exit hooks must only clean up client-owned resources without propagating SIGTERM or kill signals to detached daemon engines.

### Invariant P3: Supervisor PID Integrity
- **Principle:** Process ID ownership files in `~/.operon/` are exclusive leases reserved for standalone supervisors.
- **Enforcement:**
  - Process termination signals must cross-verify executable identities against OS kernel tables before execution to prevent accidental termination of unrelated processes.

---

## 2. Single Source of Truth (SSOT) & Fail-Fast Doctrine

### Invariant S1: Strict SSOT Storage Hierarchy
- **Principle:** All system identities, daemon runtimes, browser profiles, databases, and logs must resolve exclusively to `~/.operon/<pillar>/` (or `$DATA_DIR/<pillar>/`).
- **Enforcement:**
  - Storing state in flat root paths (`~/.operon/workflows`), legacy directories (`~/.tq`, `~/.operon`, `~/.automa`), or scattered temp files is strictly prohibited.

### Invariant S2: Zero-Shim & No-Fallback Invariant
- **Principle:** No backward-compatibility shims, union types, or fallback chains may be used to mask schema drift or missing configurations.
- **Enforcement:**
  - If a mandatory configuration or environment variable is missing, the system must fail fast with actionable diagnostics rather than silently defaulting to dangerous assumptions.
  - Canonical terminology must be applied uniformly across all interfaces; legacy aliases must be ripped and replaced at the source.

---

## 3. Job Queue & Browser Sandbox

### Invariant M1: Lease-Based Job Claiming
- **Principle:** `device`s claim `job`s through non-blocking database transactions with time limits.
- **Enforcement:**
  - `device`s claim `job`s with `FOR UPDATE SKIP LOCKED`.
  - Each running `job` holds a `lease_expires_at` deadline. If a `device` disconnects or stalls, expired `job`s return for another `device` to claim without double runs.

### Invariant M2: Browser Profile Isolation
- **Principle:** Running `browser profile`s must not leak state or collide with each other.
- **Enforcement:**
  - Fingerprint seeds, screen sizes, and `proxy` settings stay isolated per profile folder.
  - Concurrent `browser session`s use separate debugging ports and user-data directories.

---

## 4. Cloud Database & Storage Rules (Supabase / Postgres)

### Invariant D1: Public RPC Layer
- **Principle:** Clients and `device`s must never query or write private schemas (`operon`, `secrets`) directly.
- **Enforcement:**
  - All cloud calls go through `public.*` RPC functions.
  - User-facing RPCs run as `SECURITY INVOKER` so Postgres Row-Level Security (RLS) checks the caller JWT.

### Invariant D2: Connection Pooling
- **Principle:** `device` connections must not exhaust Postgres connection limits.
- **Enforcement:**
  - Enrolled `device`s connect through the Transaction Pooler (Port 6543 / Supavisor).
  - Direct Session access (Port 5432) is only for migrations, seeds, and admin checks.

### Invariant D3: Migrations Only
- **Principle:** Database schemas live only in versioned SQL files; manual dashboard schema edits are banned.
- **Enforcement:**
  - All tables, RLS policies, functions, and triggers live in `supabase/migrations/`.
  - Schema changes must pass local checks before Staging/Production deploy.

---

## 5. Zero-Trust Security Perimeter & Credential Isolation

### Invariant Z1: Zero-Knowledge Secret Governance
- **Principle:** Sensitive credentials (account passwords, proxy credentials, OTP keys) must never reside in plaintext on disk, in git commits, or in raw database columns.
- **Enforcement:**
  - Cloud-stored secrets are encrypted using Supabase Vault Key-Encryption-Keys (KEK) and per-workspace Data-Encryption-Keys (DEK).
  - Desktop secrets are decrypted only within device-enrolled memory spaces holding valid asymmetric keys (`.device_key`).

### Invariant Z2: Unified Mutual Identity & Session Revocation
- **Principle:** Device identity and operator access tokens must maintain synchronized authentication state across all operational surfaces.
- **Enforcement:**
  - Desktop GUI and CLI share the verified identity state (`~/.operon/system/.identity.json`).
  - Revocation of a session on any surface immediately invalidates authentication tokens across all local tools.

---

## 6. Resource Protection & Quality Verification Gates

### Invariant Q1: Environment Resource Boundaries
- **Principle:** Development and staging host environments (VPS / local nodes) must prioritize stability and remain responsive.
- **Enforcement:**
  - **Never run `cargo build --release` on resource-constrained host machines (VPS).** Heavy release compilation is reserved exclusively for GitHub Actions CI/CD runners.
  - Local verification relies on incremental compilation (`cargo check --workspace`). Build artifacts must be pruned to maintain disk usage safely $\le 85\%$.

### Invariant Q2: Zero-Bypass Pre-Push Gates
- **Principle:** Code merged into the primary branch (`main`) must be verified by automated quality gates.
- **Enforcement:**
  - **Rust Toolchain:** Must pass `cargo fmt --all -- --check`, `cargo check --workspace --all-targets`, and `cargo clippy --workspace --all-targets -- -D warnings`.
  - **Console Frontend:** Must satisfy `pnpm --dir console check:type` (0 errors) and dependency catalog constraints (`"catalog:"`).
  - **Security Gate:** Must pass automated Gitleaks secret verification with zero detected credential leaks.
