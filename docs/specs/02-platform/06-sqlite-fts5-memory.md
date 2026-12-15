---
id: SPEC-0206
title: SQLite FTS5 Session Recall & Bounded Workspace Memory
status: implemented
updated: 2026-12-15
depends_on: [SPEC-0102, SPEC-0103, SPEC-0202, SPEC-0204, SPEC-0402]
---

# SPEC-0206: SQLite FTS5 Session Recall & Bounded Workspace Memory

## 1. Purpose

Give `@operon/chat` and IDE assistants fast full-text search across past local chat sessions plus curated, size-bounded memory notes per `workspace` inside local SQLite.

## 2. Scope

- **In-Scope:**
  - Bundled SQLite FTS5 virtual table (`chat_threads_fts`) indexing chat thread titles and plain message text with `bm25` ranking and highlighted snippets.
  - Idempotent startup backfill so existing threads in `chat_threads` become searchable immediately without manual reindexing.
  - Curated per-workspace memory entries (`workspace_memories`) categorized as `fact`, `preference`, or `rule`, capped at 8,000 characters per workspace.
  - Unified exposure through `/api/v1/chat/recall`, `/api/v1/memory*`, `@operon/sdk`, `opn mcp` (`chat_recall`, `memory_list`, `memory_save`, `memory_delete`), and `@operon/chat` sidebar recall + context injection.
- **Out-of-Scope:**
  - External vector databases, cloud embedding APIs, or cross-device memory syncing.

## 3. Business Rules

- **BR-1 (Safe FTS5 Query Sanitization):** Search queries passed to `GET /api/v1/chat/recall` must sanitize special FTS5 operators so malformed user punctuation never fails with a SQLite syntax error.
- **BR-2 (Synchronized Index Maintenance):** Saving or deleting a chat thread updates `chat_threads_fts` in the same SQLite write path so deleted threads disappear from recall immediately.
- **BR-3 (Bounded Workspace Memory Budget):** Total stored content across all `workspace_memories` entries for a single `workspace_id` must not exceed 8,000 characters. Writes that exceed the budget fail fast with `409 Conflict` instead of silently truncating existing entries.
- **BR-4 (Plain Text Isolation From Secrets):** Workspace memory stores operational notes and preferences only; account credentials belong strictly in the AES-256-GCM secret store (`SPEC-0102`, `SPEC-0204`).

## 4. Acceptance Scenarios

- **Cross-Session Message Recall:** Given a saved thread whose messages mention `proxy-eu-04`, when the operator searches `proxy-eu-04` in `ChatThreadSidebar` or `GET /api/v1/chat/recall`, then the matching thread returns with a text snippet even if the thread title omits that phrase.
- **Bounded Memory Guard:** Given a `workspace` whose saved memory entries total 7,950 characters, when a request attempts to save an additional 200-character note, then the `gateway` returns `409 Conflict` with the current budget limit.

## 5. Technical Anchors

- **SQLite & Repositories:** `crates/cli/src/infrastructure/db/schema.rs`, `crates/cli/src/infrastructure/db/chat.rs`, `crates/cli/src/infrastructure/db/memory.rs`.
- **Gateway & MCP:** `crates/cli/src/api/handlers/memory.rs`, `crates/cli/src/api/handlers/chat.rs`, `crates/cli/src/commands/mcp/tools/skills_memory.rs`.
- **Console UI:** `console/apps/chat/src/components/ChatThreadSidebar.vue`, `console/apps/chat/src/components/ChatKnowledgeDialog.vue`.
- **Verification:** `node scripts/local-ci.mjs core && node scripts/local-ci.mjs console`.
