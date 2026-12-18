use crate::commands::browser::{
    active_gateway_base_url, encode_query_component, gateway_request_json,
};
use crate::core::browser::profile_config::is_valid_id;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

fn require_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("Missing required string argument '{key}'"))
}

fn require_id<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    let raw = require_str(args, key)?;
    if !is_valid_id(raw) {
        return Err(format!("Invalid browser profile ID '{raw}'"));
    }
    Ok(raw)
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

pub fn is_browser_mcp_tool(name: &str) -> bool {
    matches!(
        name,
        "browser_list"
            | "browser_get"
            | "browser_create"
            | "browser_update"
            | "browser_delete"
            | "browser_restore"
            | "browser_launch"
            | "browser_stop"
            | "browser_focus"
            | "browser_tile"
            | "browser_sync"
            | "browser_tabs"
            | "browser_navigate"
            | "browser_screenshot"
            | "browser_evaluate"
            | "browser_clear_storage"
            | "browser_cookies"
            | "browser_check_live"
            | "browser_interact"
    )
}

pub async fn execute_browser_tool(name: &str, args: &Value) -> Result<Vec<Value>, String> {
    match name {
        "browser_list" => {
            let mut params = Vec::new();
            for key in ["workspaceId", "status", "search", "scope", "group"] {
                if let Some(val) = args.get(key).and_then(|v| v.as_str())
                    && !val.trim().is_empty()
                {
                    params.push(format!("{key}={}", encode_query_component(val.trim())));
                }
            }
            let qs = if params.is_empty() {
                String::new()
            } else {
                format!("?{}", params.join("&"))
            };
            let res =
                call_gateway(reqwest::Method::GET, &format!("/api/v1/browsers{qs}"), None).await?;
            text_blocks(&res)
        }
        "browser_get" => {
            let id = require_id(args, "id")?;
            let res = call_gateway(
                reqwest::Method::GET,
                &format!("/api/v1/browsers/{id}"),
                None,
            )
            .await?;
            text_blocks(&res)
        }
        "browser_create" => {
            require_str(args, "name")?;
            let res = call_gateway(
                reqwest::Method::POST,
                "/api/v1/browsers",
                Some(args.clone()),
            )
            .await?;
            text_blocks(&res)
        }
        "browser_update" => {
            let id = require_id(args, "id")?;
            let mut body = args.as_object().cloned().unwrap_or_default();
            body.remove("id");
            let res = call_gateway(
                reqwest::Method::PATCH,
                &format!("/api/v1/browsers/{id}"),
                Some(Value::Object(body)),
            )
            .await?;
            text_blocks(&res)
        }
        "browser_delete" => {
            let id = require_id(args, "id")?;
            let force = args.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
            let permanent = args
                .get("permanent")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let path = format!("/api/v1/browsers/{id}?force={force}&permanent={permanent}");
            let res = call_gateway(reqwest::Method::DELETE, &path, None).await?;
            text_blocks(&res)
        }
        "browser_restore" => {
            let id = require_id(args, "id")?;
            let res = call_gateway(
                reqwest::Method::POST,
                &format!("/api/v1/browsers/{id}/restore"),
                None,
            )
            .await?;
            text_blocks(&res)
        }
        "browser_launch" => {
            let id = require_id(args, "id")?;
            let mut body = args.as_object().cloned().unwrap_or_default();
            body.remove("id");
            let res = call_gateway(
                reqwest::Method::POST,
                &format!("/api/v1/browsers/{id}/session"),
                Some(Value::Object(body)),
            )
            .await?;
            text_blocks(&res)
        }
        "browser_stop" => {
            let id = require_id(args, "id")?;
            let force = args.get("force").and_then(|v| v.as_bool()).unwrap_or(false);
            let res = call_gateway(
                reqwest::Method::DELETE,
                &format!("/api/v1/browsers/{id}/session?force={force}"),
                None,
            )
            .await?;
            text_blocks(&res)
        }
        "browser_focus" => {
            let id = require_id(args, "id")?;
            let res = call_gateway(
                reqwest::Method::POST,
                &format!("/api/v1/browsers/{id}/focus"),
                None,
            )
            .await?;
            text_blocks(&res)
        }
        "browser_tile" => {
            let res = call_gateway(
                reqwest::Method::POST,
                "/api/v1/browsers/grid/tile",
                Some(args.clone()),
            )
            .await?;
            text_blocks(&res)
        }
        "browser_sync" => {
            let action = args
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("status");
            let res = match action {
                "status" => {
                    call_gateway(reqwest::Method::GET, "/api/v1/browsers/sync", None).await?
                }
                "start" => {
                    let mut body = args.as_object().cloned().unwrap_or_default();
                    body.remove("action");
                    call_gateway(
                        reqwest::Method::POST,
                        "/api/v1/browsers/sync/start",
                        Some(Value::Object(body)),
                    )
                    .await?
                }
                "stop" => {
                    call_gateway(reqwest::Method::POST, "/api/v1/browsers/sync/stop", None).await?
                }
                other => {
                    return Err(format!(
                        "Unsupported sync action '{other}'; expected status, start, or stop"
                    ));
                }
            };
            text_blocks(&res)
        }
        "browser_tabs" => {
            let id = require_id(args, "id")?;
            let res = call_gateway(
                reqwest::Method::GET,
                &format!("/api/v1/browsers/{id}/tabs"),
                None,
            )
            .await?;
            text_blocks(&res)
        }
        "browser_navigate" => {
            let id = require_id(args, "id")?;
            let action = args
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("goto");
            let res = match action {
                "activate" => {
                    let tid = require_str(args, "targetId")?;
                    call_gateway(
                        reqwest::Method::POST,
                        &format!(
                            "/api/v1/browsers/{id}/tabs/{}/activate",
                            encode_query_component(tid)
                        ),
                        None,
                    )
                    .await?
                }
                "close" => {
                    let tid = require_str(args, "targetId")?;
                    call_gateway(
                        reqwest::Method::DELETE,
                        &format!("/api/v1/browsers/{id}/tabs/{}", encode_query_component(tid)),
                        None,
                    )
                    .await?
                }
                _ => {
                    let mut body = args.as_object().cloned().unwrap_or_default();
                    body.remove("id");
                    call_gateway(
                        reqwest::Method::POST,
                        &format!("/api/v1/browsers/{id}/tabs"),
                        Some(Value::Object(body)),
                    )
                    .await?
                }
            };
            text_blocks(&res)
        }
        "browser_screenshot" => execute_screenshot_tool(args).await,
        "browser_evaluate" => {
            let id = require_id(args, "id")?;
            require_str(args, "script")?;
            let mut body = args.as_object().cloned().unwrap_or_default();
            body.remove("id");
            let res = call_gateway(
                reqwest::Method::POST,
                &format!("/api/v1/browsers/{id}/evaluate"),
                Some(Value::Object(body)),
            )
            .await?;
            text_blocks(&res)
        }
        "browser_clear_storage" => {
            let id = require_id(args, "id")?;
            let mut body = args.as_object().cloned().unwrap_or_default();
            body.remove("id");
            let res = call_gateway(
                reqwest::Method::POST,
                &format!("/api/v1/browsers/{id}/storage/clear"),
                Some(Value::Object(body)),
            )
            .await?;
            text_blocks(&res)
        }
        "browser_cookies" => {
            let id = require_id(args, "id")?;
            let action = args
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("export");
            let res = match action {
                "export" => {
                    let fmt = args
                        .get("format")
                        .and_then(|v| v.as_str())
                        .unwrap_or("json");
                    call_gateway(
                        reqwest::Method::GET,
                        &format!(
                            "/api/v1/browsers/{id}/cookies?format={}",
                            encode_query_component(fmt)
                        ),
                        None,
                    )
                    .await?
                }
                "import" => {
                    let mut body = args.as_object().cloned().unwrap_or_default();
                    body.remove("id");
                    body.remove("action");
                    call_gateway(
                        reqwest::Method::POST,
                        &format!("/api/v1/browsers/{id}/cookies/import"),
                        Some(Value::Object(body)),
                    )
                    .await?
                }
                other => {
                    return Err(format!(
                        "Unsupported cookie action '{other}'; expected export or import"
                    ));
                }
            };
            text_blocks(&res)
        }
        "browser_check_live" => {
            let mut body = args.as_object().cloned().unwrap_or_default();
            if let Some(ids) = args.get("ids").and_then(|v| v.as_array())
                && !ids.is_empty()
            {
                let res = call_gateway(
                    reqwest::Method::POST,
                    "/api/v1/browsers/batch/live-check",
                    Some(Value::Object(body)),
                )
                .await?;
                text_blocks(&res)
            } else {
                let id = require_id(args, "id")?;
                body.remove("id");
                let res = call_gateway(
                    reqwest::Method::POST,
                    &format!("/api/v1/browsers/{id}/live-check"),
                    Some(Value::Object(body)),
                )
                .await?;
                text_blocks(&res)
            }
        }
        "browser_interact" => execute_interact_tool(args).await,
        other => Err(format!("Unsupported browser MCP tool '{other}'")),
    }
}

