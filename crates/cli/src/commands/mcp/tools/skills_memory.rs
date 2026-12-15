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

pub fn is_skills_memory_mcp_tool(name: &str) -> bool {
    matches!(
        name,
        "skill_list"
            | "skill_get"
            | "skill_save"
            | "chat_recall"
            | "memory_list"
            | "memory_save"
            | "memory_delete"
    )
}

pub async fn execute_skills_memory_tool(name: &str, args: &Value) -> Result<Vec<Value>, String> {
    match name {
        "skill_list" => {
            let mut params = Vec::new();
            for key in ["workspaceId", "q"] {
                if let Some(val) = args.get(key).and_then(|v| v.as_str())
                    && !val.trim().is_empty()
                {
                    params.push(format!("{key}={}", encode_query_component(val.trim())));
                }
            }
            if args.get("enabledOnly").and_then(|v| v.as_bool()) == Some(true) {
                params.push("enabledOnly=true".to_string());
            }
            let path = if params.is_empty() {
                "/api/v1/skills".to_string()
            } else {
                format!("/api/v1/skills?{}", params.join("&"))
            };
            text_blocks(&call_gateway(reqwest::Method::GET, &path, None).await?)
        }
        "skill_get" => {
            let id = require_str(args, "id")?;
            let mut params = vec!["trackUsage=true".to_string()];
            if let Some(ws) = args.get("workspaceId").and_then(|v| v.as_str())
                && !ws.trim().is_empty()
            {
                params.push(format!("workspaceId={}", encode_query_component(ws.trim())));
            }
            let path = format!(
                "/api/v1/skills/{}?{}",
                encode_query_component(id),
                params.join("&")
            );
            text_blocks(&call_gateway(reqwest::Method::GET, &path, None).await?)
        }
        "skill_save" => {
            let _ = require_str(args, "workspaceId")?;
            let _ = require_str(args, "slug")?;
            let _ = require_str(args, "name")?;
            let _ = require_str(args, "body")?;
            text_blocks(
                &call_gateway(reqwest::Method::POST, "/api/v1/skills", Some(args.clone())).await?,
            )
        }
        "chat_recall" => {
            let q = require_str(args, "q")?;
            let mut params = vec![format!("q={}", encode_query_component(q))];
            if let Some(ws) = args.get("workspaceId").and_then(|v| v.as_str())
                && !ws.trim().is_empty()
            {
                params.push(format!("workspaceId={}", encode_query_component(ws.trim())));
            }
            if let Some(limit) = args.get("limit").and_then(|v| v.as_u64()) {
                params.push(format!("limit={limit}"));
            }
            let path = format!("/api/v1/chat/recall?{}", params.join("&"));
            text_blocks(&call_gateway(reqwest::Method::GET, &path, None).await?)
        }
        "memory_list" => {
            let ws = require_str(args, "workspaceId")?;
            let path = format!("/api/v1/memory?workspaceId={}", encode_query_component(ws));
            text_blocks(&call_gateway(reqwest::Method::GET, &path, None).await?)
        }
        "memory_save" => {
            let _ = require_str(args, "workspaceId")?;
            let _ = require_str(args, "content")?;
            text_blocks(
                &call_gateway(reqwest::Method::POST, "/api/v1/memory", Some(args.clone())).await?,
            )
        }
        "memory_delete" => {
            let id = require_str(args, "id")?;
            let path = format!("/api/v1/memory/{}", encode_query_component(id));
            text_blocks(&call_gateway(reqwest::Method::DELETE, &path, None).await?)
        }
        other => Err(format!("Unsupported MCP skills/memory tool: {other}")),
    }
}
