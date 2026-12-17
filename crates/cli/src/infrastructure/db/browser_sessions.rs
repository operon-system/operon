use rusqlite::{Connection, Result, params, params_from_iter, types::Value};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use utoipa::ToSchema;

/// Normalized session check state persisted per `(browser_id, domain)`.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BrowserSessionCheckRecord {
    pub browser_id: String,
    pub domain: String,
    pub status_code: u16,
    pub status: String,
    pub platform_code: String,
    pub checkpoint_id: Option<String>,
    pub account_hint: Option<String>,
    pub detail: Option<String>,
    pub checked_at: String,
}

/// Flattened `(browser x domain)` row for the Sessions table view.
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BrowserSessionRow {
    pub browser_id: String,
    pub browser_name: String,
    pub workspace_id: String,
    pub proxy: Option<String>,
    pub domain: String,
    pub status_code: u16,
    pub status: String,
    pub platform_code: String,
    pub checkpoint_id: Option<String>,
    pub account_hint: Option<String>,
    pub detail: Option<String>,
    pub checked_at: String,
}

#[derive(Debug, Clone)]
pub struct UpsertBrowserSessionCheck<'a> {
    pub browser_id: &'a str,
    pub domain: &'a str,
    pub status_code: u16,
    pub status: &'a str,
    pub platform_code: &'a str,
    pub checkpoint_id: Option<&'a str>,
    pub account_hint: Option<&'a str>,
    pub detail: Option<&'a str>,
    pub checked_at: &'a str,
}

#[derive(Debug, Clone, Default)]
pub struct SessionCheckQuery<'a> {
    pub workspace_id: Option<&'a str>,
    pub domain: Option<&'a str>,
    pub status_code: Option<u16>,
    pub platform_code: Option<&'a str>,
    pub search: Option<&'a str>,
}

pub struct SqliteBrowserSessionRepository<'a> {
    conn: &'a Connection,
}

impl<'a> SqliteBrowserSessionRepository<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    pub fn upsert_session_check(&self, input: &UpsertBrowserSessionCheck<'_>) -> Result<()> {
        self.conn.execute(
            "INSERT INTO browser_session_checks (
                browser_id, domain, status_code, status, platform_code,
                checkpoint_id, account_hint, detail, checked_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
            ON CONFLICT(browser_id, domain) DO UPDATE SET
                status_code = excluded.status_code,
                status = excluded.status,
                platform_code = excluded.platform_code,
                checkpoint_id = excluded.checkpoint_id,
                account_hint = COALESCE(excluded.account_hint, browser_session_checks.account_hint),
                detail = excluded.detail,
                checked_at = excluded.checked_at",
            params![
                input.browser_id,
                input.domain,
                input.status_code,
                input.status,
                input.platform_code,
                input.checkpoint_id,
                input.account_hint,
                input.detail,
                input.checked_at,
            ],
        )?;
        Ok(())
    }

    pub fn list_for_browser(&self, browser_id: &str) -> Result<Vec<BrowserSessionCheckRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT browser_id, domain, status_code, status, platform_code,
                    checkpoint_id, account_hint, detail, checked_at
             FROM browser_session_checks
             WHERE browser_id = ?1
             ORDER BY domain ASC",
        )?;
        let rows = stmt.query_map(params![browser_id], map_session_check_record)?;
        rows.collect()
    }

    pub fn list_for_workspace_map(
        &self,
        workspace_id: Option<&str>,
    ) -> Result<HashMap<String, Vec<BrowserSessionCheckRecord>>> {
        let mut map: HashMap<String, Vec<BrowserSessionCheckRecord>> = HashMap::new();
        let sql = if workspace_id.is_some() {
            "SELECT c.browser_id, c.domain, c.status_code, c.status, c.platform_code,
                    c.checkpoint_id, c.account_hint, c.detail, c.checked_at
             FROM browser_session_checks c
             JOIN browsers b ON b.id = c.browser_id
             WHERE b.deleted_at IS NULL AND b.workspace_id = ?1
             ORDER BY c.browser_id ASC, c.domain ASC"
        } else {
            "SELECT c.browser_id, c.domain, c.status_code, c.status, c.platform_code,
                    c.checkpoint_id, c.account_hint, c.detail, c.checked_at
             FROM browser_session_checks c
             JOIN browsers b ON b.id = c.browser_id
             WHERE b.deleted_at IS NULL
             ORDER BY c.browser_id ASC, c.domain ASC"
        };

        let mut stmt = self.conn.prepare(sql)?;
        let iter = if let Some(ws) = workspace_id {
            stmt.query_map(params![ws], map_session_check_record)?
        } else {
            stmt.query_map([], map_session_check_record)?
        };
        for item in iter.flatten() {
            map.entry(item.browser_id.clone()).or_default().push(item);
        }
        Ok(map)
    }

    pub fn query_session_rows(
        &self,
        query: &SessionCheckQuery<'_>,
    ) -> Result<Vec<BrowserSessionRow>> {
        let mut sql = String::from(
            "SELECT c.browser_id, b.name, b.workspace_id, b.proxy,
                    c.domain, c.status_code, c.status, c.platform_code,
                    c.checkpoint_id, c.account_hint, c.detail, c.checked_at
             FROM browser_session_checks c
             JOIN browsers b ON b.id = c.browser_id
             WHERE b.deleted_at IS NULL",
        );
        let mut params_vec: Vec<Value> = Vec::new();

        if let Some(ws) = query.workspace_id.map(str::trim).filter(|s| !s.is_empty()) {
            sql.push_str(" AND b.workspace_id = ?");
            params_vec.push(Value::Text(ws.to_string()));
        }
        if let Some(domain) = query.domain.map(str::trim).filter(|s| !s.is_empty()) {
            sql.push_str(" AND LOWER(c.domain) = LOWER(?)");
            params_vec.push(Value::Text(domain.to_string()));
        }
        if let Some(code) = query.status_code {
            sql.push_str(" AND c.status_code = ?");
            params_vec.push(Value::Integer(i64::from(code)));
        }
        if let Some(platform_code) = query.platform_code.map(str::trim).filter(|s| !s.is_empty()) {
            sql.push_str(" AND UPPER(c.platform_code) = UPPER(?)");
            params_vec.push(Value::Text(platform_code.to_string()));
        }
        if let Some(search) = query.search.map(str::trim).filter(|s| !s.is_empty()) {
            let pattern = format!("%{}%", search.to_lowercase());
            sql.push_str(
                " AND (LOWER(b.name) LIKE ? OR LOWER(c.domain) LIKE ? OR LOWER(COALESCE(c.account_hint, '')) LIKE ? OR LOWER(c.platform_code) LIKE ?)",
            );
            for _ in 0..4 {
                params_vec.push(Value::Text(pattern.clone()));
            }
        }

        sql.push_str(" ORDER BY c.checked_at DESC, b.name ASC, c.domain ASC");

        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(params_vec), |row| {
            Ok(BrowserSessionRow {
                browser_id: row.get(0)?,
                browser_name: row.get(1)?,
                workspace_id: row.get(2)?,
                proxy: row.get(3)?,
                domain: row.get(4)?,
                status_code: row.get::<_, i64>(5)?.clamp(0, u16::MAX as i64) as u16,
                status: row.get(6)?,
                platform_code: row.get(7)?,
                checkpoint_id: row.get(8)?,
                account_hint: row.get(9)?,
                detail: row.get(10)?,
                checked_at: row.get(11)?,
            })
        })?;
        rows.collect()
    }
}

