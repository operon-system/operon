---
id: SPEC-0501
title: Local CI and Delivery
status: implemented
created: 2026-11-20
updated: 2026-12-08
---

# SPEC-0501: Local CI and Delivery

## Goal

Run Rust and console checks locally before release.

- Use GitHub Actions for hosted builds and release artifacts.
- Run `node scripts/local-ci.mjs all` before pushing.
- Do not add remote runtime dependencies or hosted account state.
