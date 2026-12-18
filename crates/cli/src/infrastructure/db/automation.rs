use rusqlite::{Connection, OptionalExtension, Result, params};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ActionBlockRecord {
    pub id: String,
    pub workspace_id: String,
    pub unique_id: String,
    pub version: i64,
    pub active_version: i64,
    pub name: String,
    pub description: String,
    pub domain_pattern: String,
    pub params_schema_json: String,
    pub steps_json: String,
    pub is_sensitive: bool,
    pub candidate_steps_json: Option<String>,
    pub candidate_version: Option<i64>,
    pub run_count: i64,
    pub pass_count: i64,
    pub last_run_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct UpsertActionBlockRecord {
    pub id: String,
    pub workspace_id: String,
    pub unique_id: String,
    pub name: String,
    pub description: String,
    pub domain_pattern: String,
    pub params_schema_json: String,
    pub steps_json: String,
    pub is_sensitive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowDefinitionRecord {
    pub id: String,
    pub workspace_id: String,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub params_schema_json: String,
    pub pipeline_json: String,
    pub version: i64,
    pub max_concurrency: i64,
    pub fail_closed: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone)]
pub struct UpsertWorkflowRecord {
    pub id: String,
    pub workspace_id: String,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub params_schema_json: String,
    pub pipeline_json: String,
    pub max_concurrency: i64,
    pub fail_closed: bool,
}

pub struct SqliteAutomationRepository<'a> {
    pub conn: &'a Connection,
}

