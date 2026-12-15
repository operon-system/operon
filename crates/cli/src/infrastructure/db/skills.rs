use super::fts::build_fts5_match_query;
use crate::core::error::ApiError;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillSummary {
    pub id: String,
    pub workspace_id: String,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub triggers: Vec<String>,
    pub enabled: bool,
    pub version: i64,
    pub usage_count: i64,
    pub source_thread_id: Option<String>,
    pub file_path: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SkillRecord {
    pub id: String,
    pub workspace_id: String,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub triggers: Vec<String>,
    pub body: String,
    pub enabled: bool,
    pub version: i64,
    pub usage_count: i64,
    pub source_thread_id: Option<String>,
    pub file_path: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct UpsertSkillRecord<'a> {
    pub id: Option<&'a str>,
    pub workspace_id: &'a str,
    pub slug: &'a str,
    pub name: &'a str,
    pub description: &'a str,
    pub triggers: &'a [String],
    pub body: &'a str,
    pub enabled: Option<bool>,
    pub source_thread_id: Option<&'a str>,
    pub file_path: &'a str,
}

pub struct SqliteSkillRepository<'a> {
    conn: &'a Connection,
}

fn parse_triggers(raw: &str) -> Vec<String> {
    serde_json::from_str::<Vec<String>>(raw).unwrap_or_default()
}

