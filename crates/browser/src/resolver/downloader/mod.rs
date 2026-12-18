mod chromium;
mod stealth;
mod transfer;

use anyhow::Result;
use std::env;

use super::paths::get_runtime_exe_path;
use transfer::to_absolute_path_string;

pub use chromium::{download_chromium_runtime, get_download_url, get_download_urls};
pub use stealth::{
    cancel_driver_download, download_stealth_runtime, download_stealth_runtime_with_progress,
    ensure_stealth_runtime_single_flight, list_active_driver_downloads,
};
#[cfg(test)]
pub(crate) use transfer::verify_expected_sha256;
pub use transfer::{DownloadProgressEvent, classify_driver_error_code, subscribe_driver_downloads};

/// Fast non-downloading check whether the requested runtime executable already exists on disk.
pub fn resolve_installed_runtime_executable_path(runtime_version: Option<&str>) -> Option<String> {
    if let Ok(path) = env::var("CHROME_PATH") {
        let trimmed = path.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }

    if let Some(target_ver) = runtime_version.map(str::trim).filter(|s| !s.is_empty()) {
        let stripped = target_ver.strip_prefix('v').unwrap_or(target_ver);
        let installed = super::detector::list_installed_runtimes();
        if let Some(matched) = installed.into_iter().find(|r| {
            r.version == stripped
                || r.major_version == stripped
                || r.id == target_ver
                || r.id == stripped
                || r.channel.eq_ignore_ascii_case(stripped)
        }) {
            return Some(matched.path);
        }
        return None;
    }

    let cached_exe = get_runtime_exe_path();
    if cached_exe.exists() {
        return Some(to_absolute_path_string(&cached_exe));
    }
    None
}

/// Resolves the executable path of a specific or active antidetect Chromium runtime.
///
/// Priority:
/// 1. `CHROME_PATH` environment variable override (explicit debug/CI binary).
/// 2. Explicit `runtime_version` installed under `~/.operon/browser/runtimes/` (auto-downloads via single-flight if missing).
/// 3. Active standalone C++ Antidetect Chromium runtime (auto-downloads Golden LTS via single-flight if missing).
pub async fn resolve_runtime_executable_path(runtime_version: Option<&str>) -> Result<String> {
    if let Some(found) = resolve_installed_runtime_executable_path(runtime_version) {
        return Ok(found);
    }

    if let Some(target_ver) = runtime_version.map(str::trim).filter(|s| !s.is_empty()) {
        tracing::info!(
            "Pinned driver '{}' missing locally. Starting single-flight download...",
            target_ver
        );
        return ensure_stealth_runtime_single_flight(false, Some(target_ver), false).await;
    }

    tracing::info!(
        "Dedicated C++ Antidetect Chromium runtime not found. Starting single-flight Golden LTS download..."
    );
    ensure_stealth_runtime_single_flight(false, Some("lts"), true).await
}

#[cfg(test)]
mod tests {
    use super::transfer::TempDownloadGuard;
    use super::*;

    #[test]
    fn verify_expected_sha256_requires_and_matches_digest() {
        let digest = "70d239830332e5820aa34dfcb284161cac0429eee25da642830afe04bda717f4";
        assert!(verify_expected_sha256(None, digest).is_err());
        assert!(verify_expected_sha256(Some("   "), digest).is_err());
        assert!(
            verify_expected_sha256(Some("0000"), digest).is_err(),
            "mismatched checksum must fail"
        );
        assert!(verify_expected_sha256(Some(&digest.to_uppercase()), digest).is_ok());
    }

    #[test]
    fn classify_driver_error_code_categorizes_failures() {
        assert_eq!(
            classify_driver_error_code("DRIVER_DOWNLOAD_CANCELED: canceled"),
            "DRIVER_DOWNLOAD_CANCELED"
        );
        assert_eq!(
            classify_driver_error_code("SHA256 checksum mismatch!"),
            "DRIVER_CHECKSUM_MISMATCH"
        );
        assert_eq!(
            classify_driver_error_code("No space left on device (os error 28)"),
            "DRIVER_DISK_FULL"
        );
        assert_eq!(
            classify_driver_error_code("operation timed out after 30s"),
            "DRIVER_TIMEOUT"
        );
        assert_eq!(
            classify_driver_error_code("connection reset by peer"),
            "DRIVER_NETWORK_ERROR"
        );
    }

    #[test]
    fn temp_download_guard_removes_partial_files_on_drop() {
        let unique = format!("operon_dl_guard_{}", std::process::id());
        let dir = std::env::temp_dir().join(&unique);
        let archive = std::env::temp_dir().join(format!("{unique}.tar.xz"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&archive, b"partial").unwrap();
        {
            let _guard = TempDownloadGuard {
                archive_path: Some(archive.clone()),
                extract_dir: Some(dir.clone()),
                armed: true,
            };
        }
        assert!(!archive.exists());
        assert!(!dir.exists());
    }
}
