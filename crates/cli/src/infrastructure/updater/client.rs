use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::cache::get_cache_file_path;
use super::types::{
    GITHUB_REPO, MAX_DOWNLOAD_BYTES, UpdateInfo, is_cli_release_tag, is_newer_version,
    normalize_tag,
};

async fn detect_proxy_url() -> Option<String> {
    if let Ok(proxy_url) = std::env::var("ALL_PROXY")
        .or_else(|_| std::env::var("HTTPS_PROXY"))
        .or_else(|_| std::env::var("HTTP_PROXY"))
        .or_else(|_| std::env::var("all_proxy"))
        .or_else(|_| std::env::var("https_proxy"))
        .or_else(|_| std::env::var("http_proxy"))
    {
        let trimmed = proxy_url.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }

    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], 1080));
    if matches!(
        tokio::time::timeout(
            Duration::from_millis(80),
            tokio::net::TcpStream::connect(addr)
        )
        .await,
        Ok(Ok(_))
    ) {
        return Some("socks5://127.0.0.1:1080".to_string());
    }
    None
}

/// Constructs a proxy-aware HTTP client with standard timeouts and User-Agent.
pub async fn create_http_client(timeout_secs: u64) -> Result<reqwest::Client, reqwest::Error> {
    let mut builder = reqwest::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(format!(
            "operon/{} ({}; {})",
            env!("CARGO_PKG_VERSION"),
            std::env::consts::OS,
            std::env::consts::ARCH
        ));

    if let Some(proxy_url) = detect_proxy_url().await
        && let Ok(p) = reqwest::Proxy::all(&proxy_url)
    {
        builder = builder.proxy(p);
    }
    builder.build()
}

/// Fetch URL bytes using `reqwest` first (streaming progress with size cap), falling back to
/// OS-native `curl` when `rustls` cannot verify an enterprise SSL inspection certificate.
pub async fn fetch_bytes_with_progress<F>(
    url: &str,
    timeout_secs: u64,
    mut on_progress: F,
) -> Result<Vec<u8>, String>
where
    F: FnMut(u64, Option<u64>),
{
    use futures::StreamExt;

    let proxy_url = detect_proxy_url().await;
    let reqwest_err: Option<String> = match create_http_client(timeout_secs).await {
        Ok(client) => match client.get(url).send().await {
            Ok(resp) if resp.status().is_success() => {
                let total = resp.content_length();
                if let Some(len) = total
                    && len > MAX_DOWNLOAD_BYTES as u64
                {
                    return Err(format!(
                        "Remote asset exceeds size limit ({len} > {MAX_DOWNLOAD_BYTES} bytes)"
                    ));
                }
                let initial_cap = total.unwrap_or(0).min(1024 * 1024) as usize;
                let mut buf = Vec::with_capacity(initial_cap);
                let mut stream = resp.bytes_stream();
                let mut stream_err: Option<String> = None;
                while let Some(chunk_res) = stream.next().await {
                    match chunk_res {
                        Ok(chunk) => {
                            if buf.len().saturating_add(chunk.len()) > MAX_DOWNLOAD_BYTES {
                                return Err(format!(
                                    "Remote download exceeded size limit ({MAX_DOWNLOAD_BYTES} bytes)"
                                ));
                            }
                            buf.extend_from_slice(&chunk);
                            on_progress(buf.len() as u64, total);
                        }
                        Err(e) => {
                            stream_err = Some(e.to_string());
                            break;
                        }
                    }
                }
                if stream_err.is_none() {
                    return Ok(buf);
                }
                stream_err
            }
            Ok(resp) => Some(format!("HTTP {}", resp.status())),
            Err(e) => Some(e.to_string()),
        },
        Err(e) => Some(e.to_string()),
    };

    let curl_bin = if cfg!(windows) { "curl.exe" } else { "curl" };
    let ua = format!(
        "User-Agent: operon/{} ({}; {})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    );
    let max_time = timeout_secs.to_string();
    let max_filesize = MAX_DOWNLOAD_BYTES.to_string();
    let mut args = vec![
        "-fsSL".to_string(),
        "--max-time".to_string(),
        max_time,
        "--max-filesize".to_string(),
        max_filesize,
        "-H".to_string(),
        ua,
    ];
    if let Some(proxy) = proxy_url {
        args.push("--proxy".to_string());
        args.push(proxy);
    }
    args.push(url.to_string());

    let output = tokio::process::Command::new(curl_bin)
        .args(&args)
        .output()
        .await
        .map_err(|e| format!("Failed to spawn {}: {}", curl_bin, e))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let req_note = reqwest_err
            .map(|e| format!(" (reqwest: {e})"))
            .unwrap_or_default();
        return Err(format!(
            "Failed to fetch {}: {}{}",
            url,
            stderr.trim(),
            req_note
        ));
    }

    if output.stdout.len() > MAX_DOWNLOAD_BYTES {
        return Err(format!(
            "Remote download exceeded size limit ({MAX_DOWNLOAD_BYTES} bytes)"
        ));
    }

    on_progress(output.stdout.len() as u64, Some(output.stdout.len() as u64));
    Ok(output.stdout)
}

