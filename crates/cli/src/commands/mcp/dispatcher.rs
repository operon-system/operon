use serde_json::{Value, json};

use super::protocol::JsonRpcResponse;
use super::tools::{browser, logs, quizzes, skills_memory, status, tree, workflows};

pub async fn handle_tools_call(id: Option<Value>, params: Option<Value>) -> JsonRpcResponse {
    let p = match params {
        Some(v) => v,
        None => {
            return JsonRpcResponse::err(id, -32602, "Invalid params: missing arguments");
        }
    };

    let tool_name = p.get("name").and_then(|v| v.as_str()).unwrap_or("");
    let arguments = p.get("arguments").cloned().unwrap_or(json!({}));

    if browser::is_browser_mcp_tool(tool_name)
        || skills_memory::is_skills_memory_mcp_tool(tool_name)
        || workflows::is_workflow_mcp_tool(tool_name)
        || quizzes::is_quiz_mcp_tool(tool_name)
    {
        let res = if browser::is_browser_mcp_tool(tool_name) {
            browser::execute_browser_tool(tool_name, &arguments).await
        } else if skills_memory::is_skills_memory_mcp_tool(tool_name) {
            skills_memory::execute_skills_memory_tool(tool_name, &arguments).await
        } else if quizzes::is_quiz_mcp_tool(tool_name) {
            quizzes::execute_quiz_tool(tool_name, &arguments).await
        } else {
            workflows::run_workflow_mcp_tool(tool_name, &arguments).await
        };
        return match res {
            Ok(content) => JsonRpcResponse::ok(
                id,
                json!({
                    "content": content,
                    "isError": false
                }),
            ),
            Err(err_msg) => JsonRpcResponse::ok(
                id,
                json!({
                    "content": [{ "type": "text", "text": format!("Error: {err_msg}") }],
                    "isError": true
                }),
            ),
        };
    }

    let call_result = match tool_name {
        "status" => status::execute_status().await,
        "browser_status" => status::execute_browser_status().await,
        "tree" => tree::execute_tree(&arguments).await,
        "logs_read" => logs::execute_logs_read(&arguments).await,
        other => {
            return JsonRpcResponse::err(id, -32601, format!("Tool not found: {}", other));
        }
    };

    match call_result {
        Ok(text_output) => JsonRpcResponse::ok(
            id,
            json!({
                "content": [
                    {
                        "type": "text",
                        "text": text_output
                    }
                ],
                "isError": false
            }),
        ),
        Err(err_msg) => JsonRpcResponse::ok(
            id,
            json!({
                "content": [
                    {
                        "type": "text",
                        "text": format!("Error: {}", err_msg)
                    }
                ],
                "isError": true
            }),
        ),
    }
}