impl<'a> SqliteAutomationRepository<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    fn map_action_block(row: &rusqlite::Row<'_>) -> Result<ActionBlockRecord> {
        Ok(ActionBlockRecord {
            id: row.get(0)?,
            workspace_id: row.get(1)?,
            unique_id: row.get(2)?,
            version: row.get(3)?,
            active_version: row.get(4)?,
            name: row.get(5)?,
            description: row.get(6)?,
            domain_pattern: row.get(7)?,
            params_schema_json: row.get(8)?,
            steps_json: row.get(9)?,
            is_sensitive: row.get::<_, i64>(10)? != 0,
            candidate_steps_json: row.get(11)?,
            candidate_version: row.get(12)?,
            run_count: row.get(13)?,
            pass_count: row.get(14)?,
            last_run_at: row.get(15)?,
            created_at: row.get(16)?,
            updated_at: row.get(17)?,
        })
    }

    fn map_workflow(row: &rusqlite::Row<'_>) -> Result<WorkflowDefinitionRecord> {
        Ok(WorkflowDefinitionRecord {
            id: row.get(0)?,
            workspace_id: row.get(1)?,
            slug: row.get(2)?,
            name: row.get(3)?,
            description: row.get(4)?,
            params_schema_json: row.get(5)?,
            pipeline_json: row.get(6)?,
            version: row.get(7)?,
            max_concurrency: row.get(8)?,
            fail_closed: row.get::<_, i64>(9)? != 0,
            created_at: row.get(10)?,
            updated_at: row.get(11)?,
        })
    }

    pub fn list_action_blocks(&self, workspace_id: &str) -> Result<Vec<ActionBlockRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, workspace_id, unique_id, version, active_version, name, description,
                    domain_pattern, params_schema_json, steps_json, is_sensitive,
                    candidate_steps_json, candidate_version, run_count, pass_count, last_run_at,
                    created_at, updated_at
             FROM action_blocks
             WHERE workspace_id = ?1
             ORDER BY updated_at DESC, unique_id ASC",
        )?;
        let rows = stmt.query_map(params![workspace_id], Self::map_action_block)?;
        rows.collect()
    }

    pub fn get_action_block(
        &self,
        workspace_id: &str,
        id_or_unique: &str,
    ) -> Result<Option<ActionBlockRecord>> {
        self.conn
            .query_row(
                "SELECT id, workspace_id, unique_id, version, active_version, name, description,
                        domain_pattern, params_schema_json, steps_json, is_sensitive,
                        candidate_steps_json, candidate_version, run_count, pass_count, last_run_at,
                        created_at, updated_at
                 FROM action_blocks
                 WHERE workspace_id = ?1 AND (id = ?2 OR unique_id = ?2)",
                params![workspace_id, id_or_unique],
                Self::map_action_block,
            )
            .optional()
    }

    pub fn upsert_action_block(
        &self,
        input: &UpsertActionBlockRecord,
        now: &str,
    ) -> Result<ActionBlockRecord> {
        let existing = self.get_action_block(&input.workspace_id, &input.unique_id)?;
        let sensitive_int = i64::from(input.is_sensitive);

        if let Some(prev) = existing {
            let next_version = prev.version + 1;
            self.conn.execute(
                "UPDATE action_blocks
                 SET version = ?1, active_version = ?1, name = ?2, description = ?3,
                     domain_pattern = ?4, params_schema_json = ?5, steps_json = ?6,
                     is_sensitive = ?7, updated_at = ?8
                 WHERE id = ?9 AND workspace_id = ?10",
                params![
                    next_version,
                    input.name,
                    input.description,
                    input.domain_pattern,
                    input.params_schema_json,
                    input.steps_json,
                    sensitive_int,
                    now,
                    prev.id,
                    input.workspace_id,
                ],
            )?;
            return self
                .get_action_block(&input.workspace_id, &prev.id)?
                .ok_or(rusqlite::Error::QueryReturnedNoRows);
        }

        self.conn.execute(
            "INSERT INTO action_blocks (
                id, workspace_id, unique_id, version, active_version, name, description,
                domain_pattern, params_schema_json, steps_json, is_sensitive,
                candidate_steps_json, candidate_version, run_count, pass_count, last_run_at,
                created_at, updated_at
             ) VALUES (?1, ?2, ?3, 1, 1, ?4, ?5, ?6, ?7, ?8, ?9, NULL, NULL, 0, 0, NULL, ?10, ?10)",
            params![
                input.id,
                input.workspace_id,
                input.unique_id,
                input.name,
                input.description,
                input.domain_pattern,
                input.params_schema_json,
                input.steps_json,
                sensitive_int,
                now,
            ],
        )?;

        self.get_action_block(&input.workspace_id, &input.id)?
            .ok_or(rusqlite::Error::QueryReturnedNoRows)
    }

    pub fn stage_self_heal_candidate(
        &self,
        workspace_id: &str,
        block_id: &str,
        candidate_steps_json: &str,
        now: &str,
    ) -> Result<Option<ActionBlockRecord>> {
        let Some(existing) = self.get_action_block(workspace_id, block_id)? else {
            return Ok(None);
        };
        let candidate_version = existing.version + 1;
        self.conn.execute(
            "UPDATE action_blocks
             SET candidate_steps_json = ?1, candidate_version = ?2, updated_at = ?3
             WHERE id = ?4 AND workspace_id = ?5",
            params![
                candidate_steps_json,
                candidate_version,
                now,
                existing.id,
                workspace_id,
            ],
        )?;
        self.get_action_block(workspace_id, &existing.id)
    }

    pub fn promote_self_heal_candidate(
        &self,
        workspace_id: &str,
        block_id: &str,
        now: &str,
    ) -> Result<Option<ActionBlockRecord>> {
        let Some(existing) = self.get_action_block(workspace_id, block_id)? else {
            return Ok(None);
        };
        let (Some(cand_steps), Some(cand_ver)) = (
            existing.candidate_steps_json.as_deref(),
            existing.candidate_version,
        ) else {
            return Ok(Some(existing));
        };
        self.conn.execute(
            "UPDATE action_blocks
             SET steps_json = ?1, version = ?2, active_version = ?2,
                 candidate_steps_json = NULL, candidate_version = NULL, updated_at = ?3
             WHERE id = ?4 AND workspace_id = ?5",
            params![cand_steps, cand_ver, now, existing.id, workspace_id],
        )?;
        self.get_action_block(workspace_id, &existing.id)
    }

    pub fn discard_self_heal_candidate(
        &self,
        workspace_id: &str,
        block_id: &str,
        now: &str,
    ) -> Result<Option<ActionBlockRecord>> {
        let Some(existing) = self.get_action_block(workspace_id, block_id)? else {
            return Ok(None);
        };
        self.conn.execute(
            "UPDATE action_blocks
             SET candidate_steps_json = NULL, candidate_version = NULL, updated_at = ?1
             WHERE id = ?2 AND workspace_id = ?3",
            params![now, existing.id, workspace_id],
        )?;
        self.get_action_block(workspace_id, &existing.id)
    }

    pub fn delete_action_block(&self, workspace_id: &str, block_id: &str) -> Result<bool> {
        let changed = self.conn.execute(
            "DELETE FROM action_blocks WHERE workspace_id = ?1 AND (id = ?2 OR unique_id = ?2)",
            params![workspace_id, block_id],
        )?;
        Ok(changed > 0)
    }

    pub fn record_action_block_outcome(
        &self,
        workspace_id: &str,
        block_id: &str,
        passed: bool,
        now: &str,
    ) -> Result<()> {
        let pass_inc = i64::from(passed);
        self.conn.execute(
            "UPDATE action_blocks
             SET run_count = run_count + 1,
                 pass_count = pass_count + ?1,
                 last_run_at = ?2,
                 updated_at = updated_at
             WHERE workspace_id = ?3 AND (id = ?4 OR unique_id = ?4)",
            params![pass_inc, now, workspace_id, block_id],
        )?;
        Ok(())
    }

    pub fn list_workflows(&self, workspace_id: &str) -> Result<Vec<WorkflowDefinitionRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, workspace_id, slug, name, description, params_schema_json, pipeline_json,
                    version, max_concurrency, fail_closed, created_at, updated_at
             FROM workflow_definitions
             WHERE workspace_id = ?1
             ORDER BY updated_at DESC, slug ASC",
        )?;
        let rows = stmt.query_map(params![workspace_id], Self::map_workflow)?;
        rows.collect()
    }

    pub fn get_workflow(
        &self,
        workspace_id: &str,
        id_or_slug: &str,
    ) -> Result<Option<WorkflowDefinitionRecord>> {
        self.conn
            .query_row(
                "SELECT id, workspace_id, slug, name, description, params_schema_json, pipeline_json,
                        version, max_concurrency, fail_closed, created_at, updated_at
                 FROM workflow_definitions
                 WHERE workspace_id = ?1 AND (id = ?2 OR slug = ?2)",
                params![workspace_id, id_or_slug],
                Self::map_workflow,
            )
            .optional()
    }

    pub fn upsert_workflow(
        &self,
        input: &UpsertWorkflowRecord,
        now: &str,
    ) -> Result<WorkflowDefinitionRecord> {
        let existing = self.get_workflow(&input.workspace_id, &input.slug)?;
        let fail_closed_int = i64::from(input.fail_closed);

        if let Some(prev) = existing {
            let next_version = prev.version + 1;
            self.conn.execute(
                "UPDATE workflow_definitions
                 SET version = ?1, name = ?2, description = ?3, params_schema_json = ?4,
                     pipeline_json = ?5, max_concurrency = ?6, fail_closed = ?7, updated_at = ?8
                 WHERE id = ?9 AND workspace_id = ?10",
                params![
                    next_version,
                    input.name,
                    input.description,
                    input.params_schema_json,
                    input.pipeline_json,
                    input.max_concurrency.clamp(1, 20),
                    fail_closed_int,
                    now,
                    prev.id,
                    input.workspace_id,
                ],
            )?;
            return self
                .get_workflow(&input.workspace_id, &prev.id)?
                .ok_or(rusqlite::Error::QueryReturnedNoRows);
        }

        self.conn.execute(
            "INSERT INTO workflow_definitions (
                id, workspace_id, slug, name, description, params_schema_json, pipeline_json,
                version, max_concurrency, fail_closed, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?9, ?10, ?10)",
            params![
                input.id,
                input.workspace_id,
                input.slug,
                input.name,
                input.description,
                input.params_schema_json,
                input.pipeline_json,
                input.max_concurrency.clamp(1, 20),
                fail_closed_int,
                now,
            ],
        )?;

        self.get_workflow(&input.workspace_id, &input.id)?
            .ok_or(rusqlite::Error::QueryReturnedNoRows)
    }

    pub fn delete_workflow(&self, workspace_id: &str, id_or_slug: &str) -> Result<bool> {
        let changed = self.conn.execute(
            "DELETE FROM workflow_definitions WHERE workspace_id = ?1 AND (id = ?2 OR slug = ?2)",
            params![workspace_id, id_or_slug],
        )?;
        Ok(changed > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::db::OperonDb;

    #[test]
    fn action_block_versioning_and_heal_lifecycle_work() {
        let db = OperonDb::new_in_memory().unwrap();
        let repo = db.automation();
        let now = "2026-12-16T00:00:00Z";

        let created = repo
            .upsert_action_block(
                &UpsertActionBlockRecord {
                    id: "blk_1".to_string(),
                    workspace_id: "ws_1".to_string(),
                    unique_id: "fb.comment.v2".to_string(),
                    name: "FB Comment".to_string(),
                    description: "Post comment".to_string(),
                    domain_pattern: "facebook.com".to_string(),
                    params_schema_json: r#"["post_url","comment_text"]"#.to_string(),
                    steps_json: r#"[{"kind":"click","selector":"div[role=textbox]"}]"#.to_string(),
                    is_sensitive: true,
                },
                now,
            )
            .unwrap();
        assert_eq!(created.version, 1);
        assert!(created.is_sensitive);

        let staged = repo
            .stage_self_heal_candidate(
                "ws_1",
                "fb.comment.v2",
                r#"[{"kind":"click","selector":"[aria-label='Write a comment']"}]"#,
                now,
            )
            .unwrap()
            .unwrap();
        assert_eq!(staged.candidate_version, Some(2));
        assert_eq!(staged.version, 1);

        let promoted = repo
            .promote_self_heal_candidate("ws_1", "fb.comment.v2", now)
            .unwrap()
            .unwrap();
        assert_eq!(promoted.version, 2);
        assert!(promoted.candidate_version.is_none());
        assert!(promoted.steps_json.contains("Write a comment"));

        repo.record_action_block_outcome("ws_1", "fb.comment.v2", true, now)
            .unwrap();
        repo.record_action_block_outcome("ws_1", "fb.comment.v2", false, now)
            .unwrap();
        let scored = repo
            .get_action_block("ws_1", "fb.comment.v2")
            .unwrap()
            .unwrap();
        assert_eq!(scored.run_count, 2);
        assert_eq!(scored.pass_count, 1);
        assert_eq!(scored.last_run_at.as_deref(), Some(now));
    }
}