async fn execute_screenshot_tool(args: &Value) -> Result<Vec<Value>, String> {
    let id = require_id(args, "id")?;
    let mut query = Vec::new();
    if let Some(fmt) = args.get("format").and_then(|v| v.as_str()) {
        query.push(format!("format={}", encode_query_component(fmt)));
    }
    if let Some(tid) = args.get("targetId").and_then(|v| v.as_str())
        && !tid.trim().is_empty()
    {
        query.push(format!("targetId={}", encode_query_component(tid.trim())));
    }
    if args
        .get("fullPage")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        query.push("fullPage=true".to_string());
    }
    let qs = if query.is_empty() {
        String::new()
    } else {
        format!("?{}", query.join("&"))
    };
    let res = call_gateway(
        reqwest::Method::GET,
        &format!("/api/v1/browsers/{id}/screenshot{qs}"),
        None,
    )
    .await?;

    let data_url = res
        .get("dataUrl")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Screenshot response missing dataUrl".to_string())?;
    let format = res.get("format").and_then(|v| v.as_str()).unwrap_or("jpeg");
    let mime_type = if format == "png" {
        "image/png"
    } else {
        "image/jpeg"
    };
    let raw_b64 = data_url
        .split_once(',')
        .map(|(_, right)| right)
        .unwrap_or(data_url);

    let meta = json!({
        "browserId": res.get("browserId"),
        "targetId": res.get("targetId"),
        "format": format,
        "width": res.get("width"),
        "height": res.get("height"),
        "capturedAt": res.get("capturedAt"),
    });

    Ok(vec![
        json!({
            "type": "image",
            "data": raw_b64,
            "mimeType": mime_type,
        }),
        json!({
            "type": "text",
            "text": serde_json::to_string_pretty(&meta).map_err(|e| e.to_string())?,
        }),
    ])
}

