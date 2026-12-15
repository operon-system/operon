use serde_json::json;

use crate::config::AppConfig;

pub async fn execute_status() -> Result<String, String> {
    let config = AppConfig::load();

    // 1. Local Gateway
    let host = std::env::var(crate::constants::ENV_GATEWAY_HOST)
        .unwrap_or_else(|_| crate::constants::DEFAULT_HOST.to_string());
    let port = std::env::var(crate::constants::ENV_GATEWAY_PORT)
        .unwrap_or_else(|_| config.server_port.to_string());
    let gateway_url = format!("http://{}:{}", host, port);
    let health_url = format!("{}/api/v1/health", gateway_url);

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(500))
        .build()
        .map_err(|e| e.to_string())?;

    let worker_reachable = match client.get(&health_url).send().await {
        Ok(res) => res.status().is_success(),
        Err(_) => false,
    };

    let worker_info = json!({
        "reachable": worker_reachable,
        "endpoint": gateway_url,
        "port": port
    });

    // 2. Browser
    let browser_status = crate::core::browser::resolver::get_runtime_status();
    let browser_info = json!({
        "installed": browser_status.installed,
        "executable_path": browser_status.executable_path,
        "pinned_version": browser_status.pinned_version,
        "platform": browser_status.platform,
        "size_mb": browser_status.size_mb
    });

    let result = json!({
        "ecosystem": "operon",
        "mode": "local",
        "gateway": worker_info,
        "browser": browser_info
    });

    Ok(serde_json::to_string_pretty(&result).unwrap_or_default())
}

pub async fn execute_browser_status() -> Result<String, String> {
    let browser_status = crate::core::browser::resolver::get_runtime_status();
    let res = json!({
        "installed": browser_status.installed,
        "executable_path": browser_status.executable_path,
        "pinned_version": browser_status.pinned_version,
        "platform": browser_status.platform,
        "size_mb": browser_status.size_mb
    });
    Ok(serde_json::to_string_pretty(&res).unwrap_or_default())
}
