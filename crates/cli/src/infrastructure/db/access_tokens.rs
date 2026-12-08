use chrono::{DateTime, Utc};
use rusqlite::{Connection, OptionalExtension, Result, params};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccessTokenRecord {
    pub id: String,
    pub name: String,
    pub token_prefix: String,
    pub status: String,
    pub expires_at: Option<String>,
    pub last_used_at: Option<String>,
    pub revoked_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone)]
pub struct AccessTokenAuthEntry {
    pub id: String,
    pub expires_at: Option<String>,
    pub last_used_at: Option<String>,
    pub revoked_at: Option<String>,
}

pub fn is_timestamp_expired(expires_at: Option<&str>, now: DateTime<Utc>) -> bool {
    let Some(raw) = expires_at.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.with_timezone(&Utc) <= now)
        .unwrap_or(true)
}

pub fn compute_access_token_status(
    revoked_at: Option<&str>,
    expires_at: Option<&str>,
    now: DateTime<Utc>,
) -> String {
    if revoked_at.is_some_and(|s| !s.trim().is_empty()) {
        return "revoked".to_string();
    }
    if is_timestamp_expired(expires_at, now) {
        return "expired".to_string();
    }
    "active".to_string()
}

fn map_access_token_row(row: &rusqlite::Row<'_>) -> Result<AccessTokenRecord> {
    let expires_at: Option<String> = row.get(3)?;
    let last_used_at: Option<String> = row.get(4)?;
    let revoked_at: Option<String> = row.get(5)?;
    let created_at: String = row.get(6)?;
    let status =
        compute_access_token_status(revoked_at.as_deref(), expires_at.as_deref(), Utc::now());

    Ok(AccessTokenRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        token_prefix: row.get(2)?,
        status,
        expires_at,
        last_used_at,
        revoked_at,
        created_at,
    })
}

pub struct SqliteAccessTokenRepository<'a> {
    conn: &'a Connection,
}

impl<'a> SqliteAccessTokenRepository<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    pub fn list(&self) -> Result<Vec<AccessTokenRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, token_prefix, expires_at, last_used_at, revoked_at, created_at
             FROM access_tokens
             ORDER BY created_at DESC, rowid DESC",
        )?;
        let rows = stmt.query_map([], map_access_token_row)?;
        rows.collect()
    }

    pub fn get_by_id(&self, id: &str) -> Result<Option<AccessTokenRecord>> {
        self.conn
            .query_row(
                "SELECT id, name, token_prefix, expires_at, last_used_at, revoked_at, created_at
                 FROM access_tokens
                 WHERE id = ?1",
                params![id],
                map_access_token_row,
            )
            .optional()
    }

    pub fn create(
        &self,
        id: &str,
        name: &str,
        token_prefix: &str,
        token_hash: &str,
        expires_at: Option<&str>,
        created_at: &str,
    ) -> Result<AccessTokenRecord> {
        self.conn.execute(
            "INSERT INTO access_tokens (id, name, token_prefix, token_hash, expires_at, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, name, token_prefix, token_hash, expires_at, created_at],
        )?;
        self.get_by_id(id)?
            .ok_or(rusqlite::Error::QueryReturnedNoRows)
    }

    pub fn find_by_hash(&self, token_hash: &str) -> Result<Option<AccessTokenAuthEntry>> {
        self.conn
            .query_row(
                "SELECT id, expires_at, last_used_at, revoked_at
                 FROM access_tokens
                 WHERE token_hash = ?1",
                params![token_hash],
                |row| {
                    Ok(AccessTokenAuthEntry {
                        id: row.get(0)?,
                        expires_at: row.get(1)?,
                        last_used_at: row.get(2)?,
                        revoked_at: row.get(3)?,
                    })
                },
            )
            .optional()
    }

    pub fn touch_last_used(&self, id: &str, timestamp: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE access_tokens SET last_used_at = ?2 WHERE id = ?1",
            params![id, timestamp],
        )?;
        Ok(())
    }

    pub fn revoke(&self, id: &str, timestamp: &str) -> Result<Option<AccessTokenRecord>> {
        let updated = self.conn.execute(
            "UPDATE access_tokens
             SET revoked_at = COALESCE(revoked_at, ?2)
             WHERE id = ?1",
            params![id, timestamp],
        )?;
        if updated == 0 {
            return Ok(None);
        }
        self.get_by_id(id)
    }

    pub fn delete(&self, id: &str) -> Result<bool> {
        let deleted = self
            .conn
            .execute("DELETE FROM access_tokens WHERE id = ?1", params![id])?;
        Ok(deleted > 0)
    }
}
