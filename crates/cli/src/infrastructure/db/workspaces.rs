use rusqlite::{Connection, OptionalExtension, Result, params};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceRecord {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub status: String,
    #[serde(default)]
    pub is_default: bool,
    pub avatar_url: Option<String>,
    pub created_by: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct CreateWorkspaceRecord<'a> {
    pub id: Option<&'a str>,
    pub name: &'a str,
    pub slug: &'a str,
    pub status: Option<&'a str>,
    pub avatar_url: Option<&'a str>,
    pub created_by: Option<&'a str>,
}

#[derive(Debug, Clone, Default)]
pub struct PatchWorkspaceRecord<'a> {
    pub name: Option<&'a str>,
    pub slug: Option<&'a str>,
    pub status: Option<&'a str>,
    pub avatar_url: Option<Option<&'a str>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeleteWorkspaceOutcome {
    NotFound,
    CannotDeleteDefault,
    CannotDeleteLast,
    Deleted { browser_ids: Vec<String> },
}

pub const ACTIVE_WORKSPACE_SETTING_KEY: &str = "active_workspace_id";

/// Normalizes a raw label/slug into a lowercase `[a-z0-9-]` slug matching SPEC-0202.
pub fn normalize_workspace_slug(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_hyphen = true; // suppresses leading hyphens
    for ch in raw.trim().to_ascii_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_hyphen = false;
        } else if (ch == '-' || ch == '_' || ch.is_whitespace()) && !prev_hyphen {
            out.push('-');
            prev_hyphen = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    out
}

