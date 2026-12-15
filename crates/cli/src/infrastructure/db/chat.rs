use super::fts::{build_fts5_match_query, extract_chat_plain_text};
use rusqlite::{Connection, OptionalExtension, Result, params};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

const CHAT_ACTIVE_THREAD_KEY: &str = "chat_active_thread_id";
const CHAT_SETTINGS_KEY: &str = "chat_engine_settings";

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StoredChatThreadSummary {
    pub id: String,
    #[serde(default)]
    pub workspace_id: String,
    pub title: String,
    pub message_count: usize,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ChatRecallMatch {
    pub thread_id: String,
    pub workspace_id: String,
    pub title: String,
    pub snippet: String,
    pub message_count: usize,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChatEngineSettingsRecord {
    #[serde(default)]
    pub api_key: String,
    #[serde(default)]
    pub base_url: String,
    #[serde(default)]
    pub custom_model: String,
    #[serde(default = "default_model_id")]
    pub selected_model_id: String,
    #[serde(default = "default_sse_url")]
    pub sse_url: String,
}

fn default_model_id() -> String {
    "operon-ops-v1".to_string()
}

fn default_sse_url() -> String {
    "/api/v1/chat".to_string()
}

impl Default for ChatEngineSettingsRecord {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            base_url: String::new(),
            custom_model: String::new(),
            selected_model_id: default_model_id(),
            sse_url: default_sse_url(),
        }
    }
}

pub struct SqliteChatRepository<'a> {
    conn: &'a Connection,
}

fn sync_thread_fts(
    conn: &Connection,
    thread_id: &str,
    workspace_id: &str,
    title: &str,
    body_text: &str,
) -> Result<()> {
    conn.execute(
        "DELETE FROM chat_threads_fts WHERE thread_id = ?1",
        params![thread_id],
    )?;
    conn.execute(
        "INSERT INTO chat_threads_fts (thread_id, workspace_id, title, body_text)
         VALUES (?1, ?2, ?3, ?4)",
        params![thread_id, workspace_id, title, body_text],
    )?;
    Ok(())
}

