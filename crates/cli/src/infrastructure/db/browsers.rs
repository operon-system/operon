use rusqlite::{Connection, Result, params};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

pub const MAX_BROWSER_ACTIVITY_LOGS_PER_PROFILE: usize = 50;

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct FingerprintConfig {
    #[serde(default)]
    pub seed: Option<u32>,
    #[serde(default)]
    pub os_platform: Option<String>,
    #[serde(default)]
    pub os_version: Option<String>,
    #[serde(default)]
    pub hardware_concurrency: Option<u32>,
    #[serde(default)]
    pub device_memory_gb: Option<u32>,
    #[serde(default)]
    pub screen_width: Option<u32>,
    #[serde(default)]
    pub screen_height: Option<u32>,
    #[serde(default)]
    pub device_pixel_ratio: Option<f32>,
    #[serde(default)]
    pub webrtc_mode: Option<String>,
    #[serde(default)]
    pub noise_level: Option<String>,
    #[serde(default)]
    pub lang: Option<String>,
    #[serde(default)]
    pub accept_lang: Option<String>,
    #[serde(default)]
    pub brand: Option<String>,
    #[serde(default)]
    pub brand_version: Option<String>,
    #[serde(default)]
    pub disable_spoofing: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<std::collections::BTreeMap<String, serde_json::Value>>)]
    pub custom_params: Option<std::collections::BTreeMap<String, serde_json::Value>>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone)]
pub struct Browser {
    pub id: String,
    pub workspace_id: String,
    pub name: String,
    pub group_name: Option<String>,
    pub tags: Vec<String>,
    pub user_agent: Option<String>,
    pub timezone: Option<String>,
    pub proxy: Option<String>,
    pub proxy_id: Option<String>,
    pub extensions: Option<Vec<String>>,
    pub fingerprint_config: FingerprintConfig,
    pub startup_flags: Vec<String>,
    pub startup_urls: Vec<String>,
    pub runtime_version: Option<String>,
    pub deleted_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Default, Clone)]
pub struct BrowserListQuery<'a> {
    pub workspace_id: Option<&'a str>,
    pub search: Option<&'a str>,
    pub has_proxy: Option<bool>,
    pub group: Option<&'a str>,
    pub platform: Option<&'a str>,
    pub source: Option<&'a str>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
}

#[derive(Debug, Clone, Default)]
pub struct CreateBrowserRecord<'a> {
    pub id: &'a str,
    pub workspace_id: &'a str,
    pub name: &'a str,
    pub group_name: Option<&'a str>,
    pub tags: Option<&'a [String]>,
    pub user_agent: Option<&'a str>,
    pub timezone: Option<&'a str>,
    pub proxy: Option<&'a str>,
    pub proxy_id: Option<&'a str>,
    pub extensions: Option<&'a [String]>,
    pub fingerprint_config: Option<&'a FingerprintConfig>,
    pub startup_flags: Option<&'a [String]>,
    pub startup_urls: Option<&'a [String]>,
    pub runtime_version: Option<&'a str>,
}

#[derive(Debug, Clone, Default)]
pub struct PatchBrowserRecord<'a> {
    pub name: Option<&'a str>,
    pub group_name: Option<Option<&'a str>>,
    pub tags: Option<&'a [String]>,
    pub user_agent: Option<Option<&'a str>>,
    pub timezone: Option<Option<&'a str>>,
    pub proxy: Option<Option<&'a str>>,
    pub proxy_id: Option<Option<&'a str>>,
    pub extensions: Option<&'a [String]>,
    pub fingerprint_config: Option<&'a FingerprintConfig>,
    pub startup_flags: Option<&'a [String]>,
    pub startup_urls: Option<&'a [String]>,
    pub runtime_version: Option<Option<&'a str>>,
}

