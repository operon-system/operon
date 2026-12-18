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

pub fn is_quiz_mcp_tool(name: &str) -> bool {
    matches!(name, "quiz_list" | "quiz_save" | "quiz_mistakes")
}

pub async fn execute_quiz_tool(name: &str, args: &Value) -> Result<Vec<Value>, String> {
    match name {
        "quiz_list" => {
            let mut params = Vec::new();
            if let Some(ws) = args.get("workspaceId").and_then(|v| v.as_str())
                && !ws.trim().is_empty()
            {
                params.push(format!("workspaceId={}", encode_query_component(ws.trim())));
            }
            if let Some(q) = args.get("search").and_then(|v| v.as_str())
                && !q.trim().is_empty()
            {
                params.push(format!("search={}", encode_query_component(q.trim())));
            }
            let path = if params.is_empty() {
                "/api/v1/quizzes".to_string()
            } else {
                format!("/api/v1/quizzes?{}", params.join("&"))
            };
            text_blocks(&call_gateway(reqwest::Method::GET, &path, None).await?)
        }
        "quiz_save" => {
            let _ = require_str(args, "title")?;
            let questions = args
                .get("questions")
                .and_then(|v| v.as_array())
                .filter(|arr| !arr.is_empty())
                .ok_or_else(|| "Missing non-empty 'questions' array".to_string())?;
            let mut payload = args.clone();
            if let Some(obj) = payload.as_object_mut() {
                obj.entry("source").or_insert_with(|| json!("mcp"));
                let _ = questions.len();
            }
            text_blocks(
                &call_gateway(reqwest::Method::POST, "/api/v1/quizzes", Some(payload)).await?,
            )
        }
        "quiz_mistakes" => {
            let quiz_id = require_str(args, "quizId")?;
            let path = format!(
                "/api/v1/quizzes/{}/mistakes",
                encode_query_component(quiz_id)
            );
            text_blocks(&call_gateway(reqwest::Method::GET, &path, None).await?)
        }
        other => Err(format!("Unsupported MCP quiz tool: {other}")),
    }
}