pub fn is_valid_workspace_slug(slug: &str) -> bool {
    let len = slug.len();
    (2..=48).contains(&len)
        && !slug.starts_with('-')
        && !slug.ends_with('-')
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

pub fn is_valid_workspace_status(status: &str) -> bool {
    matches!(status, "active" | "archived" | "suspended")
}

pub(crate) fn seed_and_backfill_workspaces(conn: &Connection) -> Result<()> {
    let existing_default: Option<String> = conn
        .query_row(
            "SELECT id FROM workspaces WHERE is_default = 1 LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()?;

    let default_id = match existing_default {
        Some(id) => id,
        None => {
            let new_id = uuid::Uuid::new_v4().to_string();
            conn.execute(
                "INSERT INTO workspaces (id, name, slug, status, is_default, created_by)
                 VALUES (?1, 'Local Workspace', 'local', 'active', 1, 'local')",
                params![&new_id],
            )?;
            new_id
        }
    };

    for tbl in ["browsers", "proxies", "tasks"] {
        let sql = format!("UPDATE {tbl} SET workspace_id = ?1 WHERE trim(workspace_id) = ''");
        conn.execute(&sql, params![&default_id])?;
    }

    let mut stmt = conn.prepare(
        "SELECT DISTINCT workspace_id FROM (
            SELECT workspace_id FROM browsers
            UNION
            SELECT workspace_id FROM proxies
            UNION
            SELECT workspace_id FROM tasks
        )
        WHERE trim(workspace_id) != ''
          AND workspace_id NOT IN (SELECT id FROM workspaces)",
    )?;
    let orphans = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .filter_map(Result::ok)
        .collect::<Vec<_>>();
    drop(stmt);

    for orphan_id in orphans {
        let base_slug = {
            let s = normalize_workspace_slug(&orphan_id);
            if s.len() >= 2 {
                s.chars().take(40).collect::<String>()
            } else {
                format!("ws-{}", orphan_id.to_ascii_lowercase())
            }
        };
        let mut candidate_slug = base_slug.clone();
        let mut suffix = 2usize;
        while conn
            .query_row(
                "SELECT 1 FROM workspaces WHERE lower(slug) = lower(?1)",
                params![&candidate_slug],
                |_| Ok(()),
            )
            .optional()?
            .is_some()
        {
            let tail = format!("-{suffix}");
            let max_prefix = 48usize.saturating_sub(tail.len());
            let prefix: String = base_slug.chars().take(max_prefix).collect();
            candidate_slug = format!("{prefix}{tail}");
            suffix += 1;
        }
        conn.execute(
            "INSERT OR IGNORE INTO workspaces (id, name, slug, status, is_default, created_by)
             VALUES (?1, ?2, ?3, 'active', 0, 'local')",
            params![orphan_id, orphan_id, candidate_slug],
        )?;
    }

    let current_active: Option<String> = conn
        .query_row(
            "SELECT value FROM system_settings WHERE key = ?1",
            params![ACTIVE_WORKSPACE_SETTING_KEY],
            |row| row.get(0),
        )
        .optional()?;

    let valid_active = match current_active.as_deref() {
        Some(id) => conn
            .query_row(
                "SELECT id FROM workspaces WHERE id = ?1 AND status = 'active'",
                params![id],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .is_some(),
        None => false,
    };

    if !valid_active {
        let fallback_id: String = conn
            .query_row(
                "SELECT id FROM workspaces WHERE status = 'active'
                 ORDER BY is_default DESC, created_at ASC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()?
            .unwrap_or_else(|| default_id.clone());

        conn.execute(
            "INSERT INTO system_settings (key, value, updated_at)
             VALUES (?1, ?2, CURRENT_TIMESTAMP)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = CURRENT_TIMESTAMP",
            params![ACTIVE_WORKSPACE_SETTING_KEY, fallback_id],
        )?;
    }

    Ok(())
}

pub(crate) fn resolve_fallback_workspace_id(conn: &Connection) -> Result<String> {
    SqliteWorkspaceRepository::new(conn).get_active_workspace_id()
}

const WORKSPACE_SELECT_COLS: &str =
    "id, name, slug, status, is_default, avatar_url, created_by, created_at, updated_at";

fn map_workspace_row(row: &rusqlite::Row<'_>) -> Result<WorkspaceRecord> {
    Ok(WorkspaceRecord {
        id: row.get(0)?,
        name: row.get(1)?,
        slug: row.get(2)?,
        status: row.get(3)?,
        is_default: row.get::<_, i64>(4)? != 0,
        avatar_url: row.get(5)?,
        created_by: row.get(6)?,
        created_at: row.get(7)?,
        updated_at: row.get(8)?,
    })
}

pub struct SqliteWorkspaceRepository<'a> {
    pub conn: &'a Connection,
}

impl<'a> SqliteWorkspaceRepository<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    pub fn list_workspaces(&self) -> Result<Vec<WorkspaceRecord>> {
        let sql = format!(
            "SELECT {WORKSPACE_SELECT_COLS} FROM workspaces
             ORDER BY is_default DESC, created_at DESC, id ASC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], map_workspace_row)?;
        let mut list = Vec::new();
        for row in rows {
            list.push(row?);
        }
        Ok(list)
    }

    pub fn get_default_workspace_id(&self) -> Result<String> {
        let found: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM workspaces ORDER BY is_default DESC, created_at ASC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .optional()?;
        found.ok_or(rusqlite::Error::QueryReturnedNoRows)
    }

    pub fn get_workspace(&self, id_or_slug: &str) -> Result<Option<WorkspaceRecord>> {
        let key = id_or_slug.trim();
        if key.is_empty() {
            return Ok(None);
        }
        let sql = format!(
            "SELECT {WORKSPACE_SELECT_COLS} FROM workspaces
             WHERE id = ?1 OR lower(slug) = lower(?1) LIMIT 1"
        );
        self.conn
            .query_row(&sql, params![key], map_workspace_row)
            .optional()
    }

    pub fn get_active_workspace_id(&self) -> Result<String> {
        let stored: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM system_settings WHERE key = ?1",
                params![ACTIVE_WORKSPACE_SETTING_KEY],
                |row| row.get(0),
            )
            .optional()?;

        if let Some(id) = stored {
            let exists = self
                .conn
                .query_row(
                    "SELECT id FROM workspaces WHERE id = ?1 AND status = 'active'",
                    params![&id],
                    |row| row.get::<_, String>(0),
                )
                .optional()?;
            if let Some(valid_id) = exists {
                return Ok(valid_id);
            }
        }

        let fallback = self.conn.query_row(
            "SELECT id FROM workspaces WHERE status = 'active'
             ORDER BY is_default DESC, created_at ASC LIMIT 1",
            [],
            |row| row.get::<_, String>(0),
        )?;
        Ok(fallback)
    }

    pub fn set_active_workspace_id(&self, id: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO system_settings (key, value, updated_at)
             VALUES (?1, ?2, CURRENT_TIMESTAMP)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = CURRENT_TIMESTAMP",
            params![ACTIVE_WORKSPACE_SETTING_KEY, id.trim()],
        )?;
        Ok(())
    }

    pub fn slug_exists(&self, slug: &str, exclude_id: Option<&str>) -> Result<bool> {
        let found: Option<String> = match exclude_id {
            Some(ex) => self
                .conn
                .query_row(
                    "SELECT id FROM workspaces WHERE lower(slug) = lower(?1) AND id != ?2 LIMIT 1",
                    params![slug.trim(), ex],
                    |row| row.get(0),
                )
                .optional()?,
            None => self
                .conn
                .query_row(
                    "SELECT id FROM workspaces WHERE lower(slug) = lower(?1) LIMIT 1",
                    params![slug.trim()],
                    |row| row.get(0),
                )
                .optional()?,
        };
        Ok(found.is_some())
    }

    pub fn create_workspace(&self, input: &CreateWorkspaceRecord<'_>) -> Result<WorkspaceRecord> {
        let id = match input.id.map(str::trim).filter(|s| !s.is_empty()) {
            Some(explicit) => explicit.to_string(),
            None => uuid::Uuid::new_v4().to_string(),
        };
        let name = input.name.trim();
        let slug = input.slug.trim();
        let status = input.status.unwrap_or("active").trim();
        let created_by = input.created_by.unwrap_or("local");

        self.conn.execute(
            "INSERT INTO workspaces (id, name, slug, status, is_default, avatar_url, created_by)
             VALUES (?1, ?2, ?3, ?4, 0, ?5, ?6)",
            params![id, name, slug, status, input.avatar_url, created_by],
        )?;

        self.get_workspace(&id)?
            .ok_or(rusqlite::Error::QueryReturnedNoRows)
    }

    pub fn upsert_migrated_workspace(&self, record: &WorkspaceRecord) -> Result<()> {
        if self.get_workspace(&record.id)?.is_some() {
            return Ok(());
        }
        // Avoid slug conflict when migrating an older workspace alongside an existing slug
        let mut slug = if is_valid_workspace_slug(&record.slug) {
            record.slug.clone()
        } else {
            let s = normalize_workspace_slug(&record.name);
            if is_valid_workspace_slug(&s) {
                s
            } else {
                format!(
                    "ws-{}",
                    normalize_workspace_slug(&record.id)
                        .chars()
                        .take(12)
                        .collect::<String>()
                )
            }
        };
        let base = slug.clone();
        let mut idx = 2usize;
        while self.slug_exists(&slug, None)? {
            let tail = format!("-{idx}");
            let prefix: String = base
                .chars()
                .take(48usize.saturating_sub(tail.len()))
                .collect();
            slug = format!("{prefix}{tail}");
            idx += 1;
        }
        let status = if is_valid_workspace_status(&record.status) {
            record.status.as_str()
        } else {
            "active"
        };
        self.conn.execute(
            "INSERT OR IGNORE INTO workspaces (id, name, slug, status, avatar_url, created_by)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                record.id,
                record.name.trim(),
                slug,
                status,
                record.avatar_url,
                record.created_by.as_deref().unwrap_or("local")
            ],
        )?;
        Ok(())
    }

    pub fn update_workspace(
        &self,
        id: &str,
        patch: &PatchWorkspaceRecord<'_>,
    ) -> Result<Option<WorkspaceRecord>> {
        let Some(existing) = self.get_workspace(id)? else {
            return Ok(None);
        };
        let (next_name, next_slug, next_status) = if existing.is_default {
            (
                existing.name.as_str(),
                existing.slug.as_str(),
                existing.status.as_str(),
            )
        } else {
            (
                patch.name.map(str::trim).unwrap_or(&existing.name),
                patch.slug.map(str::trim).unwrap_or(&existing.slug),
                patch.status.map(str::trim).unwrap_or(&existing.status),
            )
        };
        let next_avatar = match patch.avatar_url {
            Some(v) => v,
            None => existing.avatar_url.as_deref(),
        };

        self.conn.execute(
            "UPDATE workspaces
             SET name = ?1, slug = ?2, status = ?3, avatar_url = ?4, updated_at = CURRENT_TIMESTAMP
             WHERE id = ?5",
            params![next_name, next_slug, next_status, next_avatar, existing.id],
        )?;

        if existing.id == self.get_active_workspace_id()? && next_status != "active" {
            let fallback: Option<String> = self
                .conn
                .query_row(
                    "SELECT id FROM workspaces WHERE id != ?1 AND status = 'active'
                     ORDER BY is_default DESC, created_at ASC LIMIT 1",
                    params![&existing.id],
                    |row| row.get::<_, String>(0),
                )
                .optional()?;
            if let Some(target_id) = fallback {
                self.set_active_workspace_id(&target_id)?;
            }
        }

        self.get_workspace(&existing.id)
    }

    pub fn list_workspace_browser_ids(&self, workspace_id: &str) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM browsers WHERE workspace_id = ?1 ORDER BY id ASC")?;
        let rows = stmt.query_map(params![workspace_id], |row| row.get::<_, String>(0))?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(row?);
        }
        Ok(ids)
    }

    /// Atomically removes a workspace and its owned SQLite records (`browsers`, `proxies`, `tasks`,
    /// `browser_activity_logs`, `jobs` unlinked/cleaned). Caller cleans up profile disk folders.
    pub fn delete_workspace_cascade(&self, id: &str) -> Result<DeleteWorkspaceOutcome> {
        let Some(existing) = self.get_workspace(id)? else {
            return Ok(DeleteWorkspaceOutcome::NotFound);
        };
        if existing.is_default {
            return Ok(DeleteWorkspaceOutcome::CannotDeleteDefault);
        }

        let total: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM workspaces", [], |row| row.get(0))?;
        if total <= 1 {
            return Ok(DeleteWorkspaceOutcome::CannotDeleteLast);
        }

        let mut stmt = self
            .conn
            .prepare("SELECT id FROM browsers WHERE workspace_id = ?1")?;
        let browser_ids = stmt
            .query_map(params![&existing.id], |row| row.get::<_, String>(0))?
            .filter_map(Result::ok)
            .collect::<Vec<_>>();
        drop(stmt);

        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM logs WHERE job_id IN (
                SELECT id FROM jobs
                WHERE task_id IN (SELECT id FROM tasks WHERE workspace_id = ?1)
                   OR browser_id IN (SELECT id FROM browsers WHERE workspace_id = ?1)
            )",
            params![&existing.id],
        )?;
        tx.execute(
            "DELETE FROM jobs
             WHERE task_id IN (SELECT id FROM tasks WHERE workspace_id = ?1)
                OR browser_id IN (SELECT id FROM browsers WHERE workspace_id = ?1)",
            params![&existing.id],
        )?;
        tx.execute(
            "DELETE FROM tasks WHERE workspace_id = ?1",
            params![&existing.id],
        )?;
        tx.execute(
            "DELETE FROM browsers WHERE workspace_id = ?1",
            params![&existing.id],
        )?;
        tx.execute(
            "DELETE FROM proxies WHERE workspace_id = ?1",
            params![&existing.id],
        )?;
        tx.execute(
            "DELETE FROM skills_fts WHERE workspace_id = ?1",
            params![&existing.id],
        )?;
        tx.execute(
            "DELETE FROM skills WHERE workspace_id = ?1",
            params![&existing.id],
        )?;
        tx.execute(
            "DELETE FROM workspace_memories WHERE workspace_id = ?1",
            params![&existing.id],
        )?;
        tx.execute(
            "DELETE FROM chat_threads_fts WHERE workspace_id = ?1",
            params![&existing.id],
        )?;
        tx.execute(
            "DELETE FROM chat_threads WHERE workspace_id = ?1",
            params![&existing.id],
        )?;
        tx.execute(
            "DELETE FROM workspaces WHERE id = ?1",
            params![&existing.id],
        )?;
        tx.commit()?;

        let active_id: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM system_settings WHERE key = ?1",
                params![ACTIVE_WORKSPACE_SETTING_KEY],
                |row| row.get(0),
            )
            .optional()?;
        if active_id.as_deref() == Some(existing.id.as_str()) {
            let fallback = self.conn.query_row(
                "SELECT id FROM workspaces WHERE status = 'active'
                 ORDER BY is_default DESC, created_at ASC LIMIT 1",
                [],
                |row| row.get::<_, String>(0),
            )?;
            self.set_active_workspace_id(&fallback)?;
        }

        Ok(DeleteWorkspaceOutcome::Deleted { browser_ids })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::db::{
        CreateBrowserRecord, CreateProxyRecord, CreateTaskRecord, OperonDb,
    };

    #[test]
    fn default_workspace_seeded_and_orphan_backfilled() {
        let db = OperonDb::new_in_memory().unwrap();
        let list = db.workspaces().list_workspaces().unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].is_default);
        assert_eq!(list[0].name, "Local Workspace");
        assert_eq!(list[0].slug, "local");
        assert!(uuid::Uuid::parse_str(&list[0].id).is_ok());
        assert_eq!(
            db.workspaces().get_active_workspace_id().unwrap(),
            list[0].id
        );

        // Insert a browser belonging to an unseeded workspace, then re-run seed backfill
        let orphan_ws = uuid::Uuid::new_v4().to_string();
        db.browsers()
            .create_browser_record(&CreateBrowserRecord {
                id: "prf_orphan_1",
                workspace_id: &orphan_ws,
                name: "Orphan Profile",
                ..Default::default()
            })
            .unwrap();
        seed_and_backfill_workspaces(db.raw_conn()).unwrap();
        let backfilled = db.workspaces().get_workspace(&orphan_ws).unwrap();
        assert!(backfilled.is_some());
        assert!(!backfilled.unwrap().is_default);
    }

    #[test]
    fn create_switch_and_cascade_delete_workspace() {
        let db = OperonDb::new_in_memory().unwrap();
        let default_ws = db.workspaces().get_default_workspace_id().unwrap();
        let ws = db
            .workspaces()
            .create_workspace(&CreateWorkspaceRecord {
                id: None,
                name: "Team Alpha",
                slug: "team-alpha",
                status: Some("active"),
                avatar_url: None,
                created_by: Some("local"),
            })
            .unwrap();
        assert!(uuid::Uuid::parse_str(&ws.id).is_ok());
        assert!(!ws.is_default);

        db.workspaces().set_active_workspace_id(&ws.id).unwrap();
        assert_eq!(db.workspaces().get_active_workspace_id().unwrap(), ws.id);

        db.browsers()
            .create_browser_record(&CreateBrowserRecord {
                id: "prf_ws_b",
                workspace_id: &ws.id,
                name: "Alpha Chrome",
                ..Default::default()
            })
            .unwrap();
        db.proxies()
            .create_proxy(&CreateProxyRecord {
                id: "px_ws_1",
                workspace_id: &ws.id,
                name: Some("Alpha Proxy"),
                protocol: "socks5",
                host: "127.0.0.1",
                port: 1080,
                username: None,
                password: None,
                country_code: None,
                tags: None,
            })
            .unwrap();
        db.tasks()
            .create_task(&CreateTaskRecord {
                id: "TASK-WS-1",
                workspace_id: &ws.id,
                browser_id: Some("prf_ws_b"),
                title: "Alpha Task",
                status: "todo",
                label: "feature",
                priority: "medium",
                assignee: "linh",
                favorite: false,
                progress: 0,
            })
            .unwrap();
        db.skills()
            .upsert_skill(&crate::infrastructure::db::UpsertSkillRecord {
                id: None,
                workspace_id: &ws.id,
                slug: "ws-skill",
                name: "Workspace Skill",
                description: "Cascade test",
                triggers: &[],
                body: "## Steps\n1. Check",
                enabled: Some(true),
                source_thread_id: None,
                file_path: "/tmp/ws-skill/SKILL.md",
            })
            .unwrap();
        db.memory()
            .create_memory(&ws.id, Some("fact"), "Cascade memory note", None, false)
            .unwrap();
        db.chat()
            .save_thread_state(
                "t_ws_cascade",
                &serde_json::json!({ "messages": [{ "role": "user", "parts": [{ "type": "text", "content": "cascade-token" }] }] }),
                Some("Cascade Thread"),
                Some(&ws.id),
            )
            .unwrap();

        assert_eq!(
            db.workspaces()
                .delete_workspace_cascade(&default_ws)
                .unwrap(),
            DeleteWorkspaceOutcome::CannotDeleteDefault
        );

        let outcome = db.workspaces().delete_workspace_cascade(&ws.id).unwrap();
        assert_eq!(
            outcome,
            DeleteWorkspaceOutcome::Deleted {
                browser_ids: vec!["prf_ws_b".to_string()]
            }
        );
        assert!(db.browsers().get_browser("prf_ws_b").unwrap().is_none());
        assert!(db.proxies().get_proxy("px_ws_1").unwrap().is_none());
        assert!(
            db.tasks()
                .list_tasks(Some(&ws.id), None, None, None)
                .unwrap()
                .is_empty()
        );
        assert!(
            db.skills()
                .list_skills(&ws.id, None, false)
                .unwrap()
                .is_empty()
        );
        assert!(
            db.memory()
                .list_memories(&ws.id)
                .unwrap()
                .entries
                .is_empty()
        );
        assert!(
            db.chat()
                .recall_threads("cascade-token", Some(&ws.id), 10)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            db.workspaces().get_active_workspace_id().unwrap(),
            default_ws
        );
    }
}