fn parse_extensions(raw: Option<String>) -> Vec<String> {
    match raw {
        Some(s) if !s.trim().is_empty() => serde_json::from_str(&s).unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn parse_string_vec(raw: Option<String>) -> Vec<String> {
    match raw {
        Some(s) if !s.trim().is_empty() => serde_json::from_str(&s).unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn parse_fingerprint(raw: Option<String>) -> FingerprintConfig {
    match raw {
        Some(s) if !s.trim().is_empty() => serde_json::from_str(&s).unwrap_or_default(),
        _ => FingerprintConfig::default(),
    }
}

fn map_browser_row(row: &rusqlite::Row<'_>) -> Result<Browser> {
    let tags_raw: Option<String> = row.get(4)?;
    let exts_raw: Option<String> = row.get(9)?;
    let fp_raw: Option<String> = row.get(10)?;
    let flags_raw: Option<String> = row.get(11)?;
    let urls_raw: Option<String> = row.get(12)?;

    Ok(Browser {
        id: row.get(0)?,
        workspace_id: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
        name: row.get(2)?,
        group_name: row.get(3)?,
        tags: parse_string_vec(tags_raw),
        user_agent: row.get(5)?,
        timezone: row.get(6)?,
        proxy: row.get(7)?,
        proxy_id: row.get(8)?,
        extensions: Some(parse_extensions(exts_raw)),
        fingerprint_config: parse_fingerprint(fp_raw),
        startup_flags: parse_string_vec(flags_raw),
        startup_urls: parse_string_vec(urls_raw),
        runtime_version: row.get(13)?,
        deleted_at: row.get(14)?,
        created_at: row.get(15)?,
        updated_at: row.get(16)?,
    })
}

const BROWSER_SELECT_COLS: &str = "id, workspace_id, name, group_name, tags, user_agent, timezone, proxy, proxy_id, extensions, fingerprint_config, startup_flags, startup_urls, runtime_version, deleted_at, created_at, updated_at";

pub struct SqliteBrowserRepository<'a> {
    pub conn: &'a Connection,
}

impl<'a> SqliteBrowserRepository<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    pub fn create_browser_record(&self, input: &CreateBrowserRecord<'_>) -> Result<()> {
        let workspace_id = if input.workspace_id.trim().is_empty() {
            super::workspaces::resolve_fallback_workspace_id(self.conn)?
        } else {
            input.workspace_id.trim().to_string()
        };
        let group_name = input.group_name.unwrap_or("default");
        let tags_json = input
            .tags
            .map(|t| serde_json::to_string(t).unwrap_or_else(|_| "[]".to_string()))
            .unwrap_or_else(|| "[]".to_string());
        let exts_json = input
            .extensions
            .map(|e| serde_json::to_string(e).unwrap_or_else(|_| "[]".to_string()))
            .unwrap_or_else(|| "[]".to_string());
        let fp_json = input
            .fingerprint_config
            .map(|fp| serde_json::to_string(fp).unwrap_or_else(|_| "{}".to_string()))
            .unwrap_or_else(|| "{}".to_string());
        let flags_json = input
            .startup_flags
            .map(|f| serde_json::to_string(f).unwrap_or_else(|_| "[]".to_string()))
            .unwrap_or_else(|| "[]".to_string());
        let urls_json = input
            .startup_urls
            .map(|u| serde_json::to_string(u).unwrap_or_else(|_| "[]".to_string()))
            .unwrap_or_else(|| "[]".to_string());

        self.conn.execute(
            "INSERT INTO browsers (id, workspace_id, name, group_name, tags, user_agent, timezone, proxy, proxy_id, extensions, fingerprint_config, startup_flags, startup_urls, runtime_version) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                input.id,
                workspace_id,
                input.name,
                group_name,
                tags_json,
                input.user_agent,
                input.timezone,
                input.proxy,
                input.proxy_id,
                exts_json,
                fp_json,
                flags_json,
                urls_json,
                input.runtime_version
            ],
        )?;
        Ok(())
    }

    pub fn create_browser(
        &self,
        id: &str,
        name: &str,
        user_agent: Option<&str>,
        timezone: Option<&str>,
        proxy: Option<&str>,
        extensions: Option<&[String]>,
    ) -> Result<()> {
        let workspace_id = super::workspaces::resolve_fallback_workspace_id(self.conn)?;
        self.create_browser_record(&CreateBrowserRecord {
            id,
            workspace_id: &workspace_id,
            name,
            user_agent,
            timezone,
            proxy,
            extensions,
            ..Default::default()
        })
    }

    pub fn list_browsers(
        &self,
        workspace_id: Option<&str>,
        limit: Option<usize>,
        offset: Option<usize>,
        search: Option<&str>,
    ) -> Result<Vec<Browser>> {
        self.list_browsers_query(&BrowserListQuery {
            workspace_id,
            search,
            limit,
            offset,
            ..Default::default()
        })
    }

    pub fn list_browsers_query(&self, query: &BrowserListQuery<'_>) -> Result<Vec<Browser>> {
        let mut clauses = vec!["deleted_at IS NULL".to_string()];
        let mut dyn_params: Vec<rusqlite::types::Value> = Vec::new();

        if let Some(tid) = query.workspace_id.map(str::trim).filter(|s| !s.is_empty()) {
            clauses.push("workspace_id = ?".to_string());
            dyn_params.push(rusqlite::types::Value::Text(tid.to_string()));
        }
        if let Some(s) = query.search.map(str::trim).filter(|s| !s.is_empty()) {
            let pat = format!("%{s}%");
            clauses.push(
                "(name LIKE ? OR id LIKE ? OR COALESCE(group_name, '') LIKE ? OR COALESCE(proxy, '') LIKE ?)"
                    .to_string(),
            );
            for _ in 0..4 {
                dyn_params.push(rusqlite::types::Value::Text(pat.clone()));
            }
        }
        if let Some(has_px) = query.has_proxy {
            if has_px {
                clauses.push(
                    "(COALESCE(TRIM(proxy), '') != '' OR COALESCE(TRIM(proxy_id), '') != '')"
                        .to_string(),
                );
            } else {
                clauses.push(
                    "(COALESCE(TRIM(proxy), '') = '' AND COALESCE(TRIM(proxy_id), '') = '')"
                        .to_string(),
                );
            }
        }
        if let Some(grp) = query.group.map(str::trim).filter(|s| !s.is_empty()) {
            clauses.push(
                "LOWER(COALESCE(NULLIF(TRIM(group_name), ''), 'default')) = LOWER(?)".to_string(),
            );
            dyn_params.push(rusqlite::types::Value::Text(grp.to_string()));
        }
        if let Some(plat) = query.platform.map(str::trim).filter(|s| !s.is_empty()) {
            clauses.push(
                "LOWER(COALESCE(NULLIF(TRIM(json_extract(fingerprint_config, '$.osPlatform')), ''), NULLIF(TRIM(json_extract(fingerprint_config, '$.os_platform')), ''), 'windows')) = LOWER(?)"
                    .to_string(),
            );
            dyn_params.push(rusqlite::types::Value::Text(plat.to_string()));
        }
        if let Some(src) = query.source.map(str::trim).filter(|s| !s.is_empty())
            && !src.eq_ignore_ascii_case("local")
        {
            return Ok(Vec::new());
        }

        let l = query.limit.map(|v| v as i64).unwrap_or(-1);
        let o = query.offset.unwrap_or(0) as i64;
        dyn_params.push(rusqlite::types::Value::Integer(l));
        dyn_params.push(rusqlite::types::Value::Integer(o));

        let sql = format!(
            "SELECT {BROWSER_SELECT_COLS} FROM browsers WHERE {} ORDER BY name ASC LIMIT ? OFFSET ?",
            clauses.join(" AND ")
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(dyn_params), map_browser_row)?;
        let mut browsers = Vec::new();
        for row in rows {
            browsers.push(row?);
        }
        Ok(browsers)
    }

    pub fn list_trashed_browsers(&self, workspace_id: Option<&str>) -> Result<Vec<Browser>> {
        let workspace_clean = workspace_id.map(str::trim).filter(|s| !s.is_empty());
        let mut browsers = Vec::new();
        if let Some(tid) = workspace_clean {
            let sql = format!(
                "SELECT {BROWSER_SELECT_COLS} FROM browsers WHERE deleted_at IS NOT NULL AND workspace_id = ?1 ORDER BY deleted_at DESC"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            for row in stmt.query_map(params![tid], map_browser_row)? {
                browsers.push(row?);
            }
        } else {
            let sql = format!(
                "SELECT {BROWSER_SELECT_COLS} FROM browsers WHERE deleted_at IS NOT NULL ORDER BY deleted_at DESC"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            for row in stmt.query_map([], map_browser_row)? {
                browsers.push(row?);
            }
        }
        Ok(browsers)
    }

    pub fn get_browsers(
        &self,
        limit: Option<usize>,
        offset: Option<usize>,
        search: Option<&str>,
    ) -> Result<Vec<Browser>> {
        self.list_browsers(None, limit, offset, search)
    }

    pub fn get_browser(&self, id: &str) -> Result<Option<Browser>> {
        let sql = format!(
            "SELECT {BROWSER_SELECT_COLS} FROM browsers WHERE id = ?1 AND deleted_at IS NULL"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let mut browser_iter = stmt.query_map(params![id], map_browser_row)?;

        if let Some(browser) = browser_iter.next() {
            Ok(Some(browser?))
        } else {
            Ok(None)
        }
    }

    pub fn get_browser_including_trashed(&self, id: &str) -> Result<Option<Browser>> {
        let sql = format!("SELECT {BROWSER_SELECT_COLS} FROM browsers WHERE id = ?1");
        let mut stmt = self.conn.prepare(&sql)?;
        let mut browser_iter = stmt.query_map(params![id], map_browser_row)?;

        if let Some(browser) = browser_iter.next() {
            Ok(Some(browser?))
        } else {
            Ok(None)
        }
    }

    pub fn patch_browser(&self, id: &str, patch: &PatchBrowserRecord<'_>) -> Result<usize> {
        let Some(existing) = self.get_browser(id)? else {
            return Ok(0);
        };

        let next_name = patch.name.unwrap_or(&existing.name);
        let next_group = match patch.group_name {
            Some(v) => v,
            None => existing.group_name.as_deref(),
        };
        let next_tags_json = match patch.tags {
            Some(t) => serde_json::to_string(t).unwrap_or_else(|_| "[]".to_string()),
            None => serde_json::to_string(&existing.tags).unwrap_or_else(|_| "[]".to_string()),
        };
        let next_ua = match patch.user_agent {
            Some(v) => v,
            None => existing.user_agent.as_deref(),
        };
        let next_tz = match patch.timezone {
            Some(v) => v,
            None => existing.timezone.as_deref(),
        };
        let next_proxy = match patch.proxy {
            Some(v) => v,
            None => existing.proxy.as_deref(),
        };
        let next_proxy_id = match patch.proxy_id {
            Some(v) => v,
            None => existing.proxy_id.as_deref(),
        };
        let next_exts_json = match patch.extensions {
            Some(e) => serde_json::to_string(e).unwrap_or_else(|_| "[]".to_string()),
            None => existing
                .extensions
                .as_ref()
                .map(|e| serde_json::to_string(e).unwrap_or_else(|_| "[]".to_string()))
                .unwrap_or_else(|| "[]".to_string()),
        };
        let next_fp_json = match patch.fingerprint_config {
            Some(fp) => serde_json::to_string(fp).unwrap_or_else(|_| "{}".to_string()),
            None => serde_json::to_string(&existing.fingerprint_config)
                .unwrap_or_else(|_| "{}".to_string()),
        };
        let next_flags_json = match patch.startup_flags {
            Some(f) => serde_json::to_string(f).unwrap_or_else(|_| "[]".to_string()),
            None => {
                serde_json::to_string(&existing.startup_flags).unwrap_or_else(|_| "[]".to_string())
            }
        };
        let next_urls_json = match patch.startup_urls {
            Some(u) => serde_json::to_string(u).unwrap_or_else(|_| "[]".to_string()),
            None => {
                serde_json::to_string(&existing.startup_urls).unwrap_or_else(|_| "[]".to_string())
            }
        };
        let next_runtime_ver = match patch.runtime_version {
            Some(v) => v,
            None => existing.runtime_version.as_deref(),
        };

        let affected = self.conn.execute(
            "UPDATE browsers SET name = ?1, group_name = ?2, tags = ?3, user_agent = ?4, timezone = ?5, proxy = ?6, proxy_id = ?7, extensions = ?8, fingerprint_config = ?9, startup_flags = ?10, startup_urls = ?11, runtime_version = ?12, updated_at = CURRENT_TIMESTAMP WHERE id = ?13",
            params![
                next_name,
                next_group,
                next_tags_json,
                next_ua,
                next_tz,
                next_proxy,
                next_proxy_id,
                next_exts_json,
                next_fp_json,
                next_flags_json,
                next_urls_json,
                next_runtime_ver,
                id
            ],
        )?;
        Ok(affected)
    }

    pub fn update_browser(
        &self,
        id: &str,
        name: &str,
        user_agent: Option<&str>,
        timezone: Option<&str>,
        proxy: Option<&str>,
        extensions: Option<&[String]>,
    ) -> Result<()> {
        if let Some(exts) = extensions {
            let exts_json = serde_json::to_string(exts).unwrap_or_else(|_| "[]".to_string());
            self.conn.execute(
                "UPDATE browsers SET name = ?1, user_agent = ?2, timezone = ?3, proxy = ?4, extensions = ?5, updated_at = CURRENT_TIMESTAMP WHERE id = ?6",
                params![name, user_agent, timezone, proxy, exts_json, id],
            )?;
        } else {
            self.conn.execute(
                "UPDATE browsers SET name = ?1, user_agent = ?2, timezone = ?3, proxy = ?4, updated_at = CURRENT_TIMESTAMP WHERE id = ?5",
                params![name, user_agent, timezone, proxy, id],
            )?;
        }
        Ok(())
    }

    pub fn move_browser_workspace(&self, id: &str, target_workspace_id: &str) -> Result<usize> {
        let tid = target_workspace_id.trim();
        self.conn.execute(
            "UPDATE browsers
             SET workspace_id = ?1,
                 proxy_id = CASE WHEN workspace_id != ?1 THEN NULL ELSE proxy_id END,
                 updated_at = CURRENT_TIMESTAMP
             WHERE id = ?2",
            params![tid, id],
        )
    }

    pub fn soft_delete_browser(&self, id: &str) -> Result<usize> {
        self.conn.execute(
            "UPDATE browsers SET deleted_at = CURRENT_TIMESTAMP, updated_at = CURRENT_TIMESTAMP WHERE id = ?1 AND deleted_at IS NULL",
            params![id],
        )
    }

    pub fn restore_browser(&self, id: &str) -> Result<usize> {
        self.conn.execute(
            "UPDATE browsers SET deleted_at = NULL, updated_at = CURRENT_TIMESTAMP WHERE id = ?1 AND deleted_at IS NOT NULL",
            params![id],
        )
    }

    pub fn delete_browser_checked(&self, id: &str) -> Result<usize> {
        self.conn
            .execute("DELETE FROM browsers WHERE id = ?1", params![id])
    }

    pub fn delete_browser(&self, id: &str) -> Result<()> {
        self.delete_browser_checked(id)?;
        Ok(())
    }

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
            |row| {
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
            },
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
        let rows = stmt.query_map([], |row| {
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
        })?;
        let mut map = std::collections::HashMap::new();
        for row in rows {
            let item = row?;
            map.insert(item.browser_id.clone(), item);
        }
        Ok(map)
    }
}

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::db::OperonDb;

    #[test]
    fn test_sqlite_browser_repo_crud_and_workspace_scoping() {
        let db = OperonDb::new_in_memory().unwrap();
        let conn = db.raw_conn();
        let repo = SqliteBrowserRepository::new(conn);

        let initial_exts = vec!["ublock".to_string()];
        let initial_tags = vec!["vip".to_string(), "sea".to_string()];
        let fp = FingerprintConfig {
            seed: Some(42),
            os_platform: Some("windows".to_string()),
            hardware_concurrency: Some(8),
            device_memory_gb: Some(16),
            screen_width: Some(1920),
            screen_height: Some(1080),
            webrtc_mode: Some("proxy_shielded".to_string()),
            ..Default::default()
        };

        repo.create_browser_record(&CreateBrowserRecord {
            id: "b_test_1",
            workspace_id: "workspace-alpha",
            name: "Profile 1",
            group_name: Some("marketing"),
            tags: Some(&initial_tags),
            user_agent: Some("UA/1.0"),
            timezone: Some("UTC"),
            proxy: Some("socks5://127.0.0.1:1080"),
            extensions: Some(&initial_exts),
            fingerprint_config: Some(&fp),
            startup_flags: None,
            ..Default::default()
        })
        .unwrap();

        repo.create_browser(
            "b_default_workspace",
            "Default Workspace Profile",
            None,
            None,
            None,
            None,
        )
        .unwrap();

        let alpha_list = repo
            .list_browsers(Some("workspace-alpha"), None, None, None)
            .unwrap();
        assert_eq!(alpha_list.len(), 1);
        assert_eq!(alpha_list[0].workspace_id, "workspace-alpha");
        assert_eq!(alpha_list[0].fingerprint_config.seed, Some(42));
        assert_eq!(alpha_list[0].tags, initial_tags);

        let default_ws = db.workspaces().get_default_workspace_id().unwrap();
        let default_list = repo
            .list_browsers(Some(&default_ws), None, None, None)
            .unwrap();
        assert_eq!(default_list.len(), 1);
        assert_eq!(default_list[0].id, "b_default_workspace");

        // Partial PATCH preserves omitted fields
        let affected = repo
            .patch_browser(
                "b_test_1",
                &PatchBrowserRecord {
                    name: Some("Profile 1 Renamed"),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(affected, 1);

        let patched = repo.get_browser("b_test_1").unwrap().unwrap();
        assert_eq!(patched.name, "Profile 1 Renamed");
        assert_eq!(patched.proxy.as_deref(), Some("socks5://127.0.0.1:1080"));
        assert_eq!(patched.fingerprint_config.seed, Some(42));

        // Move workspace
        assert_eq!(
            repo.move_browser_workspace("b_test_1", "workspace-beta")
                .unwrap(),
            1
        );
        assert!(
            repo.list_browsers(Some("workspace-alpha"), None, None, None)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            repo.list_browsers(Some("workspace-beta"), None, None, None)
                .unwrap()
                .len(),
            1
        );

        // Missing ID returns 0 affected rows
        assert_eq!(repo.delete_browser_checked("missing").unwrap(), 0);
        assert_eq!(repo.delete_browser_checked("b_test_1").unwrap(), 1);
        assert!(repo.get_browser("b_test_1").unwrap().is_none());
    }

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
