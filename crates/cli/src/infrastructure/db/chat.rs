use rusqlite::{Connection, OptionalExtension, Result, params};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

const CHAT_ACTIVE_THREAD_KEY: &str = "chat_active_thread_id";
const CHAT_SETTINGS_KEY: &str = "chat_engine_settings";

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StoredChatThreadSummary {
    pub id: String,
    pub title: String,
    pub message_count: usize,
    pub created_at: String,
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

impl<'a> SqliteChatRepository<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    pub fn list_threads(&self) -> Result<Vec<StoredChatThreadSummary>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, message_count, created_at, updated_at
             FROM chat_threads
             ORDER BY updated_at DESC, rowid DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(StoredChatThreadSummary {
                id: row.get(0)?,
                title: row.get(1)?,
                message_count: row.get::<_, i64>(2)?.max(0) as usize,
                created_at: row.get(3)?,
                updated_at: row.get(4)?,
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
        self.conn.execute(
            "INSERT INTO chat_threads (id, title, message_count, state_json, checkpoints_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, '{\"messages\":[]}', '[]', ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                message_count = excluded.message_count,
                updated_at = excluded.updated_at",
            params![
                summary.id,
                summary.title,
                summary.message_count as i64,
                summary.created_at,
                summary.updated_at,
            ],
        )?;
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

        self.conn.execute(
            "INSERT INTO chat_threads (id, title, message_count, state_json, checkpoints_json, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, '[]', ?5, ?5)
             ON CONFLICT(id) DO UPDATE SET
                title = COALESCE(?6, chat_threads.title),
                message_count = excluded.message_count,
                state_json = excluded.state_json,
                updated_at = excluded.updated_at",
            params![
                thread_id,
                resolved_title,
                msg_count,
                state_json,
                now,
                title.map(str::trim).filter(|s| !s.is_empty()),
            ],
        )?;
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
            "INSERT INTO chat_threads (id, title, message_count, state_json, checkpoints_json, created_at, updated_at)
             VALUES (?1, 'New Session', 0, '{\"messages\":[]}', ?2, ?3, ?3)
             ON CONFLICT(id) DO UPDATE SET checkpoints_json = excluded.checkpoints_json, updated_at = excluded.updated_at",
            params![thread_id, json, now],
        )?;

        Ok(list)
    }

    pub fn delete_thread(&self, thread_id: &str) -> Result<bool> {
        let deleted = self
            .conn
            .execute("DELETE FROM chat_threads WHERE id = ?1", params![thread_id])?;
        Ok(deleted > 0)
    }
}
