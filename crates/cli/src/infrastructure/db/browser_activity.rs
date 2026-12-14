use super::browsers::SqliteBrowserRepository;
use rusqlite::{Result, params};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

pub const MAX_BROWSER_ACTIVITY_LOGS_PER_PROFILE: usize = 50;

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BrowserActivityLog {
    pub id: i64,
    pub browser_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub browser_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    pub event_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tab_count: Option<usize>,
    pub created_at: String,
}

fn map_profile_activity_row(row: &rusqlite::Row<'_>) -> Result<BrowserActivityLog> {
    Ok(BrowserActivityLog {
        id: row.get(0)?,
        browser_id: row.get(1)?,
        browser_name: None,
        workspace_id: None,
        event_type: row.get(2)?,
        title: row.get(3)?,
        url: row.get(4)?,
        detail: row.get(5)?,
        tab_count: row.get::<_, Option<i64>>(6)?.map(|n| n.max(0) as usize),
        created_at: row.get(7)?,
    })
}

impl<'a> SqliteBrowserRepository<'a> {
    pub fn append_browser_activity(
        &self,
        browser_id: &str,
        event_type: &str,
        title: Option<&str>,
        url: Option<&str>,
        detail: Option<&str>,
        tab_count: Option<usize>,
    ) -> Result<()> {
        let exists: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM browsers WHERE id = ?1)",
                params![browser_id],
                |row| row.get(0),
            )
            .unwrap_or(false);
        if !exists {
            return Ok(());
        }
        self.conn.execute(
            "INSERT INTO browser_activity_logs (browser_id, event_type, title, url, detail, tab_count) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                browser_id,
                event_type,
                title.map(str::trim).filter(|s| !s.is_empty()),
                url.map(str::trim).filter(|s| !s.is_empty()),
                detail.map(str::trim).filter(|s| !s.is_empty()),
                tab_count.map(|n| n as i64)
            ],
        )?;
        self.conn.execute(
            "DELETE FROM browser_activity_logs WHERE browser_id = ?1 AND id NOT IN (SELECT id FROM browser_activity_logs WHERE browser_id = ?1 ORDER BY id DESC LIMIT ?2)",
            params![browser_id, MAX_BROWSER_ACTIVITY_LOGS_PER_PROFILE as i64],
        )?;
        Ok(())
    }

    pub fn record_live_page_activity(
        &self,
        browser_id: &str,
        url: Option<&str>,
        title: Option<&str>,
        tab_count: Option<usize>,
    ) -> Result<()> {
        let clean_url = url.map(str::trim).filter(|s| !s.is_empty());
        let clean_title = title.map(str::trim).filter(|s| !s.is_empty());
        if clean_url.is_none() && clean_title.is_none() {
            return Ok(());
        }
        // Skip noisy blank new-tab snapshots unless we also have an active http(s) URL
        if let Some(u) = clean_url
            && (u == "about:blank"
                || u.starts_with("chrome://newtab")
                || u.starts_with("edge://newtab"))
        {
            return Ok(());
        }

        let latest: Option<(i64, Option<String>, Option<String>)> = self
            .conn
            .query_row(
                "SELECT id, url, title FROM browser_activity_logs WHERE browser_id = ?1 AND event_type = 'page_visit' ORDER BY id DESC LIMIT 1",
                params![browser_id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .ok();

        if let Some((last_id, last_url, last_title)) = latest {
            let same_url = last_url.as_deref() == clean_url;
            let same_title = last_title.as_deref() == clean_title;
            if same_url && (same_title || clean_title.is_none()) {
                self.conn.execute(
                    "UPDATE browser_activity_logs SET tab_count = COALESCE(?1, tab_count), created_at = CURRENT_TIMESTAMP WHERE id = ?2",
                    params![tab_count.map(|n| n as i64), last_id],
                )?;
                return Ok(());
            }
            if same_url && last_title.is_none() && clean_title.is_some() {
                self.conn.execute(
                    "UPDATE browser_activity_logs SET title = ?1, tab_count = COALESCE(?2, tab_count), created_at = CURRENT_TIMESTAMP WHERE id = ?3",
                    params![clean_title, tab_count.map(|n| n as i64), last_id],
                )?;
                return Ok(());
            }
        }

        self.append_browser_activity(
            browser_id,
            "page_visit",
            clean_title,
            clean_url,
            None,
            tab_count,
        )
    }

    pub fn list_browser_activity(
        &self,
        browser_id: &str,
        limit: usize,
    ) -> Result<Vec<BrowserActivityLog>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, browser_id, event_type, title, url, detail, tab_count, created_at FROM browser_activity_logs WHERE browser_id = ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(
            params![
                browser_id,
                limit.clamp(1, MAX_BROWSER_ACTIVITY_LOGS_PER_PROFILE) as i64
            ],
            map_profile_activity_row,
        )?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        Ok(items)
    }

    pub fn clear_browser_activity(&self, browser_id: &str) -> Result<usize> {
        self.conn.execute(
            "DELETE FROM browser_activity_logs WHERE browser_id = ?1",
            params![browser_id],
        )
    }

    pub fn list_workspace_browser_activity(
        &self,
        workspace_id: Option<&str>,
        browser_id: Option<&str>,
        event_type: Option<&str>,
        limit: usize,
    ) -> Result<Vec<BrowserActivityLog>> {
        let clamped_limit = limit.clamp(1, 2000) as i64;
        let mut stmt = self.conn.prepare(
            r#"
            SELECT a.id, a.browser_id, b.name, b.workspace_id, a.event_type, a.title, a.url, a.detail, a.tab_count, a.created_at
            FROM browser_activity_logs a
            INNER JOIN browsers b ON b.id = a.browser_id
            WHERE b.deleted_at IS NULL
              AND (?1 IS NULL OR b.workspace_id = ?1)
              AND (?2 IS NULL OR a.browser_id = ?2)
              AND (?3 IS NULL OR a.event_type = ?3)
            ORDER BY a.id DESC
            LIMIT ?4
            "#,
        )?;
        let rows = stmt.query_map(
            params![
                workspace_id.map(str::trim).filter(|s| !s.is_empty()),
                browser_id.map(str::trim).filter(|s| !s.is_empty()),
                event_type.map(str::trim).filter(|s| !s.is_empty()),
                clamped_limit
            ],
            |row| {
                Ok(BrowserActivityLog {
                    id: row.get(0)?,
                    browser_id: row.get(1)?,
                    browser_name: row.get(2)?,
                    workspace_id: row.get(3)?,
                    event_type: row.get(4)?,
                    title: row.get(5)?,
                    url: row.get(6)?,
                    detail: row.get(7)?,
                    tab_count: row.get::<_, Option<i64>>(8)?.map(|n| n.max(0) as usize),
                    created_at: row.get(9)?,
                })
            },
        )?;
        let mut items = Vec::new();
        for row in rows {
            items.push(row?);
        }
        Ok(items)
    }

    pub fn delete_browser_activity_logs(&self, ids: &[i64]) -> Result<usize> {
        let valid_ids: Vec<i64> = ids.iter().copied().filter(|&id| id > 0).collect();
        if valid_ids.is_empty() {
            return Ok(0);
        }
        let placeholders: Vec<String> = (1..=valid_ids.len()).map(|i| format!("?{i}")).collect();
        let sql = format!(
            "DELETE FROM browser_activity_logs WHERE id IN ({})",
            placeholders.join(", ")
        );
        self.conn
            .execute(&sql, rusqlite::params_from_iter(valid_ids))
    }

    pub fn clear_workspace_browser_activity(&self, workspace_id: Option<&str>) -> Result<usize> {
        match workspace_id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(ws_id) => self.conn.execute(
                "DELETE FROM browser_activity_logs WHERE browser_id IN (SELECT id FROM browsers WHERE workspace_id = ?1)",
                params![ws_id],
            ),
            None => self.conn.execute("DELETE FROM browser_activity_logs", []),
        }
    }

    pub fn get_latest_browser_activities(
        &self,
    ) -> Result<std::collections::HashMap<String, BrowserActivityLog>> {
        self.get_latest_browser_activities_for_workspace(None)
    }

    pub fn get_latest_browser_activities_for_workspace(
        &self,
        workspace_id: Option<&str>,
    ) -> Result<std::collections::HashMap<String, BrowserActivityLog>> {
        let ws = workspace_id.map(str::trim).filter(|s| !s.is_empty());
        let mut map = std::collections::HashMap::new();
        if let Some(ws_id) = ws {
            let mut stmt = self.conn.prepare(
                r#"
                SELECT l.id, l.browser_id, l.event_type, l.title, l.url, l.detail, l.tab_count, l.created_at
                FROM browser_activity_logs l
                INNER JOIN (
                    SELECT a.browser_id,
                           COALESCE(
                               MAX(CASE WHEN a.event_type = 'page_visit' THEN a.id END),
                               MAX(a.id)
                           ) AS target_id
                    FROM browser_activity_logs a
                    INNER JOIN browsers b ON b.id = a.browser_id
                    WHERE b.workspace_id = ?1 AND b.deleted_at IS NULL
                    GROUP BY a.browser_id
                ) latest ON latest.target_id = l.id
                "#,
            )?;
            let rows = stmt.query_map(params![ws_id], map_profile_activity_row)?;
            for row in rows {
                let item = row?;
                map.insert(item.browser_id.clone(), item);
            }
            return Ok(map);
        }

        let mut stmt = self.conn.prepare(
            r#"
            SELECT l.id, l.browser_id, l.event_type, l.title, l.url, l.detail, l.tab_count, l.created_at
            FROM browser_activity_logs l
            INNER JOIN (
                SELECT browser_id,
                       COALESCE(
                           MAX(CASE WHEN event_type = 'page_visit' THEN id END),
                           MAX(id)
                       ) AS target_id
                FROM browser_activity_logs
                GROUP BY browser_id
            ) latest ON latest.target_id = l.id
            "#,
        )?;
        let rows = stmt.query_map([], map_profile_activity_row)?;
        for row in rows {
            let item = row?;
            map.insert(item.browser_id.clone(), item);
        }
        Ok(map)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::db::{CreateBrowserRecord, OperonDb};

    #[test]
    fn test_browser_activity_logs_dedup_and_clear() {
        let db = OperonDb::new_in_memory().unwrap();
        let conn = db.raw_conn();
        let repo = SqliteBrowserRepository::new(conn);

        repo.create_browser("b_act_1", "Activity Profile", None, None, None, None)
            .unwrap();

        repo.append_browser_activity(
            "b_act_1",
            "session_start",
            Some("Session started"),
            None,
            Some("PID 123 · :9222"),
            None,
        )
        .unwrap();
        repo.record_live_page_activity(
            "b_act_1",
            Some("https://www.google.com/"),
            Some("Google"),
            Some(1),
        )
        .unwrap();
        // Polling the same URL + title deduplicates into 1 page_visit row
        repo.record_live_page_activity(
            "b_act_1",
            Some("https://www.google.com/"),
            Some("Google"),
            Some(2),
        )
        .unwrap();
        // New tab URL creates a fresh log entry
        repo.record_live_page_activity(
            "b_act_1",
            Some("https://example.org/"),
            Some("Example"),
            Some(2),
        )
        .unwrap();

        let logs = repo.list_browser_activity("b_act_1", 50).unwrap();
        assert_eq!(logs.len(), 3);
        assert_eq!(logs[0].url.as_deref(), Some("https://example.org/"));
        assert_eq!(logs[1].tab_count, Some(2));
        assert_eq!(logs[2].event_type, "session_start");

        let latest_map = repo.get_latest_browser_activities().unwrap();
        assert_eq!(
            latest_map.get("b_act_1").and_then(|l| l.url.as_deref()),
            Some("https://example.org/")
        );

        assert_eq!(repo.clear_browser_activity("b_act_1").unwrap(), 3);
        assert!(
            repo.list_browser_activity("b_act_1", 50)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn test_browser_activity_caps_at_50_entries_per_profile() {
        let db = OperonDb::new_in_memory().unwrap();
        let conn = db.raw_conn();
        let repo = SqliteBrowserRepository::new(conn);

        repo.create_browser("b_act_cap", "Activity Cap Profile", None, None, None, None)
            .unwrap();

        for i in 0..55 {
            repo.append_browser_activity(
                "b_act_cap",
                "page_visit",
                Some(&format!("Page {i}")),
                Some(&format!("https://example.com/{i}")),
                None,
                Some(1),
            )
            .unwrap();
        }

        let logs = repo.list_browser_activity("b_act_cap", 100).unwrap();
        assert_eq!(logs.len(), MAX_BROWSER_ACTIVITY_LOGS_PER_PROFILE);
        assert_eq!(logs[0].url.as_deref(), Some("https://example.com/54"));
        assert_eq!(logs[49].url.as_deref(), Some("https://example.com/5"));
    }

    #[test]
    fn test_workspace_browser_activity_list_and_cleanup() {
        let db = OperonDb::new_in_memory().unwrap();
        let conn = db.raw_conn();
        let repo = SqliteBrowserRepository::new(conn);

        repo.create_browser_record(&CreateBrowserRecord {
            id: "b_ws_a1",
            workspace_id: "ws-a",
            name: "Alpha Profile",
            ..Default::default()
        })
        .unwrap();
        repo.create_browser_record(&CreateBrowserRecord {
            id: "b_ws_b1",
            workspace_id: "ws-b",
            name: "Beta Profile",
            ..Default::default()
        })
        .unwrap();

        repo.append_browser_activity(
            "b_ws_a1",
            "page_visit",
            Some("Home"),
            Some("https://a.example.com"),
            None,
            Some(2),
        )
        .unwrap();
        repo.append_browser_activity("b_ws_a1", "session_start", None, None, None, None)
            .unwrap();
        repo.append_browser_activity(
            "b_ws_b1",
            "page_visit",
            Some("Other"),
            Some("https://b.example.com"),
            None,
            Some(1),
        )
        .unwrap();

        let ws_a = repo
            .list_workspace_browser_activity(Some("ws-a"), None, None, 100)
            .unwrap();
        assert_eq!(ws_a.len(), 2);
        assert_eq!(ws_a[0].browser_name.as_deref(), Some("Alpha Profile"));
        assert_eq!(ws_a[0].workspace_id.as_deref(), Some("ws-a"));

        let visits_only = repo
            .list_workspace_browser_activity(Some("ws-a"), None, Some("page_visit"), 100)
            .unwrap();
        assert_eq!(visits_only.len(), 1);
        let visit_id = visits_only[0].id;

        let deleted_one = repo.delete_browser_activity_logs(&[visit_id]).unwrap();
        assert_eq!(deleted_one, 1);

        let ws_a_after_one = repo
            .list_workspace_browser_activity(Some("ws-a"), None, None, 100)
            .unwrap();
        assert_eq!(ws_a_after_one.len(), 1);

        let cleared_ws_a = repo.clear_workspace_browser_activity(Some("ws-a")).unwrap();
        assert_eq!(cleared_ws_a, 1);

        let ws_b_remaining = repo
            .list_workspace_browser_activity(Some("ws-b"), None, None, 100)
            .unwrap();
        assert_eq!(ws_b_remaining.len(), 1);
    }
}
