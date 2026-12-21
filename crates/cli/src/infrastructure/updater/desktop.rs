use std::io::{Cursor, Read};
use std::path::PathBuf;

use super::console_apps::RemoteManifestCheck;
pub use super::console_apps::{
    AppInstallOutcome, InstalledAppMeta, ReleaseArtifact, ReleaseManifest,
    download_verified_artifact, fetch_console_manifest, parse_latest_version,
    read_installed_app_meta, write_installed_app_meta,
};
use super::installer::atomic_swap_binary;
use super::types::MAX_EXTRACT_BYTES;

pub fn desktop_app_dir() -> PathBuf {
    crate::config::canonical_dir().join("apps").join("desk")
}

pub fn desktop_bin_path() -> PathBuf {
    #[cfg(windows)]
    {
        desktop_app_dir().join("Operon.exe")
    }
    #[cfg(not(windows))]
    {
        desktop_app_dir().join("Operon")
    }
}

pub fn desktop_meta_path() -> PathBuf {
    desktop_app_dir().join("version.json")
}

pub fn read_installed_desktop_meta() -> Option<InstalledAppMeta> {
    read_installed_app_meta(&desktop_meta_path())
}

pub fn desktop_platform_id() -> Option<&'static str> {
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        Some("windows-x86_64")
    }
    #[cfg(not(all(target_os = "windows", target_arch = "x86_64")))]
    {
        None
    }
}

pub fn find_portable_artifact<'a>(
    manifest: &'a ReleaseManifest,
    platform: &str,
) -> Result<&'a ReleaseArtifact, String> {
    manifest
        .artifacts
        .iter()
        .find(|a| a.platform == platform && a.kind == "portable")
        .ok_or_else(|| format!("No portable Operon Desktop artifact for platform '{platform}'"))
}

pub fn extract_portable_binary(zip_bytes: &[u8]) -> Result<Vec<u8>, String> {
    let cursor = Cursor::new(zip_bytes);
    let mut archive =
        zip::ZipArchive::new(cursor).map_err(|e| format!("Invalid portable zip: {e}"))?;

    for i in 0..archive.len() {
        let entry = archive
            .by_index(i)
            .map_err(|e| format!("Failed reading zip entry: {e}"))?;
        let entry_name = entry
            .name()
            .map_err(|e| format!("Invalid zip entry name: {e}"))?;
        let base_name = std::path::Path::new(entry_name.as_ref())
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        if base_name.eq_ignore_ascii_case("Operon.exe")
            || base_name.eq_ignore_ascii_case("desktop.exe")
        {
            let mut buf = Vec::new();
            entry
                .take(MAX_EXTRACT_BYTES + 1)
                .read_to_end(&mut buf)
                .map_err(|e| format!("Failed extracting '{base_name}': {e}"))?;
            if buf.len() as u64 > MAX_EXTRACT_BYTES {
                return Err(format!(
                    "Extracted binary '{base_name}' exceeds size limit ({MAX_EXTRACT_BYTES} bytes)"
                ));
            }
            return Ok(buf);
        }
    }

    Err("Portable archive did not contain Operon Desktop binary".to_string())
}

/// Install or update Operon Desktop from the `release-state` channel feed into `~/.operon/apps/desk/`.
pub async fn install_or_update_desktop(
    channel: &str,
    installed_version: Option<&str>,
) -> Result<AppInstallOutcome, Box<dyn std::error::Error>> {
    let platform = desktop_platform_id().ok_or_else(|| {
        format!(
            "Operon Desktop prebuilt bundles are not yet available for {}-{}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )
    })?;

    let target_bin = desktop_bin_path();
    let check = fetch_console_manifest(channel, installed_version, target_bin.exists()).await?;
    let (latest_version, manifest) = match check {
        RemoteManifestCheck::UpToDate(v) => return Ok(AppInstallOutcome::UpToDate(v)),
        RemoteManifestCheck::UpdateAvailable { version, manifest } => (version, manifest),
    };

    let artifact = find_portable_artifact(&manifest, platform)?;
    let zip_bytes = download_verified_artifact(artifact).await?;
    let target_bin_swap = target_bin.clone();
    let channel_owned = channel.to_string();
    let version_owned = latest_version.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        let binary_bytes = extract_portable_binary(&zip_bytes)?;
        std::fs::create_dir_all(desktop_app_dir()).map_err(|e| e.to_string())?;
        atomic_swap_binary(&target_bin_swap, &binary_bytes).map_err(|e| e.to_string())?;
        write_installed_app_meta(&desktop_meta_path(), &version_owned, &channel_owned)
            .map_err(|e| e.to_string())?;
        Ok(())
    })
    .await??;

    Ok(AppInstallOutcome::Installed {
        version: latest_version,
        path: target_bin,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn test_parse_latest_version() {
        let json = br#"{"version":"5.8.0","notes":"ok","platforms":{}}"#;
        assert_eq!(parse_latest_version(json).unwrap(), "5.8.0");
        assert!(parse_latest_version(br#"{"version":"  "}"#).is_err());
    }

    #[test]
    fn test_find_portable_artifact() {
        let manifest = ReleaseManifest {
            version: "5.8.0".to_string(),
            artifacts: vec![
                ReleaseArtifact {
                    name: "Operon-5.8.0-windows-x86_64-setup.exe".to_string(),
                    kind: "installer".to_string(),
                    platform: "windows-x86_64".to_string(),
                    sha256: "aaa".to_string(),
                    url: "https://example.invalid/setup.exe".to_string(),
                },
                ReleaseArtifact {
                    name: "Operon-5.8.0-windows-x86_64-portable.zip".to_string(),
                    kind: "portable".to_string(),
                    platform: "windows-x86_64".to_string(),
                    sha256: "bbb".to_string(),
                    url: "https://example.invalid/portable.zip".to_string(),
                },
            ],
        };
        let found = find_portable_artifact(&manifest, "windows-x86_64").unwrap();
        assert_eq!(found.kind, "portable");
        assert_eq!(found.sha256, "bbb");
        assert!(find_portable_artifact(&manifest, "darwin-aarch64").is_err());
    }

    #[test]
    fn test_extract_portable_binary() {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buf);
            writer
                .start_file("Operon.exe", SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"MZ-test").unwrap();
            writer.finish().unwrap();
        }
        assert_eq!(
            extract_portable_binary(&buf.into_inner()).unwrap(),
            b"MZ-test"
        );
    }
}
