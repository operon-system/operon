use serde::{Deserialize, Serialize};
use sha2::Digest;
use std::path::{Path, PathBuf};

use super::client::fetch_bytes_with_fallback;
use super::types::{GITHUB_REPO, is_newer_version};

const CONSOLE_LATEST_BASE: &str =
    "https://raw.githubusercontent.com/operon-system/operon/release-state/updates";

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
    std::fs::write(meta_path, bytes)
}

pub fn validate_release_channel(channel: &str) -> Result<(), Box<dyn std::error::Error>> {
    if !matches!(channel, "stable" | "beta" | "nightly") {
        return Err(
            format!("Unsupported release channel '{channel}' (use stable|beta|nightly)").into(),
        );
    }
    Ok(())
}

pub async fn fetch_console_manifest(
    channel: &str,
    installed_version: Option<&str>,
    target_ready: bool,
) -> Result<RemoteManifestCheck, Box<dyn std::error::Error>> {
    validate_release_channel(channel)?;

    let feed_url = format!("{CONSOLE_LATEST_BASE}/{channel}/latest.json");
    let latest_bytes = fetch_bytes_with_fallback(&feed_url, 30).await?;
    let latest_version = parse_latest_version(&latest_bytes)?;

    if let Some(cur) = installed_version
        && target_ready
        && !is_newer_version(cur, &latest_version)
    {
        return Ok(RemoteManifestCheck::UpToDate(latest_version));
    }

    let manifest_url = format!(
        "https://github.com/{GITHUB_REPO}/releases/download/console-v{latest_version}/release-manifest.json"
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
