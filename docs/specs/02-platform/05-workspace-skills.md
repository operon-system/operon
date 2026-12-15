---
id: SPEC-0205
title: Workspace Skills & Closed Learning Loop
status: implemented
updated: 2026-12-15
depends_on: [SPEC-0102, SPEC-0103, SPEC-0202, SPEC-0204, SPEC-0402]
---

# SPEC-0205: Workspace Skills & Closed Learning Loop

## 1. Purpose

Let operators and local AI assistants save verified procedures as portable `SKILL.md` files scoped to a `workspace`, search them locally, and load full instructions only when a task needs them.

## 2. Scope

- **In-Scope:**
  - Local storage of workspace skills under `$DATA_DIR/skills/<workspace_id>/<slug>/SKILL.md` with SQLite metadata and FTS5 search index (`skills`, `skills_fts`).
  - Progressive disclosure: list and system-context endpoints return only metadata (`slug`, `name`, `description`, `triggers`, `enabled`, `version`), while full `SKILL.md` content loads on demand.
  - Closed learning loop: updating an existing skill increments `version` so repeated browser or workflow lessons improve over time.
  - Unified access across the local `gateway` HTTP API, `@operon/sdk`, `opn mcp` tools (`skill_list`, `skill_get`, `skill_save`), and `@operon/chat` tools plus UI manager.
- **Out-of-Scope:**
  - Remote skill marketplaces, automatic unreviewed cloud publishing, or auto-installing executable scripts from external URLs.

## 3. Business Rules

- **BR-1 (Single Local Data Root & Path Safety):** Skill directories must reside strictly inside `$DATA_DIR/skills/<workspace_id>/<slug>/`. Skill slugs must contain only lowercase ASCII letters, digits, and hyphens (`[a-z0-9-]+`) to block path traversal.
- **BR-2 (Atomic `SKILL.md` Writes & SQLite Parity):** Creating or updating a skill writes `SKILL.md` atomically via temp file plus rename and updates the `skills` and `skills_fts` tables inside the same gateway handler flow.
- **BR-3 (On-Demand Progressive Disclosure):** Listing skills and composing chat system context must expose only compact metadata and triggers. Full `SKILL.md` bodies load strictly when requested by ID or slug (`load_skill` or `skill_get`).
- **BR-4 (Workspace Boundary & Versioning):** Each skill belongs to one `workspace_id`. Updating a skill increments `version` by 1 and tracks `usage_count` when loaded or applied.

## 4. Acceptance Scenarios

- **Save and Load Skill:** Given an active `workspace`, when an operator or chat assistant saves a skill with slug `login-check`, then `SKILL.md` exists under `$DATA_DIR/skills/<workspace_id>/login-check/SKILL.md`, metadata appears in `GET /api/v1/skills`, and `GET /api/v1/skills/{id}` returns the full body.
- **Skill Refinement:** Given an existing skill at version 1, when `PUT /api/v1/skills/{id}` saves updated steps, then `version` increments to 2 and FTS5 search indexes the new content.
- **Invalid Slug Rejection:** Given a slug containing `..` or slashes, when a save request runs, then the `gateway` rejects it with `400 Bad Request`.

## 5. Technical Anchors

- **Core & Storage:** `crates/cli/src/core/skills.rs`, `crates/cli/src/infrastructure/db/skills.rs`.
- **Gateway & MCP:** `crates/cli/src/api/handlers/skills.rs`, `crates/cli/src/commands/mcp/tools/skills_memory.rs`.
- **Console UI:** `console/apps/chat/src/ai/operon-tools.ts`, `console/apps/chat/src/components/ChatKnowledgeDialog.vue`.
- **Verification:** `node scripts/local-ci.mjs core && node scripts/local-ci.mjs console`.
