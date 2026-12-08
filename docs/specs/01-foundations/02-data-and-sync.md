---
id: SPEC-0102
title: Local SQLite and Secret Store
status: implemented
created: 2026-11-20
updated: 2026-12-08
depends_on: [SPEC-0100]
---

# SPEC-0102: Local SQLite and Secret Store

## Goal

Keep runtime state on the local device.

- The CLI owns SQLite under `~/.operon/data/operon.sqlite`.
- Browser profiles, workspaces, proxies, tasks, jobs, and logs stay in local SQLite.
- Secrets use AES-256-GCM and the local key at `~/.operon/system/.secret_key`.
- Remote account data and remote sync are out of scope.

## Rules

- Do not add remote database or remote auth fallbacks.
- Use migrations for SQLite schema changes.
- Serialize secret writes and write atomically.
- Return clear local errors without compatibility shims.