async fn yield_sync_if_involved(profile_id: &str) {
    if let Ok(status) = call_gateway(reqwest::Method::GET, "/api/v1/browsers/sync", None).await
        && status.get("active").and_then(|v| v.as_bool()) == Some(true)
    {
        let is_master = status.get("masterId").and_then(|v| v.as_str()) == Some(profile_id);
        let is_slave = status
            .get("slaveIds")
            .and_then(|v| v.as_array())
            .is_some_and(|arr| arr.iter().any(|s| s.as_str() == Some(profile_id)));
        if is_master || is_slave {
            let _ = call_gateway(reqwest::Method::POST, "/api/v1/browsers/sync/stop", None).await;
        }
    }
}

fn parse_click_coordinates(args: &Value) -> Result<Option<(f64, f64)>, String> {
    let raw_x = args.get("x").filter(|v| !v.is_null());
    let raw_y = args.get("y").filter(|v| !v.is_null());
    match (raw_x, raw_y) {
        (None, None) => Ok(None),
        (Some(vx), Some(vy)) => {
            let x = vx
                .as_f64()
                .filter(|n| n.is_finite() && *n >= 0.0)
                .ok_or_else(|| "Coordinate 'x' must be a non-negative finite number".to_string())?;
            let y = vy
                .as_f64()
                .filter(|n| n.is_finite() && *n >= 0.0)
                .ok_or_else(|| "Coordinate 'y' must be a non-negative finite number".to_string())?;
            Ok(Some((x, y)))
        }
        _ => Err("Both 'x' and 'y' are required when clicking by viewport coordinates".to_string()),
    }
}

