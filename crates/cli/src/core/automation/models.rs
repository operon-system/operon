use crate::core::secrets::SecretStore;
use crate::infrastructure::db::{ActionBlockRecord, AutomationRunRecord, WorkflowDefinitionRecord};
use browser::cdp::recorder::RecordedActionEvent;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use utoipa::{IntoParams, ToSchema};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum ActionStepKind {
    #[default]
    Navigate,
    Click,
    VisionClick,
    Type,
    Wait,
    Extract,
    ApprovalGate,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct ActionStep {
    pub id: String,
    pub kind: ActionStepKind,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selector: Option<String>,
    #[serde(default)]
    pub fallbacks: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_retries: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extract_key: Option<String>,
    #[serde(default)]
    pub is_sensitive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ActionParamField {
    pub name: String,
    #[serde(default = "default_param_kind")]
    pub kind: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub secret: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_value: Option<String>,
}

fn default_param_kind() -> String {
    "string".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ActionBlockDto {
    pub id: String,
    pub workspace_id: String,
    pub unique_id: String,
    pub version: i64,
    pub active_version: i64,
    pub name: String,
    pub description: String,
    pub domain_pattern: String,
    pub params_schema: Vec<ActionParamField>,
    pub steps: Vec<ActionStep>,
    pub is_sensitive: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate_steps: Option<Vec<ActionStep>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub candidate_version: Option<i64>,
    pub run_count: i64,
    pub pass_count: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl From<ActionBlockRecord> for ActionBlockDto {
    fn from(rec: ActionBlockRecord) -> Self {
        let params_schema = serde_json::from_str::<Vec<ActionParamField>>(&rec.params_schema_json)
            .unwrap_or_default();
        let steps = serde_json::from_str::<Vec<ActionStep>>(&rec.steps_json).unwrap_or_default();
        let candidate_steps = rec
            .candidate_steps_json
            .as_deref()
            .and_then(|raw| serde_json::from_str::<Vec<ActionStep>>(raw).ok());
        Self {
            id: rec.id,
            workspace_id: rec.workspace_id,
            unique_id: rec.unique_id,
            version: rec.version,
            active_version: rec.active_version,
            name: rec.name,
            description: rec.description,
            domain_pattern: rec.domain_pattern,
            params_schema,
            steps,
            is_sensitive: rec.is_sensitive,
            candidate_steps,
            candidate_version: rec.candidate_version,
            run_count: rec.run_count,
            pass_count: rec.pass_count,
            last_run_at: rec.last_run_at,
            created_at: rec.created_at,
            updated_at: rec.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpsertActionBlockRequest {
    pub workspace_id: String,
    pub unique_id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub domain_pattern: String,
    #[serde(default)]
    pub params_schema: Vec<ActionParamField>,
    pub steps: Vec<ActionStep>,
    #[serde(default)]
    pub is_sensitive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ActionBlockListResponse {
    pub blocks: Vec<ActionBlockDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PromptDraftRequest {
    pub workspace_id: String,
    pub prompt: String,
    #[serde(default)]
    pub target_url: Option<String>,
    #[serde(default)]
    pub unique_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PromptDraftResponse {
    pub unique_id: String,
    pub name: String,
    pub description: String,
    pub domain_pattern: String,
    pub params_schema: Vec<ActionParamField>,
    pub steps: Vec<ActionStep>,
    pub is_sensitive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StartRecordingRequest {
    pub workspace_id: String,
    pub browser_id: String,
    #[serde(default)]
    pub start_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StopRecordingRequest {
    pub workspace_id: String,
    pub browser_id: String,
    pub unique_id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RecordedEventDto {
    pub kind: String,
    pub url: String,
    pub selector: String,
    pub fallbacks: Vec<String>,
    pub tag: String,
    pub text_preview: String,
    pub is_sensitive: bool,
    pub value_preview: Option<String>,
    pub timestamp_ms: u64,
}

impl From<RecordedActionEvent> for RecordedEventDto {
    fn from(ev: RecordedActionEvent) -> Self {
        Self {
            kind: ev.kind,
            url: ev.url,
            selector: ev.selector,
            fallbacks: ev.fallbacks,
            tag: ev.tag,
            text_preview: ev.text_preview,
            is_sensitive: ev.is_sensitive,
            value_preview: ev.value_preview,
            timestamp_ms: ev.timestamp_ms,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RecordingSessionResponse {
    pub session_id: String,
    pub workspace_id: String,
    pub browser_id: String,
    pub active: bool,
    pub events: Vec<RecordedEventDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowStage {
    pub id: String,
    pub block_id: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub params: BTreeMap<String, String>,
    #[serde(default)]
    pub require_approval: bool,
    #[serde(default)]
    pub max_retries: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowDefinitionDto {
    pub id: String,
    pub workspace_id: String,
    pub slug: String,
    pub name: String,
    pub description: String,
    pub params_schema: Vec<ActionParamField>,
    pub pipeline: Vec<WorkflowStage>,
    pub version: i64,
    pub max_concurrency: i64,
    pub fail_closed: bool,
    pub created_at: String,
    pub updated_at: String,
}

impl From<WorkflowDefinitionRecord> for WorkflowDefinitionDto {
    fn from(rec: WorkflowDefinitionRecord) -> Self {
        let params_schema = serde_json::from_str::<Vec<ActionParamField>>(&rec.params_schema_json)
            .unwrap_or_default();
        let pipeline =
            serde_json::from_str::<Vec<WorkflowStage>>(&rec.pipeline_json).unwrap_or_default();
        Self {
            id: rec.id,
            workspace_id: rec.workspace_id,
            slug: rec.slug,
            name: rec.name,
            description: rec.description,
            params_schema,
            pipeline,
            version: rec.version,
            max_concurrency: rec.max_concurrency,
            fail_closed: rec.fail_closed,
            created_at: rec.created_at,
            updated_at: rec.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpsertWorkflowRequest {
    pub workspace_id: String,
    pub slug: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub params_schema: Vec<ActionParamField>,
    pub pipeline: Vec<WorkflowStage>,
    #[serde(default = "default_concurrency")]
    pub max_concurrency: i64,
    #[serde(default = "default_true")]
    pub fail_closed: bool,
}

fn default_concurrency() -> i64 {
    2
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowListResponse {
    pub workflows: Vec<WorkflowDefinitionDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RunWorkflowRequest {
    pub workspace_id: String,
    pub browser_ids: Vec<String>,
    #[serde(default)]
    pub params: BTreeMap<String, String>,
    #[serde(default)]
    pub headless: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RunWorkflowResponse {
    pub run_ids: Vec<String>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PendingGateInfo {
    pub step_id: String,
    pub step_label: String,
    pub action_kind: String,
    pub target_preview: String,
    pub requested_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRunLogDto {
    pub id: i64,
    pub log_type: String,
    pub message: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRunDto {
    pub id: String,
    pub workspace_id: String,
    pub workflow_id: Option<String>,
    pub browser_id: Option<String>,
    pub name: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_gate: Option<PendingGateInfo>,
    #[serde(default)]
    pub logs: Vec<AutomationRunLogDto>,
    pub created_at: String,
    pub updated_at: String,
}

impl AutomationRunDto {
    pub fn from_record(rec: AutomationRunRecord, logs: Vec<AutomationRunLogDto>) -> Self {
        let pending_gate = rec
            .pending_gate
            .and_then(|v| serde_json::from_value::<PendingGateInfo>(v).ok());
        Self {
            id: rec.id,
            workspace_id: rec.workspace_id,
            workflow_id: rec.workflow_id,
            browser_id: rec.browser_id,
            name: rec.name,
            status: rec.status,
            pending_gate,
            logs,
            created_at: rec.created_at,
            updated_at: rec.updated_at,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AutomationRunListResponse {
    pub runs: Vec<AutomationRunDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApproveRunRequest {
    pub workspace_id: String,
    /// Accepted values: "allow" or "block".
    pub decision: String,
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SelfHealRequest {
    pub workspace_id: String,
    pub step_id: String,
    #[serde(default)]
    pub browser_id: Option<String>,
    #[serde(default)]
    pub hint: Option<String>,
    #[serde(default)]
    pub proposed_selector: Option<String>,
    #[serde(default)]
    pub proposed_fallbacks: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceQuery {
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
}

#[derive(Debug, Clone, Deserialize, IntoParams, ToSchema)]
#[into_params(parameter_in = Query)]
pub struct WorkspacePathQuery {
    #[serde(rename = "workspaceId")]
    pub workspace_id: String,
    #[serde(default)]
    pub limit: Option<i64>,
}

/// Tracks plaintext vault values in memory for the current run so logs and SSE stay leak-free.
#[derive(Default)]
pub struct RunSecretMasker {
    secrets: Vec<String>,
}

impl RunSecretMasker {
    pub fn record_secret(&mut self, secret: &str) {
        let trimmed = secret.trim();
        if !trimmed.is_empty() && !self.secrets.iter().any(|s| s == trimmed) {
            self.secrets.push(trimmed.to_string());
        }
    }

    pub fn mask(&self, raw: &str) -> String {
        let mut out = mask_vault_refs(raw);
        for secret in &self.secrets {
            if !secret.is_empty() {
                out = out.replace(secret, "vault://***");
            }
        }
        out
    }
}

/// Replaces explicit `vault://<key>` expressions with `vault://***` before logging.
pub fn mask_vault_refs(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(idx) = rest.find("vault://") {
        out.push_str(&rest[..idx]);
        out.push_str("vault://***");
        let after = &rest[idx + "vault://".len()..];
        let key_end = after
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-' && c != '.')
            .unwrap_or(after.len());
        rest = &after[key_end..];
    }
    out.push_str(rest);
    out
}

/// Renders `{{param}}` placeholders from a parameter map.
pub fn render_template(template: &str, params: &BTreeMap<String, String>) -> String {
    let mut out = template.to_string();
    for (k, v) in params {
        let needle = format!("{{{{{}}}}}", k.trim());
        out = out.replace(&needle, v);
    }
    out
}

/// Resolves a step value just-in-time before CDP typing; decrypts `vault://<key>` strictly in memory.
pub fn resolve_step_input_value(
    template: &str,
    params: &BTreeMap<String, String>,
    secret_store: &SecretStore,
    masker: &mut RunSecretMasker,
) -> Result<(String, bool), String> {
    let rendered = render_template(template, params);
    if let Some(secret_key) = rendered.strip_prefix("vault://") {
        let key_trimmed = secret_key.trim();
        if key_trimmed.is_empty() {
            return Err("Empty vault:// secret key reference".to_string());
        }
        let secret_val = secret_store
            .get(key_trimmed)?
            .ok_or_else(|| format!("Secret 'vault://{key_trimmed}' not found in local vault"))?;
        masker.record_secret(&secret_val);
        return Ok((secret_val, true));
    }

    if let Some(secret_key) = rendered
        .strip_prefix("{{secrets.")
        .and_then(|s| s.strip_suffix("}}"))
    {
        let key_trimmed = secret_key.trim();
        let secret_val = secret_store
            .get(key_trimmed)?
            .ok_or_else(|| format!("Secret 'vault://{key_trimmed}' not found in local vault"))?;
        masker.record_secret(&secret_val);
        return Ok((secret_val, true));
    }

    Ok((rendered, false))
}

pub fn gate_payload_json(gate: &PendingGateInfo) -> Value {
    serde_json::to_value(gate).unwrap_or_else(|_| json!({}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_masker_masks_vault_refs_and_decrypted_plaintext() {
        let dir = std::env::temp_dir().join(format!(
            "operon_vault_mask_test_{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let hex_key = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
        std::fs::write(dir.join(crate::core::secrets::FILE_SECRET_KEY), hex_key).unwrap();

        let store = SecretStore::with_dir(dir.clone());
        store.set("fb_pass", "UltraSecret!123").unwrap();

        let mut masker = RunSecretMasker::default();
        let params = BTreeMap::from([("secret_ref".to_string(), "vault://fb_pass".to_string())]);
        let (val, is_secret) =
            resolve_step_input_value("{{secret_ref}}", &params, &store, &mut masker).unwrap();

        assert!(is_secret);
        assert_eq!(val, "UltraSecret!123");

        let log_line = masker.mask("Typed vault://fb_pass value UltraSecret!123 into #pass");
        assert!(!log_line.contains("UltraSecret!123"));
        assert!(!log_line.contains("fb_pass"));
        assert_eq!(log_line, "Typed vault://*** value vault://*** into #pass");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
