use rusqlite::{Connection, Result, params};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

const MAX_STORED_NOTIFICATIONS: i64 = 100;
const DND_SETTING_KEY: &str = "notifications_dnd";

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StoredNotification {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub message: String,
    #[serde(default = "default_severity")]
    pub severity: String,
    #[serde(default)]
    pub is_read: bool,
    #[serde(default)]
    pub date: String,
    #[serde(default)]
    pub avatar: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub query: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<serde_json::Value>,
}

fn default_severity() -> String {
    "info".to_string()
}

pub struct SqliteNotificationRepository<'a> {
    conn: &'a Connection,
}

impl<'a> SqliteNotificationRepository<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    pub fn list(&self) -> Result<Vec<StoredNotification>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, title, message, severity, is_read, date_label, avatar, link, query_json, state_json
             FROM notifications
             ORDER BY created_at_ms DESC, rowid DESC",
        )?;
        let rows = stmt.query_map([], |row| {
            let query_raw: Option<String> = row.get(8)?;
            let state_raw: Option<String> = row.get(9)?;
            Ok(StoredNotification {
                id: row.get(0)?,
                title: row.get(1)?,
                message: row.get(2)?,
                severity: row.get(3)?,
                is_read: row.get::<_, i64>(4)? != 0,
                date: row.get(5)?,
                avatar: row.get(6)?,
                link: row.get(7)?,
                query: query_raw
                    .as_deref()
                    .and_then(|raw| serde_json::from_str(raw).ok()),
                state: state_raw
                    .as_deref()
                    .and_then(|raw| serde_json::from_str(raw).ok()),
            })
        })?;
        rows.collect()
    }

    pub fn get_dnd(&self) -> Result<bool> {
        let mut stmt = self
            .conn
            .prepare("SELECT value FROM system_settings WHERE key = ?1")?;
        let mut rows = stmt.query(params![DND_SETTING_KEY])?;
        if let Some(row) = rows.next()? {
            let raw: String = row.get(0)?;
            return Ok(raw.trim() == "true");
        }
        Ok(false)
    }

    pub fn set_dnd(&self, dnd: bool) -> Result<()> {
        let val = if dnd { "true" } else { "false" };
        self.conn.execute(
            "INSERT INTO system_settings (key, value, updated_at)
             VALUES (?1, ?2, CURRENT_TIMESTAMP)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = CURRENT_TIMESTAMP",
            params![DND_SETTING_KEY, val],
        )?;
        Ok(())
    }

    pub fn upsert(&self, item: &StoredNotification) -> Result<()> {
        let now_ms = chrono::Utc::now().timestamp_millis();
        let query_json = item
            .query
            .as_ref()
            .and_then(|v| serde_json::to_string(v).ok());
        let state_json = item
            .state
            .as_ref()
            .and_then(|v| serde_json::to_string(v).ok());

        self.conn.execute(
            "INSERT INTO notifications (
                id, title, message, severity, is_read, date_label, avatar, link, query_json, state_json, created_at_ms
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
             ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                message = excluded.message,
                severity = excluded.severity,
                is_read = excluded.is_read,
                date_label = excluded.date_label,
                avatar = excluded.avatar,
                link = excluded.link,
                query_json = excluded.query_json,
                state_json = excluded.state_json,
                created_at_ms = excluded.created_at_ms",
            params![
                item.id,
                item.title,
                item.message,
                item.severity,
                i64::from(item.is_read),
                item.date,
                item.avatar,
                item.link,
                query_json,
                state_json,
                now_ms,
            ],
        )?;

        self.conn.execute(
            "DELETE FROM notifications
             WHERE id NOT IN (
                 SELECT id FROM notifications ORDER BY created_at_ms DESC, rowid DESC LIMIT ?1
             )",
            params![MAX_STORED_NOTIFICATIONS],
        )?;
        Ok(())
    }

    pub fn mark_read(&self, ids: &[String], mark_all: bool) -> Result<usize> {
        if mark_all {
            return self
                .conn
                .execute("UPDATE notifications SET is_read = 1 WHERE is_read = 0", []);
        }
        if ids.is_empty() {
            return Ok(0);
        }
        let placeholders: Vec<String> = (1..=ids.len()).map(|i| format!("?{i}")).collect();
        let sql = format!(
            "UPDATE notifications SET is_read = 1 WHERE is_read = 0 AND id IN ({})",
            placeholders.join(", ")
        );
        self.conn
            .execute(&sql, rusqlite::params_from_iter(ids.iter()))
    }

    pub fn delete_many(&self, ids: &[String]) -> Result<usize> {
        let mut removed = 0_usize;
        for id in ids {
            removed += self
                .conn
                .execute("DELETE FROM notifications WHERE id = ?1", params![id])?;
        }
        Ok(removed)
    }

    pub fn clear(&self) -> Result<()> {
        self.conn.execute("DELETE FROM notifications", [])?;
        Ok(())
    }
}