/// Fetch URL bytes using `reqwest` first, falling back to OS-native `curl`.
pub async fn fetch_bytes_with_fallback(url: &str, timeout_secs: u64) -> Result<Vec<u8>, String> {
    fetch_bytes_with_progress(url, timeout_secs, |_, _| {}).await
}

/// Pick the latest stable CLI release from a GitHub `/releases` JSON array.
/// Prefers `cli-v*` and falls back to legacy `core-v*` if no `cli-v*` release is present.
pub fn select_latest_cli_release(releases: &[serde_json::Value]) -> Option<&serde_json::Value> {
    let pick_prefix = |prefix: &str| {
        releases.iter().find(|r| {
            let draft = r.get("draft").and_then(|v| v.as_bool()).unwrap_or(false);
            let pre = r
                .get("prerelease")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let tag = r.get("tag_name").and_then(|v| v.as_str()).unwrap_or("");
            !draft && !pre && tag.starts_with(prefix) && is_cli_release_tag(tag)
        })
    };
    pick_prefix("cli-v").or_else(|| pick_prefix("core-v"))
}

/// Query GitHub Releases API once, returning both `UpdateInfo` and the raw release object.
pub async fn fetch_latest_cli_release()
-> Result<(UpdateInfo, serde_json::Value), Box<dyn std::error::Error>> {
    let url = format!(
        "https://api.github.com/repos/{}/releases?per_page=30",
        GITHUB_REPO
    );
    let body_bytes = fetch_bytes_with_fallback(&url, 15).await?;
    let releases: Vec<serde_json::Value> = serde_json::from_slice(&body_bytes)?;
    let selected = select_latest_cli_release(&releases)
        .ok_or("No stable cli-v* (or legacy core-v*) release found on GitHub")?
        .clone();

    let raw_tag = selected
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let latest_clean = normalize_tag(raw_tag).to_string();
    let release_url = selected
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or("https://github.com/operon-system/operon/releases")
        .to_string();

    let current = env!("CARGO_PKG_VERSION").to_string();
    let has_update = is_newer_version(&current, &latest_clean);
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();

    let info = UpdateInfo {
        current_version: current,
        latest_version: latest_clean,
        has_update,
        release_url,
        checked_at: now,
    };

    save_update_cache(&info);
    Ok((info, selected))
}

fn save_update_cache(info: &UpdateInfo) {
    let path = get_cache_file_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(serialized) = serde_json::to_string_pretty(info) {
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, serialized).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

/// Query GitHub API for the latest CLI release and update local cache.
pub async fn check_and_save_latest_version() -> Result<UpdateInfo, Box<dyn std::error::Error>> {
    let (info, _) = fetch_latest_cli_release().await?;
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn select_latest_cli_release_ignores_console_drafts_and_prereleases() {
        let releases = vec![
            json!({ "tag_name": "console-v5.9.0", "draft": false, "prerelease": false }),
            json!({ "tag_name": "cli-v1.4.0-beta.1", "draft": false, "prerelease": true }),
            json!({ "tag_name": "cli-v1.4.0", "draft": true, "prerelease": false }),
            json!({ "tag_name": "cli-v1.3.2", "draft": false, "prerelease": false }),
            json!({ "tag_name": "core-v1.2.9", "draft": false, "prerelease": false }),
        ];
        let picked = select_latest_cli_release(&releases).expect("cli release");
        assert_eq!(picked["tag_name"], "cli-v1.3.2");

        let legacy_only = vec![
            json!({ "tag_name": "console-v5.9.0", "draft": false, "prerelease": false }),
            json!({ "tag_name": "core-v1.2.9", "draft": false, "prerelease": false }),
        ];
        let fallback = select_latest_cli_release(&legacy_only).expect("legacy core release");
        assert_eq!(fallback["tag_name"], "core-v1.2.9");

        let console_only =
            vec![json!({ "tag_name": "console-v5.9.0", "draft": false, "prerelease": false })];
        assert!(select_latest_cli_release(&console_only).is_none());
    }
}
