---
name: low-ram-vps
description: >
  Throttle concurrency and memory usage when building, linting, or running
  local-ci on memory-constrained VPS hosts. Do NOT apply these caps on
  normal development workstations.
---

# Low-RAM VPS Execution Guard

Code and CI defaults run unthrottled so modern developer workstations use full CPU and memory headroom. Apply the flags below **only** when running on a small, memory-constrained VPS (tight RAM and few CPU cores) where full parallel builds risk out-of-memory kills.

## 1. Check Host Capacity First

- Linux/macOS: `free -m` / `nproc`
- Windows: `Get-CimInstance Win32_ComputerSystem | Select NumberOfLogicalProcessors, TotalPhysicalMemory`

If the machine is a normal development workstation with comfortable RAM and multiple cores, run standard commands with **no throttling flags**.

## 2. Constrained Flag Overrides (Low-Memory VPS Only)

| Subsystem | Standard Workstation Command | Low-RAM VPS Override |
| :--- | :--- | :--- |
| Full Local CI | `node scripts/local-ci.mjs all` | `TURBO_CONCURRENCY=1 CARGO_BUILD_JOBS=1 node scripts/local-ci.mjs all --serial` |
| Console Typecheck / Build | `pnpm --dir console check:type` | `TURBO_CONCURRENCY=1 NODE_OPTIONS="--max-old-space-size=1536" pnpm --dir console check:type` |
| Console Lint (`vsh`) | `pnpm --dir console lint` | `pnpm --dir console exec vsh lint --threads=1` |
| Rust Tests / Clippy | `cargo test --workspace` | `CARGO_BUILD_JOBS=1 cargo test -j 1 --workspace` |
| Rust Release Build | *(offloaded to CI)* | **Prohibited on host** (`AGENTS.md`: avoid release builds on small VPS hosts) |

## 3. Recovery on Memory Pressure

- Clean stale Cargo build artifacts when disk gets tight or swap thrashing starts: `cargo clean -p operon` or remove `target/`.
- Inspect CI logs without keeping extra Node/Rust processes alive: `node scripts/local-ci.mjs logs`.
