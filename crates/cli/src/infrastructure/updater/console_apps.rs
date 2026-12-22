use serde::{Deserialize, Serialize};
use sha2::Digest;
use std::path::{Path, PathBuf};

use super::client::fetch_bytes_with_fallback;
use super::types::is_newer_version;
use crate::constants::endpoints::CONSOLE_GITHUB_REPO;

fn console_latest_base() -> String {
    format!("https://raw.githubusercontent.com/{CONSOLE_GITHUB_REPO}/release-state/updates")
}

fn console_artifact_url_prefix() -> String {
    format!("https://github.com/{CONSOLE_GITHUB_REPO}/releases/download/")
}

pub fn validate_console_artifact_url(url: &str) -> Result<(), String> {
    let trimmed = url.trim();
    let prefix = console_artifact_url_prefix();
    if trimmed.starts_with(&prefix) {
        Ok(())
    } else {
        Err(format!(
            "Blocked console artifact URL outside {prefix}: {trimmed}"
        ))
    }
}

#[derive(Debug, Deserialize)]
struct LatestConsoleManifest {
    version: String,
}

#[derive(Debug, Deserialize)]
pub struct ReleaseManifest {
    pub version: String,
    pub artifacts: Vec<ReleaseArtifact>,
}

#[derive(Debug, Deserialize)]
pub struct ReleaseArtifact {
    pub name: String,
    pub kind: String,
    pub platform: String,
    pub sha256: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InstalledAppMeta {
    pub version: String,
    pub channel: String,
}

#[derive(Debug, Clone)]
pub enum AppInstallOutcome {
    UpToDate(String),
    Installed { version: String, path: PathBuf },
}

pub enum RemoteManifestCheck {
    UpToDate(String),
    UpdateAvailable {
        version: String,
        manifest: ReleaseManifest,
    },
}

pub fn parse_latest_version(bytes: &[u8]) -> Result<String, String> {
    let parsed: LatestConsoleManifest =
        serde_json::from_slice(bytes).map_err(|e| format!("Invalid latest.json: {e}"))?;
    let version = parsed.version.trim();
    if version.is_empty() {
        return Err("latest.json missing version field".to_string());
    }
    Ok(version.to_string())
}

pub fn read_installed_app_meta(meta_path: &Path) -> Option<InstalledAppMeta> {
    let raw = std::fs::read_to_string(meta_path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn write_installed_app_meta(
    meta_path: &Path,
    version: &str,
    channel: &str,
) -> std::io::Result<()> {
    let meta = InstalledAppMeta {
        version: version.to_string(),
        channel: channel.to_string(),
    };
    let bytes = serde_json::to_vec_pretty(&meta).map_err(std::io::Error::other)?;
    let tmp_path = meta_path.with_extension("json.tmp");
    std::fs::write(&tmp_path, bytes)?;
    std::fs::rename(&tmp_path, meta_path)
}

pub fn validate_release_channel(channel: &str) -> Result<(), Box<dyn std::error::Error>> {
    if !matches!(channel, "stable" | "beta" | "nightly") {
        return Err(
            format!("Unsupported release channel '{channel}' (use stable|beta|nightly)").into(),
        );
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
struct GitHubReleaseSummary {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

pub fn parse_console_version_from_releases(bytes: &[u8], channel: &str) -> Result<String, String> {
    let releases: Vec<GitHubReleaseSummary> = serde_json::from_slice(bytes)
        .map_err(|e| format!("Invalid GitHub releases payload: {e}"))?;
    let matched = releases
        .into_iter()
        .find(|r| {
            if r.draft || !r.tag_name.starts_with("console-v") {
                return false;
            }
            let ver = r.tag_name.trim_start_matches("console-v").trim();
            if ver.is_empty() {
                return false;
            }
            match channel {
                "stable" => !r.prerelease,
                "beta" => !r.prerelease || !ver.contains("-nightly."),
                "nightly" => true,
                _ => false,
            }
        })
        .ok_or_else(|| format!("No console release found for channel '{channel}'"))?;

    let ver = matched.tag_name.trim_start_matches("console-v").trim();
    if ver.is_empty() {
        return Err("Empty console release tag version".to_string());
    }
    Ok(ver.to_string())
}

pub async fn fetch_console_manifest(
    channel: &str,
    installed_version: Option<&str>,
    target_ready: bool,
) -> Result<RemoteManifestCheck, Box<dyn std::error::Error>> {
    validate_release_channel(channel)?;

    let feed_url = format!("{}/{channel}/latest.json", console_latest_base());
    let latest_version = match fetch_bytes_with_fallback(&feed_url, 15).await {
        Ok(latest_bytes) => parse_latest_version(&latest_bytes)?,
        Err(raw_err) => {
            // Fallback to GitHub Releases API when raw.githubusercontent.com is blocked by ISP or firewall.
            let releases_url =
                format!("https://api.github.com/repos/{CONSOLE_GITHUB_REPO}/releases?per_page=30");
            let releases_bytes =
                fetch_bytes_with_fallback(&releases_url, 20)
                    .await
                    .map_err(|api_err| {
                        format!(
                            "{raw_err}\nFallback via GitHub Releases API also failed: {api_err}"
                        )
                    })?;
            parse_console_version_from_releases(&releases_bytes, channel)?
        }
    };

    if let Some(cur) = installed_version
        && target_ready
        && !is_newer_version(cur, &latest_version)
    {
        return Ok(RemoteManifestCheck::UpToDate(latest_version));
    }

    let manifest_url = format!(
        "https://github.com/{CONSOLE_GITHUB_REPO}/releases/download/console-v{latest_version}/release-manifest.json"
    );
    let manifest_bytes = fetch_bytes_with_fallback(&manifest_url, 30).await?;
    let manifest: ReleaseManifest = serde_json::from_slice(&manifest_bytes)?;
    Ok(RemoteManifestCheck::UpdateAvailable {
        version: latest_version,
        manifest,
    })
}

pub async fn download_verified_artifact(
    artifact: &ReleaseArtifact,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    validate_console_artifact_url(&artifact.url)?;
    let bytes = fetch_bytes_with_fallback(&artifact.url, 180).await?;
    let actual_sha = hex::encode(sha2::Sha256::digest(&bytes));
    if !actual_sha.eq_ignore_ascii_case(&artifact.sha256) {
        return Err(format!(
            "SHA256 mismatch for {}: expected {}, got {}",
            artifact.name, artifact.sha256, actual_sha
        )
        .into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn console_feed_targets_console_repository() {
        assert_eq!(CONSOLE_GITHUB_REPO, "operon-system/console");
        assert!(console_latest_base().contains(CONSOLE_GITHUB_REPO));
        assert!(console_artifact_url_prefix().contains(CONSOLE_GITHUB_REPO));
    }

    #[test]
    fn parses_console_release_fallback_by_channel() {
        let payload = br#"[
            {"tag_name":"core-v1.2.6","draft":false,"prerelease":false},
            {"tag_name":"console-v5.9.1-nightly.4.1","draft":false,"prerelease":true},
            {"tag_name":"console-v5.9.0-beta.1","draft":false,"prerelease":true},
            {"tag_name":"console-v5.8.1","draft":false,"prerelease":false}
        ]"#;
        assert_eq!(
            parse_console_version_from_releases(payload, "stable").unwrap(),
            "5.8.1"
        );
        assert_eq!(
            parse_console_version_from_releases(payload, "beta").unwrap(),
            "5.9.0-beta.1"
        );
        assert_eq!(
            parse_console_version_from_releases(payload, "nightly").unwrap(),
            "5.9.1-nightly.4.1"
        );
    }

    #[test]
    fn validates_console_artifact_url_allowlist() {
        assert!(
            validate_console_artifact_url(
                "https://github.com/operon-system/console/releases/download/console-v0.1.3/Operon-0.1.3-web.zip"
            )
            .is_ok()
        );
        assert!(
            validate_console_artifact_url(
                "http://github.com/operon-system/console/releases/download/console-v0.1.3/Operon-0.1.3-web.zip"
            )
            .is_err()
        );
        assert!(
            validate_console_artifact_url(
                "https://evil.example/operon-system/console/releases/download/console-v0.1.3/Operon-0.1.3-web.zip"
            )
            .is_err()
        );
        assert!(
            validate_console_artifact_url(
                "https://github.com/operon-system/operon/releases/download/console-v0.1.3/Operon-0.1.3-web.zip"
            )
            .is_err()
        );
    }
}