impl<'a> SqliteChatRepository<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    pub fn list_threads(&self) -> Result<Vec<StoredChatThreadSummary>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, workspace_id, title, message_count, created_at, updated_at
             FROM chat_threads
             ORDER BY updated_at DESC, rowid DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(StoredChatThreadSummary {
                id: row.get(0)?,
                workspace_id: row.get(1)?,
                title: row.get(2)?,
                message_count: row.get::<_, i64>(3)?.max(0) as usize,
                created_at: row.get(4)?,
                updated_at: row.get(5)?,
            })
        })?;
        rows.collect()
    }

    pub fn recall_threads(
        &self,
        query: &str,
        workspace_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<ChatRecallMatch>> {
        let Some(match_expr) = build_fts5_match_query(query) else {
            return Ok(Vec::new());
        };
        let ws_filter = workspace_id.unwrap_or("").trim();
        let bounded_limit = limit.clamp(1, 50) as i64;
        let mut stmt = self.conn.prepare(
            "SELECT f.thread_id, t.workspace_id, t.title,
                    snippet(chat_threads_fts, 3, '[', ']', ' ... ', 20) AS snippet,
                    t.message_count, t.updated_at
             FROM chat_threads_fts f
             JOIN chat_threads t ON t.id = f.thread_id
             WHERE chat_threads_fts MATCH ?1
               AND (?2 = '' OR t.workspace_id = ?2)
             ORDER BY bm25(chat_threads_fts, 2.0, 1.0), t.updated_at DESC
             LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![match_expr, ws_filter, bounded_limit], |row| {
            let snippet_raw: String = row.get(3)?;
            let title: String = row.get(2)?;
            let snippet = if snippet_raw.trim().is_empty() {
                title.clone()
            } else {
                snippet_raw
            };
            Ok(ChatRecallMatch {
                thread_id: row.get(0)?,
                workspace_id: row.get(1)?,
                title,
                snippet,
                message_count: row.get::<_, i64>(4)?.max(0) as usize,
                updated_at: row.get(5)?,
            })
        })?;
        rows.collect()
    }

    pub fn list_checkpoints(
        &self,
    ) -> Result<std::collections::BTreeMap<String, Vec<serde_json::Value>>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, checkpoints_json FROM chat_threads")?;
        let mut out = std::collections::BTreeMap::new();
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (id, raw) = row?;
            let entries: Vec<serde_json::Value> = serde_json::from_str(&raw).unwrap_or_default();
            if !entries.is_empty() {
                out.insert(id, entries);
            }
        }
        Ok(out)
    }

    pub fn get_active_thread_id(&self) -> Result<Option<String>> {
        self.conn
            .query_row(
                "SELECT value FROM system_settings WHERE key = ?1",
                params![CHAT_ACTIVE_THREAD_KEY],
                |row| row.get::<_, String>(0),
            )
            .optional()
    }

    pub fn set_active_thread_id(&self, id: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO system_settings (key, value, updated_at)
             VALUES (?1, ?2, CURRENT_TIMESTAMP)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = CURRENT_TIMESTAMP",
            params![CHAT_ACTIVE_THREAD_KEY, id],
        )?;
        Ok(())
    }

    pub fn get_engine_settings(&self) -> Result<ChatEngineSettingsRecord> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM system_settings WHERE key = ?1",
                params![CHAT_SETTINGS_KEY],
                |row| row.get::<_, String>(0),
            )
            .optional()?;
        match raw {
            Some(json) => Ok(serde_json::from_str(&json).unwrap_or_default()),
            None => Ok(ChatEngineSettingsRecord::default()),
        }
    }

    pub fn set_engine_settings(&self, settings: &ChatEngineSettingsRecord) -> Result<()> {
        let json = serde_json::to_string(settings)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        self.conn.execute(
            "INSERT INTO system_settings (key, value, updated_at)
             VALUES (?1, ?2, CURRENT_TIMESTAMP)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = CURRENT_TIMESTAMP",
            params![CHAT_SETTINGS_KEY, json],
        )?;
        Ok(())
    }

    pub fn create_thread(&self, summary: &StoredChatThreadSummary) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO chat_threads (id, workspace_id, title, message_count, state_json, checkpoints_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, '{\"messages\":[]}', '[]', ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
                workspace_id = CASE WHEN excluded.workspace_id != '' THEN excluded.workspace_id ELSE chat_threads.workspace_id END,
                title = excluded.title,
                message_count = excluded.message_count,
                updated_at = excluded.updated_at",
            params![
                summary.id,
                summary.workspace_id,
                summary.title,
                summary.message_count as i64,
                summary.created_at,
                summary.updated_at,
            ],
        )?;
        let body_text = tx
            .query_row(
                "SELECT state_json FROM chat_threads WHERE id = ?1",
                params![summary.id],
                |row| row.get::<_, String>(0),
            )
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .map(|v| extract_chat_plain_text(&v))
            .unwrap_or_default();
        sync_thread_fts(
            &tx,
            &summary.id,
            &summary.workspace_id,
            &summary.title,
            &body_text,
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_thread_state(&self, thread_id: &str) -> Result<Option<serde_json::Value>> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT state_json FROM chat_threads WHERE id = ?1",
                params![thread_id],
                |row| row.get(0),
            )
            .optional()?;
        Ok(raw.and_then(|s| serde_json::from_str(&s).ok()))
    }

    pub fn save_thread_state(
        &self,
        thread_id: &str,
        state: &serde_json::Value,
        title: Option<&str>,
        workspace_id: Option<&str>,
    ) -> Result<()> {
        let state_json = serde_json::to_string(state)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        let msg_count = state
            .get("messages")
            .and_then(|m| m.as_array())
            .map_or(0_i64, |arr| arr.len() as i64);
        let now = chrono::Utc::now().to_rfc3339();
        let resolved_title = title
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("New Session");
        let resolved_ws = workspace_id.unwrap_or("").trim();

        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO chat_threads (id, workspace_id, title, message_count, state_json, checkpoints_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, '[]', ?6, ?6)
             ON CONFLICT(id) DO UPDATE SET
                workspace_id = CASE WHEN ?2 != '' THEN ?2 ELSE chat_threads.workspace_id END,
                title = COALESCE(?7, chat_threads.title),
                message_count = excluded.message_count,
                state_json = excluded.state_json,
                updated_at = excluded.updated_at",
            params![
                thread_id,
                resolved_ws,
                resolved_title,
                msg_count,
                state_json,
                now,
                title.map(str::trim).filter(|s| !s.is_empty()),
            ],
        )?;

        let (stored_ws, stored_title): (String, String) = tx.query_row(
            "SELECT workspace_id, title FROM chat_threads WHERE id = ?1",
            params![thread_id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let body_text = extract_chat_plain_text(state);
        sync_thread_fts(&tx, thread_id, &stored_ws, &stored_title, &body_text)?;
        tx.commit()?;
        Ok(())
    }

    pub fn add_checkpoint(
        &self,
        thread_id: &str,
        entry: &serde_json::Value,
    ) -> Result<Vec<serde_json::Value>> {
        let existing_raw: Option<String> = self
            .conn
            .query_row(
                "SELECT checkpoints_json FROM chat_threads WHERE id = ?1",
                params![thread_id],
                |row| row.get(0),
            )
            .optional()?;

        let mut list: Vec<serde_json::Value> = existing_raw
            .as_deref()
            .and_then(|s| serde_json::from_str(s).ok())
            .unwrap_or_default();
        list.push(entry.clone());

        let json = serde_json::to_string(&list)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        let now = chrono::Utc::now().to_rfc3339();

        self.conn.execute(
            "INSERT INTO chat_threads (id, workspace_id, title, message_count, state_json, checkpoints_json, created_at, updated_at)
             VALUES (?1, '', 'New Session', 0, '{\"messages\":[]}', ?2, ?3, ?3)
             ON CONFLICT(id) DO UPDATE SET checkpoints_json = excluded.checkpoints_json, updated_at = excluded.updated_at",
            params![thread_id, json, now],
        )?;

        Ok(list)
    }

    pub fn delete_thread(&self, thread_id: &str) -> Result<bool> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM chat_threads_fts WHERE thread_id = ?1",
            params![thread_id],
        )?;
        let deleted = tx.execute("DELETE FROM chat_threads WHERE id = ?1", params![thread_id])?;
        tx.commit()?;
        Ok(deleted > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::db::OperonDb;
    use serde_json::json;

    #[test]
    fn test_chat_fts_backfill_recall_workspace_isolation_and_delete() {
        let db = OperonDb::new_in_memory().unwrap();
        let repo = db.chat();

        // Pre-seed a legacy blank-workspace thread directly in chat_threads without FTS5 row.
        db.raw_conn()
            .execute(
                "INSERT INTO chat_threads (id, workspace_id, title, message_count, state_json, checkpoints_json, created_at, updated_at)
                 VALUES ('t_blank', '', 'Legacy', 1, ?1, '[]', '2026-12-15T00:00:00Z', '2026-12-15T00:00:00Z')",
                params![json!({ "messages": [{ "role": "user", "parts": [{ "type": "text", "content": "proxy-eu-04 legacy note" }] }] }).to_string()],
            )
            .unwrap();
        // Run startup init_db backfill.
        crate::infrastructure::db::schema::init_db(db.raw_conn()).unwrap();

        repo.save_thread_state(
            "t_a",
            &json!({
                "messages": [
                    { "role": "user", "parts": [{ "type": "text", "content": "Check proxy-eu-04 latency" }] }
                ]
            }),
            Some("EU Audit"),
            Some("ws_a"),
        )
        .unwrap();

        // ws_a sees only t_a; blank/other workspaces must not bleed into ws_a.
        let hits_a = repo
            .recall_threads("proxy-eu-04", Some("ws_a"), 10)
            .unwrap();
        assert_eq!(hits_a.len(), 1);
        assert_eq!(hits_a[0].thread_id, "t_a");
        assert!(hits_a[0].snippet.contains("proxy-eu-04"));

        // ws_b sees zero matches.
        assert!(
            repo.recall_threads("proxy-eu-04", Some("ws_b"), 10)
                .unwrap()
                .is_empty()
        );

        assert!(repo.delete_thread("t_a").unwrap());
        assert!(
            repo.recall_threads("proxy-eu-04", Some("ws_a"), 10)
                .unwrap()
                .is_empty()
        );
    }
}
