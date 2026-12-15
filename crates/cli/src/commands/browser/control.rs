use super::{
    active_gateway_base_url, gateway_request_json, encode_query_component, fetch_gateway_browsers,
    resolve_gateway_browser,
};
use base64::Engine;
use serde_json::{Value, json};
use std::path::PathBuf;

async fn resolve_target_id_via_gateway(base_url: &str, query: &str) -> Result<String, String> {
    let entries = fetch_gateway_browsers(base_url)
        .await
        .map_err(|e| format!("Failed to list profiles from gateway: {e}"))?;
    let entry = resolve_gateway_browser(&entries, query)
        .ok_or_else(|| format!("Browser profile '{query}' not found in active workspace"))?;
    Ok(entry.id.clone())
}

async fn require_gateway_and_profile(query: &str) -> Result<(String, String), String> {
    let base_url = active_gateway_base_url().await.ok_or_else(|| {
        "Local gateway is not running. Start it with 'opn gateway start'.".to_string()
    })?;
    let id = resolve_target_id_via_gateway(&base_url, query).await?;
    Ok((base_url, id))
}

pub async fn handle_focus(profile: String) -> Result<(), Box<dyn std::error::Error>> {
    let (base_url, id) = require_gateway_and_profile(&profile).await?;
    let res = gateway_request_json(
        &base_url,
        30,
        reqwest::Method::POST,
        &format!("/api/v1/browsers/{id}/focus"),
        None,
    )
    .await?;
    println!(
        "{}",
        res.get("message")
            .and_then(|v| v.as_str())
            .unwrap_or("Browser window focused")
    );
    Ok(())
}

pub async fn handle_tile(
    ids: Vec<String>,
    minimize: bool,
    columns: Option<u32>,
    rows: Option<u32>,
) -> Result<(), Box<dyn std::error::Error>> {
    let base_url = active_gateway_base_url()
        .await
        .ok_or("Local gateway is not running. Start it with 'opn gateway start'.")?;

    let mut payload = serde_json::Map::new();
    if !ids.is_empty() {
        let entries = fetch_gateway_browsers(&base_url).await?;
        let mut resolved = Vec::with_capacity(ids.len());
        for q in &ids {
            let entry = resolve_gateway_browser(&entries, q)
                .ok_or_else(|| format!("Browser profile '{q}' not found"))?;
            resolved.push(entry.id.clone());
        }
        payload.insert("browserIds".to_string(), json!(resolved));
    }
    if minimize {
        payload.insert("windowState".to_string(), json!("minimized"));
    }
    if let Some(cols) = columns {
        payload.insert("columns".to_string(), json!(cols));
    }
    if let Some(r) = rows {
        payload.insert("rows".to_string(), json!(r));
    }

    let res = gateway_request_json(
        &base_url,
        30,
        reqwest::Method::POST,
        "/api/v1/browsers/grid/tile",
        Some(Value::Object(payload)),
    )
    .await?;
    println!("{}", serde_json::to_string_pretty(&res)?);
    Ok(())
}

pub async fn handle_tabs(profile: String) -> Result<(), Box<dyn std::error::Error>> {
    let (base_url, id) = require_gateway_and_profile(&profile).await?;
    let res = gateway_request_json(
        &base_url,
        30,
        reqwest::Method::GET,
        &format!("/api/v1/browsers/{id}/tabs"),
        None,
    )
    .await?;
    println!("{}", serde_json::to_string_pretty(&res)?);
    Ok(())
}

pub async fn handle_nav(
    profile: String,
    url: Option<String>,
    new_tab: bool,
    reload: bool,
    back: bool,
    forward: bool,
    target_id: Option<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    let (base_url, id) = require_gateway_and_profile(&profile).await?;
    let action = if reload {
        "reload"
    } else if back {
        "back"
    } else if forward {
        "forward"
    } else if new_tab {
        "new_tab"
    } else {
        "goto"
    };
    let mut payload = json!({ "action": action });
    if let Some(u) = url {
        payload["url"] = json!(u);
    }
    if let Some(tid) = target_id {
        payload["targetId"] = json!(tid);
    }
    let res = gateway_request_json(
        &base_url,
        30,
        reqwest::Method::POST,
        &format!("/api/v1/browsers/{id}/tabs"),
        Some(payload),
    )
    .await?;
    println!("{}", serde_json::to_string_pretty(&res)?);
    Ok(())
}

pub async fn handle_screenshot(
    profile: String,
    output: Option<PathBuf>,
    format: String,
    full_page: bool,
    target_id: Option<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    let (base_url, id) = require_gateway_and_profile(&profile).await?;
    let fmt = if format.eq_ignore_ascii_case("png") {
        "png"
    } else {
        "jpeg"
    };
    let mut query_parts = vec![format!("format={fmt}")];
    if full_page {
        query_parts.push("fullPage=true".to_string());
    }
    if let Some(tid) = target_id.filter(|s| !s.trim().is_empty()) {
        query_parts.push(format!("targetId={}", encode_query_component(tid.trim())));
    }
    let path = format!("/api/v1/browsers/{id}/screenshot?{}", query_parts.join("&"));
    let res = gateway_request_json(&base_url, 30, reqwest::Method::GET, &path, None).await?;
    let data_url = res
        .get("dataUrl")
        .and_then(|v| v.as_str())
        .ok_or("Screenshot response missing dataUrl")?;
    let b64 = data_url
        .split_once(',')
        .map(|(_, right)| right)
        .unwrap_or(data_url);
    let bytes = base64::engine::general_purpose::STANDARD.decode(b64)?;

    let out_path = match output {
        Some(p) => p,
        None => {
            let ext = if fmt == "png" { "png" } else { "jpg" };
            let ts = chrono::Utc::now().format("%Y%m%d_%H%M%S");
            PathBuf::from(crate::config::AppConfig::load().data_dir)
                .join("logs")
                .join(format!("screenshot_{id}_{ts}.{ext}"))
        }
    };
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(&out_path, &bytes).await?;
    println!(
        "Saved {} bytes ({}) to {}",
        bytes.len(),
        fmt,
        out_path.display()
    );
    Ok(())
}
