---
id: SPEC-0201
title: Local Auth, Session, and Permission Boundary
status: draft
created: 2026-11-20
updated: 2026-12-08
depends_on: [SPEC-0102, SPEC-0103]
---

# SPEC-0201: Local Auth, Session, and Permission Boundary

## Goal

Keep CLI, Web Console, and Desktop app on the local `daemon` (`:8765`) without remote account auth or remote session sync.

## Implemented

- The `host shell` uses local operator state through `useKernel().auth`.
- The `daemon` bearer token protects `/api/v1/*`.
- `GET /api/v1/health` stays available for local readiness checks.
- Desktop loopback pairing is out of scope.
- Remote sign-in, sign-out, identity sync, and remote workspace sync are out of scope.

## Local Session Rules

- Store session state under `~/.operon/`.
- Use `workspace` records in local SQLite to isolate data.
- Never store account credentials in plain text.
- Never add remote auth callbacks or remote data fallback paths.
