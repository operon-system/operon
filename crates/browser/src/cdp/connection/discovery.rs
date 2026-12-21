use serde::{Deserialize, Serialize};
use std::time::Duration;

use super::CdpConnection;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageTabInfo {
    pub id: String,
    pub title: String,
    pub url: String,
    pub ws_debugger_url: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct TargetInfo {
    pub id: Option<String>,
    pub title: Option<String>,
    #[serde(rename = "type")]
    pub target_type: Option<String>,
    pub url: Option<String>,
    #[serde(rename = "webSocketDebuggerUrl")]
    pub ws_debugger_url: Option<String>,
}

impl CdpConnection {
    /// Checks if a local TCP port is available for binding.
    pub fn is_port_available(port: u16) -> bool {
        std::net::TcpListener::bind(("127.0.0.1", port)).is_ok()
    }

    /// Dynamically binds to port 0 to allocate an ephemeral free port from the OS.
    pub fn allocate_free_port() -> Result<u16, String> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0")
            .map_err(|e| format!("Failed to bind ephemeral listener: {}", e))?;
        let port = listener
            .local_addr()
            .map_err(|e| format!("Failed to get local port: {}", e))?
            .port();
        drop(listener);
        Ok(port)
    }

    /// Reads Chromium's DevToolsActivePort file from user-data-dir.
    pub async fn read_active_port(
        user_data_dir: &std::path::Path,
    ) -> Result<(u16, String), String> {
        let file_path = user_data_dir.join("DevToolsActivePort");
        let content = tokio::fs::read_to_string(&file_path)
            .await
            .map_err(|e| format!("Failed to read {}: {}", file_path.display(), e))?;

        let mut lines = content.lines();
        let port_str = lines
            .next()
            .ok_or_else(|| "DevToolsActivePort is missing port line".to_string())?
            .trim();
        let ws_path = lines
            .next()
            .ok_or_else(|| "DevToolsActivePort is missing browser ws_path line".to_string())?
            .trim()
            .to_string();

        let port = port_str
            .parse::<u16>()
            .map_err(|e| format!("Invalid port in DevToolsActivePort ('{}'): {}", port_str, e))?;

        Ok((port, ws_path))
    }

    /// Polls user-data-dir for DevToolsActivePort up to the specified timeout.
    pub async fn wait_active_port(
        user_data_dir: &std::path::Path,
        timeout: Duration,
    ) -> Result<(u16, String), String> {
        let start = std::time::Instant::now();
        while start.elapsed() < timeout {
            if let Ok(res) = Self::read_active_port(user_data_dir).await {
                return Ok(res);
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        Err(format!(
            "Timeout waiting for DevToolsActivePort in '{}' after {:?}",
            user_data_dir.display(),
            timeout
        ))
    }

    /// Lists active 'page' targets from Chromium debugging port HTTP API.
    pub async fn list_page_targets(port: u16) -> Result<Vec<TargetInfo>, String> {
        static CDP_HTTP_CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
        let client = CDP_HTTP_CLIENT.get_or_init(|| {
            reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_millis(250))
                .build()
                .unwrap_or_else(|_| reqwest::Client::new())
        });
        let endpoint = format!("http://127.0.0.1:{}/json/list", port);
        let resp = client.get(&endpoint).send().await.map_err(|e| {
            format!(
                "Failed to query Chromium debug endpoint at {}: {}",
                endpoint, e
            )
        })?;

        let targets: Vec<TargetInfo> = resp
            .json()
            .await
            .map_err(|e| format!("Failed to parse DevTools targets JSON: {}", e))?;

        Ok(targets
            .into_iter()
            .filter(|t| t.target_type.as_deref() == Some("page"))
            .collect())
    }

    /// Lists open Chromium page tabs in normalized form.
    pub async fn list_tabs(port: u16) -> Result<Vec<PageTabInfo>, String> {
        let targets = Self::list_page_targets(port).await?;
        Ok(targets
            .into_iter()
            .filter_map(|t| {
                let id = t.id?;
                Some(PageTabInfo {
                    id,
                    title: t.title.unwrap_or_default(),
                    url: t.url.unwrap_or_default(),
                    ws_debugger_url: t.ws_debugger_url,
                })
            })
            .collect())
    }

    /// Resolves the page WebSocket debugger URL for an explicit `target_id` or the primary page tab.
    pub async fn resolve_page_ws_url(
        port: u16,
        target_id: Option<&str>,
    ) -> Result<(String, String), String> {
        let tabs = Self::list_tabs(port).await?;
        let picked = match target_id.filter(|s| !s.trim().is_empty()) {
            Some(tid) => tabs
                .into_iter()
                .find(|t| t.id == tid)
                .ok_or_else(|| format!("Tab target '{tid}' not found"))?,
            None => tabs
                .into_iter()
                .find(|t| t.ws_debugger_url.is_some())
                .ok_or_else(|| "No active page tab found".to_string())?,
        };
        let ws = picked
            .ws_debugger_url
            .ok_or_else(|| format!("Tab '{}' has no WebSocket debugger URL", picked.id))?;
        Ok((picked.id, ws))
    }

    /// Discovers the first active page target with a WebSocket URL.
    pub async fn discover_page_target(port: u16) -> Result<TargetInfo, String> {
        Self::list_page_targets(port)
            .await?
            .into_iter()
            .find(|t| t.ws_debugger_url.is_some())
            .ok_or_else(|| "No active 'page' target with WebSocket URL found".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_allocate_free_port_unique() {
        let p1 = CdpConnection::allocate_free_port().expect("Failed to allocate port 1");
        let p2 = CdpConnection::allocate_free_port().expect("Failed to allocate port 2");
        assert!(p1 > 0);
        assert!(p2 > 0);
    }

    #[test]
    fn test_is_port_available() {
        let port = CdpConnection::allocate_free_port().unwrap();
        assert!(CdpConnection::is_port_available(port));

        let _listener = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
        assert!(!CdpConnection::is_port_available(port));
    }

    #[tokio::test]
    async fn test_read_devtools_active_port() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let temp_dir =
            std::env::temp_dir().join(format!("test_profile_{}_{}", std::process::id(), nonce));
        tokio::fs::create_dir_all(&temp_dir).await.unwrap();

        let active_port_file = temp_dir.join("DevToolsActivePort");
        let sample_content = "54321\r\n/devtools/browser/d9b4b087-3c58-45e6-95fa-e68d29b2bf13\r\n";
        tokio::fs::write(&active_port_file, sample_content)
            .await
            .unwrap();

        let (port, ws_path) = CdpConnection::read_active_port(&temp_dir).await.unwrap();
        assert_eq!(port, 54321);
        assert_eq!(
            ws_path,
            "/devtools/browser/d9b4b087-3c58-45e6-95fa-e68d29b2bf13"
        );

        let _ = tokio::fs::remove_dir_all(&temp_dir).await;
    }
}
