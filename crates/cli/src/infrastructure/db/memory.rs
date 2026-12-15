use crate::core::error::ApiError;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

pub const MAX_WORKSPACE_MEMORY_CHARS: usize = 8000;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceMemoryRecord {
    pub id: String,
    pub workspace_id: String,
    pub category: String,
    pub content: String,
    pub source_thread_id: Option<String>,
    pub pinned: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceMemoryListResponse {
    pub entries: Vec<WorkspaceMemoryRecord>,
    pub total_chars: usize,
    pub max_chars: usize,
}

pub struct SqliteMemoryRepository<'a> {
    conn: &'a Connection,
}

fn normalize_category(raw: Option<&str>) -> Result<&'static str, ApiError> {
    match raw.unwrap_or("fact").trim().to_ascii_lowercase().as_str() {
        "fact" => Ok("fact"),
        "preference" => Ok("preference"),
        "rule" => Ok("rule"),
        other => Err(ApiError::BadRequest(format!(
            "Invalid memory category '{other}'. Use 'fact', 'preference', or 'rule'."
        ))),
    }
}

fn row_to_memory(row: &rusqlite::Row<'_>) -> rusqlite::Result<WorkspaceMemoryRecord> {
    Ok(WorkspaceMemoryRecord {
        id: row.get(0)?,
        workspace_id: row.get(1)?,
        category: row.get(2)?,
        content: row.get(3)?,
        source_thread_id: row.get(4)?,
        pinned: row.get::<_, i64>(5)? != 0,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

impl<'a> SqliteMemoryRepository<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    pub fn list_memories(
        &self,
        workspace_id: &str,
    ) -> Result<WorkspaceMemoryListResponse, ApiError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, workspace_id, category, content, source_thread_id, pinned, created_at, updated_at
             FROM workspace_memories
             WHERE workspace_id = ?1
             ORDER BY pinned DESC, updated_at DESC",
        )?;
        let entries = stmt
            .query_map(params![workspace_id], row_to_memory)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let total_chars = entries.iter().map(|e| e.content.chars().count()).sum();
        Ok(WorkspaceMemoryListResponse {
            entries,
            total_chars,
            max_chars: MAX_WORKSPACE_MEMORY_CHARS,
        })
    }

    fn workspace_char_usage(
        &self,
        workspace_id: &str,
        exclude_id: Option<&str>,
    ) -> Result<usize, ApiError> {
        let mut stmt = self.conn.prepare(
            "SELECT content FROM workspace_memories WHERE workspace_id = ?1 AND (?2 IS NULL OR id != ?2)",
        )?;
        let rows = stmt.query_map(params![workspace_id, exclude_id], |row| {
            row.get::<_, String>(0)
        })?;
        let mut total = 0usize;
        for row in rows {
            total += row?.chars().count();
        }
        Ok(total)
    }

    pub fn create_memory(
        &self,
        workspace_id: &str,
        category: Option<&str>,
        content: &str,
        source_thread_id: Option<&str>,
        pinned: bool,
    ) -> Result<WorkspaceMemoryRecord, ApiError> {
        let safe_cat = normalize_category(category)?;
        let trimmed = content.trim();
        if trimmed.is_empty() {
            return Err(ApiError::BadRequest(
                "Memory content cannot be empty".to_string(),
            ));
        }

        let used = self.workspace_char_usage(workspace_id, None)?;
        let incoming = trimmed.chars().count();
        if used + incoming > MAX_WORKSPACE_MEMORY_CHARS {
            return Err(ApiError::Conflict(format!(
                "Workspace memory budget exceeded ({used} + {incoming} > {MAX_WORKSPACE_MEMORY_CHARS} chars). Delete or shorten an existing entry first."
            )));
        }

        let id = format!("mem_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        let now = chrono::Utc::now().to_rfc3339();
        self.conn.execute(
            "INSERT INTO workspace_memories (
                id, workspace_id, category, content, source_thread_id, pinned, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
            params![
                id,
                workspace_id,
                safe_cat,
                trimmed,
                source_thread_id,
                i64::from(pinned),
                now,
            ],
        )?;

        Ok(WorkspaceMemoryRecord {
            id,
            workspace_id: workspace_id.to_string(),
            category: safe_cat.to_string(),
            content: trimmed.to_string(),
            source_thread_id: source_thread_id.map(str::to_string),
            pinned,
            created_at: now.clone(),
            updated_at: now,
        })
    }

    pub fn update_memory(
        &self,
        id: &str,
        category: Option<&str>,
        content: Option<&str>,
        pinned: Option<bool>,
    ) -> Result<WorkspaceMemoryRecord, ApiError> {
        let existing = self
            .conn
            .query_row(
                "SELECT id, workspace_id, category, content, source_thread_id, pinned, created_at, updated_at
                 FROM workspace_memories WHERE id = ?1",
                params![id],
                row_to_memory,
            )
            .optional()?
            .ok_or_else(|| ApiError::NotFound(format!("Workspace memory '{id}' not found")))?;

        let next_cat = match category {
            Some(c) => normalize_category(Some(c))?.to_string(),
            None => existing.category,
        };
        let next_content = match content {
            Some(c) => {
                let t = c.trim();
                if t.is_empty() {
                    return Err(ApiError::BadRequest(
                        "Memory content cannot be empty".to_string(),
                    ));
                }
                t.to_string()
            }
            None => existing.content,
        };

        let used_others = self.workspace_char_usage(&existing.workspace_id, Some(&existing.id))?;
        let next_len = next_content.chars().count();
        if used_others + next_len > MAX_WORKSPACE_MEMORY_CHARS {
            return Err(ApiError::Conflict(format!(
                "Workspace memory budget exceeded ({used_others} + {next_len} > {MAX_WORKSPACE_MEMORY_CHARS} chars)."
            )));
        }

        let next_pinned = pinned.unwrap_or(existing.pinned);
        let now = chrono::Utc::now().to_rfc3339();
        self.conn.execute(
            "UPDATE workspace_memories
             SET category = ?2, content = ?3, pinned = ?4, updated_at = ?5
             WHERE id = ?1",
            params![
                existing.id,
                next_cat,
                next_content,
                i64::from(next_pinned),
                now
            ],
        )?;

        Ok(WorkspaceMemoryRecord {
            id: existing.id,
            workspace_id: existing.workspace_id,
            category: next_cat,
            content: next_content,
            source_thread_id: existing.source_thread_id,
            pinned: next_pinned,
            created_at: existing.created_at,
            updated_at: now,
        })
    }

    pub fn delete_memory(&self, id: &str) -> Result<bool, ApiError> {
        let deleted = self
            .conn
            .execute("DELETE FROM workspace_memories WHERE id = ?1", params![id])?;
        Ok(deleted > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::db::OperonDb;

    #[test]
    fn test_memory_repo_budget_pin_ordering_and_delete() {
        let db = OperonDb::new_in_memory().unwrap();
        let repo = db.memory();

        let note = repo
            .create_memory("ws_a", Some("fact"), "Uses port 8765", None, false)
            .unwrap();
        let rule = repo
            .create_memory("ws_a", Some("rule"), "Always probe proxy first", None, true)
            .unwrap();

        let listed = repo.list_memories("ws_a").unwrap();
        assert_eq!(listed.entries.len(), 2);
        assert_eq!(listed.entries[0].id, rule.id);
        assert_eq!(listed.max_chars, MAX_WORKSPACE_MEMORY_CHARS);

        let filler = "x".repeat(MAX_WORKSPACE_MEMORY_CHARS - listed.total_chars + 1);
        let overflow = repo.create_memory("ws_a", Some("fact"), &filler, None, false);
        assert!(matches!(overflow, Err(ApiError::Conflict(_))));

        let updated = repo
            .update_memory(
                &note.id,
                Some("preference"),
                Some("Updated note"),
                Some(true),
            )
            .unwrap();
        assert_eq!(updated.category, "preference");
        assert!(updated.pinned);
        assert!(repo.delete_memory(&rule.id).unwrap());
    }
}
