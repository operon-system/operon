use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use super::console_apps::{
    AppInstallOutcome, InstalledAppMeta, ReleaseArtifact, ReleaseManifest, RemoteManifestCheck,
    download_verified_artifact, fetch_console_manifest, read_installed_app_meta,
    write_installed_app_meta,
};
use super::types::MAX_EXTRACT_BYTES;

pub fn web_app_dir() -> PathBuf {
    crate::config::canonical_dir().join("apps").join("web")
}

pub fn web_dist_dir() -> PathBuf {
    web_app_dir().join("dist")
}

pub fn web_index_path() -> PathBuf {
    web_dist_dir().join("index.html")
}

pub fn web_meta_path() -> PathBuf {
    web_app_dir().join("version.json")
}

pub fn read_installed_web_meta() -> Option<InstalledAppMeta> {
    read_installed_app_meta(&web_meta_path())
}

pub fn find_web_artifact(manifest: &ReleaseManifest) -> Result<&ReleaseArtifact, String> {
    manifest
        .artifacts
        .iter()
        .find(|a| a.kind == "web")
        .ok_or_else(|| {
            "Release manifest does not include a standalone web console bundle".to_string()
        })
}

/// Extracts `zip_bytes` safely into `target_dir` via a sibling staging folder (prevents partial overwrites and zip-slip).
pub fn extract_web_bundle(zip_bytes: &[u8], target_dir: &Path) -> Result<(), String> {
    let parent = target_dir
        .parent()
        .ok_or_else(|| "Invalid web target directory".to_string())?;
    std::fs::create_dir_all(parent).map_err(|e| format!("Failed creating web app dir: {e}"))?;

    let staging = parent.join(format!(".staging-{}", std::process::id()));
    if staging.exists() {
        let _ = std::fs::remove_dir_all(&staging);
    }
    std::fs::create_dir_all(&staging).map_err(|e| format!("Failed creating staging dir: {e}"))?;

    let extract_res = (|| -> Result<(), String> {
        let cursor = Cursor::new(zip_bytes);
        let mut archive =
            zip::ZipArchive::new(cursor).map_err(|e| format!("Invalid web zip: {e}"))?;

        let mut total_written: u64 = 0;
        for i in 0..archive.len() {
            let entry = archive
                .by_index(i)
                .map_err(|e| format!("Failed reading web zip entry: {e}"))?;
            let Some(rel_path) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                let raw_name = entry
                    .name()
                    .map(|n| n.into_owned())
                    .unwrap_or_else(|e| format!("<invalid name: {e}>"));
                return Err(format!("Blocked unsafe path in web zip: {raw_name}"));
            };
            let out_path = staging.join(&rel_path);
            if entry.is_dir() {
                std::fs::create_dir_all(&out_path)
                    .map_err(|e| format!("Failed creating dir '{}': {e}", rel_path.display()))?;
            } else {
                if let Some(p) = out_path.parent() {
                    std::fs::create_dir_all(p).map_err(|e| {
                        format!("Failed creating parent dir '{}': {e}", rel_path.display())
                    })?;
                }
                let mut out_file = std::fs::File::create(&out_path)
                    .map_err(|e| format!("Failed writing '{}': {e}", rel_path.display()))?;
                let remaining = MAX_EXTRACT_BYTES.saturating_sub(total_written);
                let copied =
                    std::io::copy(&mut entry.take(remaining.saturating_add(1)), &mut out_file)
                        .map_err(|e| format!("Failed copying '{}': {e}", rel_path.display()))?;
                total_written = total_written.saturating_add(copied);
                if total_written > MAX_EXTRACT_BYTES {
                    return Err(format!(
                        "Web bundle exceeds decompressed size limit ({MAX_EXTRACT_BYTES} bytes)"
                    ));
                }
            }
        }

        if !staging.join("index.html").exists() {
            return Err("Web console archive is missing index.html".to_string());
        }
        Ok(())
    })();

    if let Err(err) = extract_res {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(err);
    }

    let backup = parent.join(".dist-old");
    if backup.exists() {
        let _ = std::fs::remove_dir_all(&backup);
    }
    if target_dir.exists() {
        std::fs::rename(target_dir, &backup)
            .map_err(|e| format!("Failed rotating existing web bundle: {e}"))?;
    }
    if let Err(e) = std::fs::rename(&staging, target_dir) {
        if backup.exists() {
            let _ = std::fs::rename(&backup, target_dir);
        }
        let _ = std::fs::remove_dir_all(&staging);
        return Err(format!("Failed activating new web bundle: {e}"));
    }
    if backup.exists() {
        let _ = std::fs::remove_dir_all(&backup);
    }
    Ok(())
}

/// Install or update the standalone Web Console static bundle into `~/.operon/apps/web/dist/`.
pub async fn install_or_update_web(
    channel: &str,
    installed_version: Option<&str>,
) -> Result<AppInstallOutcome, Box<dyn std::error::Error>> {
    let dist = web_dist_dir();
    let check =
        fetch_console_manifest(channel, installed_version, web_index_path().exists()).await?;
    let (latest_version, manifest) = match check {
        RemoteManifestCheck::UpToDate(v) => return Ok(AppInstallOutcome::UpToDate(v)),
        RemoteManifestCheck::UpdateAvailable { version, manifest } => (version, manifest),
    };

    let artifact = find_web_artifact(&manifest)?;
    let zip_bytes = download_verified_artifact(artifact).await?;
    let dist_target = dist.clone();
    let version_owned = latest_version.clone();
    let channel_owned = channel.to_string();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        extract_web_bundle(&zip_bytes, &dist_target)?;
        write_installed_app_meta(&web_meta_path(), &version_owned, &channel_owned)
            .map_err(|e| e.to_string())?;
        Ok(())
    })
    .await??;

    Ok(AppInstallOutcome::Installed {
        version: latest_version,
        path: dist,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn test_find_web_artifact() {
        let manifest = ReleaseManifest {
            version: "5.8.0".to_string(),
            artifacts: vec![ReleaseArtifact {
                name: "Operon-5.8.0-web.zip".to_string(),
                kind: "web".to_string(),
                platform: "any".to_string(),
                sha256: "ccc".to_string(),
                url: "https://example.invalid/web.zip".to_string(),
            }],
        };
        assert_eq!(
            find_web_artifact(&manifest).unwrap().name,
            "Operon-5.8.0-web.zip"
        );
    }

    #[test]
    fn test_extract_web_bundle_safe_and_complete() {
        let tmp = std::env::temp_dir().join(format!("opn-web-test-{}", uuid::Uuid::new_v4()));
        let dist = tmp.join("dist");
        let mut buf = Cursor::new(Vec::new());
        {
            let mut writer = zip::ZipWriter::new(&mut buf);
            writer
                .start_file("index.html", SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"<!doctype html>").unwrap();
            writer
                .start_file("assets/app.js", SimpleFileOptions::default())
                .unwrap();
            writer.write_all(b"console.log(1);").unwrap();
            writer.finish().unwrap();
        }
        extract_web_bundle(&buf.into_inner(), &dist).unwrap();
        assert!(dist.join("index.html").exists());
        assert!(dist.join("assets/app.js").exists());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
