use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

use super::CdpConnection;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenshotCapture {
    pub format: String,
    pub base64: String,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

impl CdpConnection {
    /// Opens a new tab in a running Chromium session via browser CDP.
    pub async fn create_tab(browser_ws_url: &str, url: &str) -> Result<String, String> {
        let conn = Self::connect(browser_ws_url).await?;
        let target = if url.trim().is_empty() {
            "about:blank"
        } else {
            url
        };
        let res = conn
            .send_command("Target.createTarget", serde_json::json!({ "url": target }))
            .await;
        conn.close();
        let val = res?;
        val.get("targetId")
            .and_then(|v| v.as_str())
            .map(ToString::to_string)
            .ok_or_else(|| "CDP Target.createTarget missing targetId".to_string())
    }

    /// Activates an open tab in a running Chromium session.
    pub async fn activate_tab(browser_ws_url: &str, target_id: &str) -> Result<(), String> {
        let conn = Self::connect(browser_ws_url).await?;
        let res = conn
            .send_command(
                "Target.activateTarget",
                serde_json::json!({ "targetId": target_id }),
            )
            .await;
        conn.close();
        res.map(|_| ())
    }

    /// Closes an open tab in a running Chromium session.
    pub async fn close_tab(browser_ws_url: &str, target_id: &str) -> Result<bool, String> {
        let conn = Self::connect(browser_ws_url).await?;
        let res = conn
            .send_command(
                "Target.closeTarget",
                serde_json::json!({ "targetId": target_id }),
            )
            .await;
        conn.close();
        let val = res?;
        Ok(val.get("success").and_then(|v| v.as_bool()).unwrap_or(true))
    }

    /// Runs a navigation action (`goto`, `reload`, `back`, `forward`) on a target page tab.
    pub async fn navigate_page_tab(
        page_ws_url: &str,
        action: &str,
        url: Option<&str>,
    ) -> Result<String, String> {
        let conn = Self::connect(page_ws_url).await?;
        let _ = conn
            .send_command("Page.enable", serde_json::json!({}))
            .await;
        let outcome = match action {
            "goto" => {
                let target_url = url
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "URL is required for navigation".to_string())?;
                conn.send_command("Page.navigate", serde_json::json!({ "url": target_url }))
                    .await
                    .map(|_| target_url.to_string())
            }
            "reload" => {
                let res = conn
                    .send_command("Page.reload", serde_json::json!({}))
                    .await
                    .map(|_| "reloaded".to_string());
                if res.is_ok() {
                    let deadline = std::time::Instant::now() + Duration::from_millis(2_000);
                    tokio::time::sleep(Duration::from_millis(120)).await;
                    while std::time::Instant::now() < deadline {
                        if let Ok(state) = conn
                            .send_command(
                                "Runtime.evaluate",
                                serde_json::json!({
                                    "expression": "document.readyState",
                                    "returnByValue": true
                                }),
                            )
                            .await
                            && state.pointer("/result/value").and_then(|v| v.as_str())
                                == Some("complete")
                        {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(80)).await;
                    }
                }
                res
            }
            "back" => conn
                .send_command(
                    "Runtime.evaluate",
                    serde_json::json!({ "expression": "window.history.back()" }),
                )
                .await
                .map(|_| "back".to_string()),
            "forward" => conn
                .send_command(
                    "Runtime.evaluate",
                    serde_json::json!({ "expression": "window.history.forward()" }),
                )
                .await
                .map(|_| "forward".to_string()),
            other => Err(format!("Unsupported navigation action '{other}'")),
        };
        conn.close();
        outcome
    }

    /// Captures a live screenshot (`jpeg` or `png`) of a target page tab over CDP.
    pub async fn capture_page_screenshot(
        page_ws_url: &str,
        format: &str,
        quality: Option<u8>,
        full_page: bool,
    ) -> Result<ScreenshotCapture, String> {
        let fmt = if format.eq_ignore_ascii_case("png") {
            "png"
        } else {
            "jpeg"
        };
        let conn = Self::connect(page_ws_url).await?;
        let _ = conn.send_command("Page.enable", Value::Null).await;
        let _ = conn.send_command("Page.bringToFront", Value::Null).await;
        let mut width = None;
        let mut height = None;

        let mut params = serde_json::json!({
            "format": fmt,
            "fromSurface": true,
            "optimizeForSpeed": false,
        });
        if fmt == "jpeg" {
            params["quality"] = serde_json::json!(quality.unwrap_or(75).clamp(10, 100));
        }
        if let Ok(metrics) = conn
            .send_command("Page.getLayoutMetrics", Value::Null)
            .await
        {
            let size = if full_page {
                metrics
                    .get("contentSize")
                    .or_else(|| metrics.get("cssContentSize"))
            } else {
                metrics
                    .get("layoutViewport")
                    .or_else(|| metrics.get("cssLayoutViewport"))
            };
            width = size
                .and_then(|s| s.get("width").or_else(|| s.get("clientWidth")))
                .and_then(|v| v.as_f64())
                .map(|v| v.round().max(1.0) as u32);
            height = size
                .and_then(|s| s.get("height").or_else(|| s.get("clientHeight")))
                .and_then(|v| v.as_f64())
                .map(|v| v.round().max(1.0) as u32);
        }
        if full_page {
            params["captureBeyondViewport"] = serde_json::json!(true);
        }

        let res = conn.send_command("Page.captureScreenshot", params).await;
        conn.close();
        let payload = res?;
        let base64 = payload
            .get("data")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "CDP Page.captureScreenshot returned empty image data".to_string())?
            .to_string();

        Ok(ScreenshotCapture {
            format: fmt.to_string(),
            base64,
            width,
            height,
        })
    }

    /// Clears origin cache and web storage (`storageTypes`) via CDP `Storage.clearDataForOrigin`.
    pub async fn clear_page_storage(
        page_ws_url: &str,
        origin_override: Option<&str>,
        storage_types: &str,
    ) -> Result<String, String> {
        let conn = Self::connect(page_ws_url).await?;
        let origin =
            if let Some(explicit) = origin_override.map(str::trim).filter(|s| !s.is_empty()) {
                explicit.to_string()
            } else {
                let eval = conn
                    .send_command(
                        "Runtime.evaluate",
                        serde_json::json!({
                            "expression": "window.location.origin",
                            "returnByValue": true
                        }),
                    )
                    .await;
                match eval {
                    Ok(v) => v
                        .pointer("/result/value")
                        .and_then(|val| val.as_str())
                        .unwrap_or_default()
                        .to_string(),
                    Err(err) => {
                        conn.close();
                        return Err(err);
                    }
                }
            };

        if !origin.starts_with("http://") && !origin.starts_with("https://") {
            conn.close();
            return Err("Active tab does not have an HTTP(S) origin to clear".to_string());
        }

        let res = conn
            .send_command(
                "Storage.clearDataForOrigin",
                serde_json::json!({
                    "origin": origin,
                    "storageTypes": storage_types,
                }),
            )
            .await;
        conn.close();
        res.map(|_| origin)
    }

    /// Evaluates JavaScript strictly inside a CDP Isolated World with a hard timeout.
    pub async fn evaluate_page_isolated(
        page_ws_url: &str,
        script: &str,
        timeout_ms: u64,
    ) -> Result<Value, String> {
        let conn = Self::connect(page_ws_url).await?;
        let stealth = crate::cdp::stealth::StealthEngine::new(Arc::clone(&conn));
        let bounded = tokio::time::timeout(
            Duration::from_millis(timeout_ms.clamp(250, 30_000)),
            stealth.evaluate_isolated(script),
        )
        .await;
        conn.close();
        match bounded {
            Ok(inner) => inner,
            Err(_) => Err(format!("Script evaluation timed out after {timeout_ms}ms")),
        }
    }
}