fn row_to_summary(row: &rusqlite::Row<'_>) -> rusqlite::Result<SkillSummary> {
    let triggers_raw: String = row.get(5)?;
    Ok(SkillSummary {
        id: row.get(0)?,
        workspace_id: row.get(1)?,
        slug: row.get(2)?,
        name: row.get(3)?,
        description: row.get(4)?,
        triggers: parse_triggers(&triggers_raw),
        enabled: row.get::<_, i64>(6)? != 0,
        version: row.get(7)?,
        usage_count: row.get(8)?,
        source_thread_id: row.get(9)?,
        file_path: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

fn row_to_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<SkillRecord> {
    let triggers_raw: String = row.get(5)?;
    Ok(SkillRecord {
        id: row.get(0)?,
        workspace_id: row.get(1)?,
        slug: row.get(2)?,
        name: row.get(3)?,
        description: row.get(4)?,
        triggers: parse_triggers(&triggers_raw),
        body: row.get(6)?,
        enabled: row.get::<_, i64>(7)? != 0,
        version: row.get(8)?,
        usage_count: row.get(9)?,
        source_thread_id: row.get(10)?,
        file_path: row.get(11)?,
        created_at: row.get(12)?,
        updated_at: row.get(13)?,
    })
}

impl<'a> SqliteSkillRepository<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    pub fn list_skills(
        &self,
        workspace_id: &str,
        query: Option<&str>,
        enabled_only: bool,
    ) -> Result<Vec<SkillSummary>, ApiError> {
        let fts_query = query.and_then(build_fts5_match_query);
        if let Some(match_expr) = fts_query {
            let mut stmt = self.conn.prepare(
                "SELECT s.id, s.workspace_id, s.slug, s.name, s.description, s.triggers_json,
                        s.enabled, s.version, s.usage_count, s.source_thread_id, s.file_path,
                        s.created_at, s.updated_at
                 FROM skills_fts f
                 JOIN skills s ON s.id = f.skill_id
                 WHERE skills_fts MATCH ?1
                   AND (?2 = '' OR s.workspace_id = ?2)
                   AND (?3 = 0 OR s.enabled = 1)
                 ORDER BY bm25(skills_fts), s.usage_count DESC, s.updated_at DESC",
            )?;
            let rows = stmt.query_map(
                params![match_expr, workspace_id, i64::from(enabled_only)],
                row_to_summary,
            )?;
            return Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?);
        }

        let mut stmt = self.conn.prepare(
            "SELECT id, workspace_id, slug, name, description, triggers_json,
                    enabled, version, usage_count, source_thread_id, file_path,
                    created_at, updated_at
             FROM skills
             WHERE (?1 = '' OR workspace_id = ?1)
               AND (?2 = 0 OR enabled = 1)
             ORDER BY enabled DESC, usage_count DESC, updated_at DESC",
        )?;
        let rows = stmt.query_map(
            params![workspace_id, i64::from(enabled_only)],
            row_to_summary,
        )?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn get_skill(
        &self,
        id_or_slug: &str,
        workspace_id: Option<&str>,
    ) -> Result<Option<SkillRecord>, ApiError> {
        let ws = workspace_id.unwrap_or("").trim();
        let record = self
            .conn
            .query_row(
                "SELECT id, workspace_id, slug, name, description, triggers_json, body,
                        enabled, version, usage_count, source_thread_id, file_path,
                        created_at, updated_at
                 FROM skills
                 WHERE id = ?1 OR (slug = ?1 AND (?2 = '' OR workspace_id = ?2))
                 ORDER BY updated_at DESC
                 LIMIT 1",
                params![id_or_slug.trim(), ws],
                row_to_record,
            )
            .optional()?;
        Ok(record)
    }

    pub fn increment_usage(&self, id: &str) -> Result<(), ApiError> {
        self.conn.execute(
            "UPDATE skills SET usage_count = usage_count + 1 WHERE id = ?1",
            params![id],
        )?;
        Ok(())
    }

    pub fn upsert_skill(&self, input: &UpsertSkillRecord<'_>) -> Result<SkillRecord, ApiError> {
        let now = chrono::Utc::now().to_rfc3339();
        let triggers_json = serde_json::to_string(input.triggers)?;
        let triggers_text = input.triggers.join(" ");
        let name = input.name.trim();
        if name.is_empty() {
            return Err(ApiError::BadRequest(
                "Skill name cannot be empty".to_string(),
            ));
        }

        let existing = if let Some(id) = input.id {
            self.get_skill(id, Some(input.workspace_id))?
        } else {
            self.get_skill(input.slug, Some(input.workspace_id))?
        };

        let tx = self.conn.unchecked_transaction()?;
        let (skill_id, version, usage_count, created_at, enabled) = match existing {
            Some(prev) => {
                let next_version = prev.version + 1;
                let next_enabled = input.enabled.unwrap_or(prev.enabled);
                tx.execute(
                    "UPDATE skills
                     SET slug = ?2, name = ?3, description = ?4, triggers_json = ?5, body = ?6,
                         enabled = ?7, version = ?8, source_thread_id = COALESCE(?9, source_thread_id),
                         file_path = ?10, updated_at = ?11
                     WHERE id = ?1",
                    params![
                        prev.id,
                        input.slug,
                        name,
                        input.description.trim(),
                        triggers_json,
                        input.body,
                        i64::from(next_enabled),
                        next_version,
                        input.source_thread_id,
                        input.file_path,
                        now,
                    ],
                )?;
                (
                    prev.id,
                    next_version,
                    prev.usage_count,
                    prev.created_at,
                    next_enabled,
                )
            }
            None => {
                let new_id = input
                    .id
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| {
                        format!("skl_{}", &uuid::Uuid::new_v4().simple().to_string()[..12])
                    });
                let next_enabled = input.enabled.unwrap_or(true);
                tx.execute(
                    "INSERT INTO skills (
                        id, workspace_id, slug, name, description, triggers_json, body,
                        enabled, version, usage_count, source_thread_id, file_path, created_at, updated_at
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, 0, ?9, ?10, ?11, ?11)",
                    params![
                        new_id,
                        input.workspace_id,
                        input.slug,
                        name,
                        input.description.trim(),
                        triggers_json,
                        input.body,
                        i64::from(next_enabled),
                        input.source_thread_id,
                        input.file_path,
                        now,
                    ],
                )?;
                (new_id, 1, 0, now.clone(), next_enabled)
            }
        };

        tx.execute(
            "DELETE FROM skills_fts WHERE skill_id = ?1",
            params![skill_id],
        )?;
        tx.execute(
            "INSERT INTO skills_fts (skill_id, workspace_id, slug, name, description, triggers_text, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                skill_id,
                input.workspace_id,
                input.slug,
                name,
                input.description.trim(),
                triggers_text,
                input.body,
            ],
        )?;
        tx.commit()?;

        Ok(SkillRecord {
            id: skill_id,
            workspace_id: input.workspace_id.to_string(),
            slug: input.slug.to_string(),
            name: name.to_string(),
            description: input.description.trim().to_string(),
            triggers: input.triggers.to_vec(),
            body: input.body.to_string(),
            enabled,
            version,
            usage_count,
            source_thread_id: input.source_thread_id.map(str::to_string),
            file_path: input.file_path.to_string(),
            created_at,
            updated_at: now,
        })
    }

    pub fn delete_skill(&self, id: &str) -> Result<Option<(String, String)>, ApiError> {
        let existing = self.get_skill(id, None)?;
        let Some(skill) = existing else {
            return Ok(None);
        };
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM skills_fts WHERE skill_id = ?1",
            params![skill.id],
        )?;
        tx.execute("DELETE FROM skills WHERE id = ?1", params![skill.id])?;
        tx.commit()?;
        Ok(Some((skill.workspace_id, skill.slug)))
    }
}