fn map_session_check_record(row: &rusqlite::Row<'_>) -> Result<BrowserSessionCheckRecord> {
    Ok(BrowserSessionCheckRecord {
        browser_id: row.get(0)?,
        domain: row.get(1)?,
        status_code: row.get::<_, i64>(2)?.clamp(0, u16::MAX as i64) as u16,
        status: row.get(3)?,
        platform_code: row.get(4)?,
        checkpoint_id: row.get(5)?,
        account_hint: row.get(6)?,
        detail: row.get(7)?,
        checked_at: row.get(8)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::db::{CreateBrowserRecord, OperonDb};

    #[test]
    fn upsert_and_query_session_checks() {
        let db = OperonDb::new_in_memory().unwrap();
        db.browsers()
            .create_browser_record(&CreateBrowserRecord {
                id: "prf_1",
                workspace_id: "ws_1",
                name: "FB Account 1",
                ..Default::default()
            })
            .unwrap();

        let repo = db.browser_sessions();
        repo.upsert_session_check(&UpsertBrowserSessionCheck {
            browser_id: "prf_1",
            domain: "facebook.com",
            status_code: 403,
            status: "checkpoint",
            platform_code: "FB_CP_956",
            checkpoint_id: Some("828281030927956"),
            account_hint: Some("100084123456"),
            detail: Some("Checkpoint 956 (Security Lock)"),
            checked_at: "2026-12-16T14:20:00Z",
        })
        .unwrap();

        // Updating without account_hint preserves existing account_hint via COALESCE.
        repo.upsert_session_check(&UpsertBrowserSessionCheck {
            browser_id: "prf_1",
            domain: "facebook.com",
            status_code: 200,
            status: "live",
            platform_code: "FB_LIVE",
            checkpoint_id: None,
            account_hint: None,
            detail: Some("Session active"),
            checked_at: "2026-12-16T14:25:00Z",
        })
        .unwrap();

        let items = repo.list_for_browser("prf_1").unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].status_code, 200);
        assert_eq!(items[0].platform_code, "FB_LIVE");
        assert_eq!(items[0].account_hint.as_deref(), Some("100084123456"));

        let map = repo.list_for_workspace_map(Some("ws_1")).unwrap();
        assert_eq!(map.get("prf_1").map(Vec::len), Some(1));

        let rows = repo
            .query_session_rows(&SessionCheckQuery {
                workspace_id: Some("ws_1"),
                domain: Some("facebook.com"),
                status_code: Some(200),
                platform_code: Some("FB_LIVE"),
                search: Some("100084"),
            })
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].browser_name, "FB Account 1");
    }
}
