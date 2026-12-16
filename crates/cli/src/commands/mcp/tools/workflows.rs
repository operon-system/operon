use crate::commands::browser::{
    active_gateway_base_url, encode_query_component, gateway_request_json,
};
use serde_json::{Value, json};

fn require_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Missing required string argument '{key}'"))
}

async fn call_gateway(
    method: reqwest::Method,
    path: &str,
    body: Option<Value>,
) -> Result<Value, String> {
    let base_url = active_gateway_base_url().await.ok_or_else(|| {
        "Local gateway is not running on port 8765. Start it with 'opn gateway start'.".to_string()
    })?;
    gateway_request_json(&base_url, 60, method, path, body).await
}

fn text_blocks(val: &Value) -> Result<Vec<Value>, String> {
    let text = serde_json::to_string_pretty(val).map_err(|e| e.to_string())?;
    Ok(vec![json!({ "type": "text", "text": text })])
}

pub fn is_workflow_mcp_tool(name: &str) -> bool {
    matches!(
        name,
        "workflow_block_list"
            | "workflow_block_draft"
            | "workflow_list"
            | "workflow_run"
            | "workflow_run_status"
            | "workflow_run_approve"
    )
}

pub async fn run_workflow_mcp_tool(name: &str, args: &Value) -> Result<Vec<Value>, String> {
    match name {
        "workflow_block_list" => {
            let ws = encode_query_component(require_str(args, "workspaceId")?);
            let res = call_gateway(
                reqwest::Method::GET,
                &format!("/api/v1/automation/blocks?workspaceId={ws}"),
                None,
            )
            .await?;
            text_blocks(&res)
        }
        "workflow_block_draft" => {
            let ws = require_str(args, "workspaceId")?;
            let prompt = require_str(args, "prompt")?;
            let target_url = args.get("targetUrl").and_then(|v| v.as_str());
            let res = call_gateway(
                reqwest::Method::POST,
                "/api/v1/automation/blocks/draft-from-prompt",
                Some(json!({
                    "workspaceId": ws,
                    "prompt": prompt,
                    "targetUrl": target_url,
                })),
            )
            .await?;
            text_blocks(&res)
        }
        "workflow_list" => {
            let ws = encode_query_component(require_str(args, "workspaceId")?);
            let res = call_gateway(
                reqwest::Method::GET,
                &format!("/api/v1/automation/workflows?workspaceId={ws}"),
                None,
            )
            .await?;
            text_blocks(&res)
        }
        "workflow_run" => {
            let ws = require_str(args, "workspaceId")?;
            let wf_id = encode_query_component(require_str(args, "workflowId")?);
            let browser_ids = args
                .get("browserIds")
                .and_then(|v| v.as_array())
                .cloned()
                .ok_or_else(|| "Missing required array argument 'browserIds'".to_string())?;
            let params = args.get("params").cloned().unwrap_or_else(|| json!({}));
            let headless = args.get("headless").and_then(|v| v.as_bool());
            let res = call_gateway(
                reqwest::Method::POST,
                &format!("/api/v1/automation/workflows/{wf_id}/run"),
                Some(json!({
                    "workspaceId": ws,
                    "browserIds": browser_ids,
                    "params": params,
                    "headless": headless,
                })),
            )
            .await?;
            text_blocks(&res)
        }
        "workflow_run_status" => {
            let ws = encode_query_component(require_str(args, "workspaceId")?);
            let run_id = encode_query_component(require_str(args, "runId")?);
            let res = call_gateway(
                reqwest::Method::GET,
                &format!("/api/v1/automation/runs/{run_id}?workspaceId={ws}"),
                None,
            )
            .await?;
            text_blocks(&res)
        }
        "workflow_run_approve" => {
            let ws = require_str(args, "workspaceId")?;
            let run_id = encode_query_component(require_str(args, "runId")?);
            let decision = require_str(args, "decision")?;
            let reason = args.get("reason").and_then(|v| v.as_str());
            let res = call_gateway(
                reqwest::Method::POST,
                &format!("/api/v1/automation/runs/{run_id}/approve"),
                Some(json!({
                    "workspaceId": ws,
                    "decision": decision,
                    "reason": reason,
                })),
            )
            .await?;
            text_blocks(&res)
        }
        other => Err(format!("Unknown workflow MCP tool '{other}'")),
    }
}