async fn run_interact_cdp_action(
    conn: &Arc<browser::CdpConnection>,
    action: &str,
    args: &Value,
) -> Result<Value, String> {
    let stealth = Arc::new(browser::cdp::StealthEngine::new(Arc::clone(conn)));
    let interaction = Arc::new(browser::cdp::HumanInteractionEngine::new(Arc::clone(conn)));
    let element = Arc::new(browser::cdp::ElementEngine::new(stealth));

    match action {
        "click" => {
            if let Some((tx, ty)) = parse_click_coordinates(args)? {
                interaction.click_at(tx, ty).await?;
                Ok(json!({ "status": "success", "action": "click", "x": tx, "y": ty }))
            } else {
                let selector = require_str(args, "selector")?;
                let index = args.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                let bbox = element
                    .wait_for_selector_at(selector, index, Duration::from_secs(10))
                    .await?;
                interaction.click_at(bbox.x, bbox.y).await?;
                Ok(
                    json!({ "status": "success", "action": "click", "selector": selector, "index": index, "x": bbox.x, "y": bbox.y }),
                )
            }
        }
        "type" => {
            let selector = require_str(args, "selector")?;
            let text = args
                .get("text")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "Missing 'text' argument for type action".to_string())?;
            let index = args.get("index").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
            let clear = args.get("clear").and_then(|v| v.as_bool()).unwrap_or(false);
            let bbox = element
                .wait_for_selector_at(selector, index, Duration::from_secs(10))
                .await?;
            interaction.click_at(bbox.x, bbox.y).await?;
            if clear {
                let _ = element
                    .manipulate_form_element(selector, index, "text-field", "", true, None)
                    .await?;
            }
            interaction.type_text(text).await?;
            Ok(
                json!({ "status": "success", "action": "type", "selector": selector, "length": text.len() }),
            )
        }
        "scroll" => {
            let dx = args.get("deltaX").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let dy = args.get("deltaY").and_then(|v| v.as_f64()).unwrap_or(400.0);
            interaction.scroll(dx, dy).await?;
            Ok(json!({ "status": "success", "action": "scroll", "deltaX": dx, "deltaY": dy }))
        }
        "press_key" => {
            let key = require_str(args, "key")?;
            interaction.press_key(key).await?;
            Ok(json!({ "status": "success", "action": "press_key", "key": key }))
        }
        other => Err(format!(
            "Unsupported interact action '{other}'; expected click, type, scroll, or press_key"
        )),
    }
}

async fn execute_interact_tool(args: &Value) -> Result<Vec<Value>, String> {
    let id = require_id(args, "id")?;
    let action = require_str(args, "action")?;

    yield_sync_if_involved(id).await;

    let tabs_res = call_gateway(
        reqwest::Method::GET,
        &format!("/api/v1/browsers/{id}/tabs"),
        None,
    )
    .await?;
    let tabs = tabs_res
        .get("tabs")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "No tabs returned by gateway".to_string())?;
    let requested_tid = args
        .get("targetId")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let picked_tab = match requested_tid {
        Some(tid) => tabs
            .iter()
            .find(|t| t.get("id").and_then(|v| v.as_str()) == Some(tid)),
        None => tabs
            .iter()
            .find(|t| t.get("wsDebuggerUrl").and_then(|v| v.as_str()).is_some()),
    }
    .ok_or_else(|| "No active page tab with WebSocket debugger URL found".to_string())?;

    let page_ws = picked_tab
        .get("wsDebuggerUrl")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Selected tab has no wsDebuggerUrl".to_string())?;

    let conn = browser::CdpConnection::connect(page_ws).await?;
    let outcome = run_interact_cdp_action(&conn, action, args).await;
    conn.close();
    text_blocks(&outcome?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_all_full_permission_browser_tools() {
        for name in [
            "browser_list",
            "browser_get",
            "browser_create",
            "browser_update",
            "browser_delete",
            "browser_restore",
            "browser_launch",
            "browser_stop",
            "browser_focus",
            "browser_tile",
            "browser_sync",
            "browser_tabs",
            "browser_navigate",
            "browser_screenshot",
            "browser_evaluate",
            "browser_clear_storage",
            "browser_cookies",
            "browser_check_live",
            "browser_interact",
        ] {
            assert!(is_browser_mcp_tool(name), "{name} should be recognized");
        }
        assert!(!is_browser_mcp_tool("unknown_tool"));
    }

    #[tokio::test]
    async fn browser_tools_fail_fast_on_missing_required_args() {
        let missing_id = execute_browser_tool("browser_get", &json!({})).await;
        assert!(missing_id.is_err());

        let missing_name = execute_browser_tool("browser_create", &json!({})).await;
        assert!(missing_name.is_err());

        let missing_script = execute_browser_tool("browser_evaluate", &json!({ "id": "p1" })).await;
        assert!(missing_script.is_err());

        let bad_sync = execute_browser_tool("browser_sync", &json!({ "action": "invalid" })).await;
        assert!(bad_sync.is_err());

        let traversal_err = execute_browser_tool("browser_get", &json!({ "id": "../settings" }))
            .await
            .unwrap_err();
        assert!(traversal_err.contains("Invalid browser profile ID"));

        let slash_err = execute_browser_tool("browser_delete", &json!({ "id": "foo/bar" }))
            .await
            .unwrap_err();
        assert!(slash_err.contains("Invalid browser profile ID"));

        assert_eq!(parse_click_coordinates(&json!({})).unwrap(), None);
        assert_eq!(
            parse_click_coordinates(&json!({ "x": 120.5, "y": 240 })).unwrap(),
            Some((120.5, 240.0))
        );
        assert!(parse_click_coordinates(&json!({ "x": 120 })).is_err());
        assert!(parse_click_coordinates(&json!({ "x": -1, "y": 10 })).is_err());
    }
}
