use anyhow::{Result, anyhow};
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use super::models::Extension;
use super::registry::ExtensionRegistry;

const MAX_EXTENSION_ARCHIVE_BYTES: usize = 64 * 1024 * 1024;

fn next_ext_tmp_seq() -> u64 {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    SEQ.fetch_add(1, Ordering::Relaxed)
}

fn validate_extension_id(id: &str) -> Result<()> {
    let valid = !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !valid {
        return Err(anyhow!(
            "Invalid extension id '{}': only ASCII letters, digits, '-' and '_' (max 64 chars) are allowed.",
            id
        ));
    }
    Ok(())
}

struct TempPathGuard {
    path: PathBuf,
    is_dir: bool,
    armed: bool,
}

impl Drop for TempPathGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        if self.is_dir {
            let _ = std::fs::remove_dir_all(&self.path);
        } else {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn extension_http_client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::limited(10))
            .timeout(std::time::Duration::from_secs(120))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

/// Remote extension package descriptor available in scoop catalog
#[derive(Debug, Clone, Serialize, Deserialize)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
pub struct RemoteExtensionManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub homepage: Option<String>,
    pub url: String,
    pub hash: Option<String>,
    pub source: String,
}

#[derive(Debug, Deserialize)]
pub struct RawScoopManifest {
    pub version: Option<String>,
    pub description: Option<String>,
    pub homepage: Option<String>,
    pub url: Option<String>,
    pub hash: Option<String>,
}

/// Locates local Scoop bucket directory if available on desktop
pub fn find_local_bucket_dir() -> Option<PathBuf> {
    if let Ok(home) = std::env::var("USERPROFILE").or_else(|_| std::env::var("HOME")) {
        let home_path = PathBuf::from(home);
        let candidates = [
            home_path
                .join("scoop")
                .join("buckets")
                .join("operon")
                .join("bucket"),
            home_path
                .join("Repository")
                .join("operon")
                .join("scoop-bucket")
                .join("bucket"),
            home_path
                .join("Repository")
                .join("scoop-bucket")
                .join("bucket"),
        ];
        for c in candidates {
            if c.exists() {
                return Some(c);
            }
        }
    }
    None
}

/// Scans and lists all downloadable extensions from the scoop catalog
pub async fn fetch_available_extensions() -> Result<Vec<RemoteExtensionManifest>> {
    // 1. Try scanning local Scoop bucket on the blocking pool for maximum speed
    let mut results = tokio::task::spawn_blocking(|| {
        let mut local_results = Vec::new();
        if let Some(bucket_dir) = find_local_bucket_dir()
            && let Ok(entries) = std::fs::read_dir(&bucket_dir)
        {
            for entry in entries.flatten() {
                let path = entry.path();
                if let Some(file_name) = path.file_name().and_then(|n| n.to_str())
                    && file_name.starts_with("ext-")
                    && file_name.ends_with(".json")
                {
                    let id = file_name
                        .trim_start_matches("ext-")
                        .trim_end_matches(".json")
                        .to_string();

                    if let Ok(content) = std::fs::read_to_string(&path)
                        && let Ok(raw) = serde_json::from_str::<RawScoopManifest>(&content)
                    {
                        let desc = raw
                            .description
                            .unwrap_or_else(|| format!("Extension {}", id));
                        let name = if let Some(dash_idx) = desc.find(" - ") {
                            desc[..dash_idx].trim().to_string()
                        } else {
                            id.replace('-', " ")
                        };

                        local_results.push(RemoteExtensionManifest {
                            id,
                            name,
                            version: raw.version.unwrap_or_else(|| "1.0.0".to_string()),
                            description: desc,
                            homepage: raw.homepage,
                            url: raw.url.unwrap_or_default(),
                            hash: raw.hash,
                            source: "scoop-catalog (local)".to_string(),
                        });
                    }
                }
            }
        }
        local_results
    })
    .await
    .unwrap_or_default();

    // 2. If no local bucket or results, fetch from GitHub raw content
    if results.is_empty() {
        let known_ids = ["ublock", "cookie-injector"];
        let client = extension_http_client();

        for id in known_ids {
            let manifest_url = format!(
                "https://raw.githubusercontent.com/operon/scoop-bucket/main/bucket/ext-{}.json",
                id
            );
            if let Ok(res) = client
                .get(&manifest_url)
                .timeout(std::time::Duration::from_secs(5))
                .send()
                .await
                && res.status().is_success()
                && let Ok(raw) = res.json::<RawScoopManifest>().await
            {
                let desc = raw
                    .description
                    .unwrap_or_else(|| format!("Extension {}", id));
                let name = if let Some(dash_idx) = desc.find(" - ") {
                    desc[..dash_idx].trim().to_string()
                } else {
                    id.replace('-', " ")
                };

                results.push(RemoteExtensionManifest {
                    id: id.to_string(),
                    name,
                    version: raw.version.unwrap_or_else(|| "1.0.0".to_string()),
                    description: desc,
                    homepage: raw.homepage,
                    url: raw.url.unwrap_or_default(),
                    hash: raw.hash,
                    source: "scoop-catalog (github)".to_string(),
                });
            }
        }
    }

    results.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(results)
}

fn verify_sha256_hash(bytes: &[u8], expected_hash: Option<&str>) -> Result<()> {
    let raw_expected = expected_hash
        .map(str::trim)
        .filter(|h| !h.is_empty())
        .ok_or_else(|| anyhow!("Extension manifest is missing required SHA-256 hash"))?;

    let normalized_expected = if raw_expected
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("sha256:"))
    {
        raw_expected[7..].trim()
    } else {
        raw_expected
    }
    .to_ascii_lowercase();

    if normalized_expected.is_empty() {
        return Err(anyhow!("Extension manifest has empty SHA-256 hash"));
    }

    let actual_hex = hex::encode(Sha256::digest(bytes));
    if actual_hex != normalized_expected {
        return Err(anyhow!(
            "Extension hash mismatch: expected {}, got {}",
            normalized_expected,
            actual_hex
        ));
    }

    Ok(())
}

/// Downloads, unpacks, and installs an extension from the scoop catalog
pub async fn install_remote_extension(id: &str, force: bool) -> Result<Extension> {
    validate_extension_id(id)?;
    let available = fetch_available_extensions().await?;
    let manifest = available
        .into_iter()
        .find(|m| m.id.eq_ignore_ascii_case(id))
        .ok_or_else(|| anyhow!("Extension '{}' not found in scoop catalog. Run 'opn browser ext catalog' to see available packages.", id))?;
    validate_extension_id(&manifest.id)?;

    let ext_dir = ExtensionRegistry::resolve_extensions_dir().join(&manifest.id);

    if !force {
        let ext_dir_check = ext_dir.clone();
        let manifest_id_check = manifest.id.clone();
        if let Ok(Some(existing)) = tokio::task::spawn_blocking(move || {
            if ext_dir_check.exists()
                && let Ok(ext) =
                    Extension::from_unpacked_dir(&ext_dir_check, Some(manifest_id_check))
            {
                let mut reg = ExtensionRegistry::load();
                let _ = reg.register(ext.clone());
                return Some(ext);
            }
            None
        })
        .await
        {
            return Ok(existing);
        }
    }

    if manifest.url.is_empty() {
        return Err(anyhow!(
            "Extension '{}' has no download URL configured in manifest.",
            manifest.id
        ));
    }

    println!("============================================================");
    println!(" Extension Provisioner (Scoop Catalog)");
    println!("============================================================");
    println!(" Package:     {}", manifest.id);
    println!(" Name:        {}", manifest.name);
    println!(" Version:     v{}", manifest.version);
    println!(" URL:         {}", manifest.url);
    println!(" Target:      {}", ext_dir.display());
    println!("------------------------------------------------------------");

    let client = extension_http_client();

    let response = client.get(&manifest.url).send().await.map_err(|e| {
        anyhow!(
            "Failed to initiate download for extension {}: {}",
            manifest.id,
            e
        )
    })?;

    if !response.status().is_success() {
        return Err(anyhow!(
            "Failed to download extension archive: HTTP {}",
            response.status()
        ));
    }

    if let Some(len) = response.content_length()
        && len > MAX_EXTENSION_ARCHIVE_BYTES as u64
    {
        return Err(anyhow!(
            "Extension archive exceeds maximum allowed size ({} bytes).",
            MAX_EXTENSION_ARCHIVE_BYTES
        ));
    }

    let mut bytes = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk_res) = stream.next().await {
        let chunk = chunk_res?;
        if bytes.len().saturating_add(chunk.len()) > MAX_EXTENSION_ARCHIVE_BYTES {
            return Err(anyhow!(
                "Extension archive exceeds maximum allowed size ({} bytes).",
                MAX_EXTENSION_ARCHIVE_BYTES
            ));
        }
        bytes.extend_from_slice(&chunk);
    }

    verify_sha256_hash(&bytes, manifest.hash.as_deref())?;
    let seq = next_ext_tmp_seq();
    let temp_zip = std::env::temp_dir().join(format!(
        "ext_{}_{}_{}.zip",
        manifest.id,
        std::process::id(),
        seq
    ));
    let _zip_guard = TempPathGuard {
        path: temp_zip.clone(),
        is_dir: false,
        armed: true,
    };
    tokio::fs::write(&temp_zip, &bytes).await?;

    let zip_path = temp_zip.clone();
    let target_dir = ext_dir.clone();
    let parent_dir = ExtensionRegistry::resolve_extensions_dir();
    let staging_dir = parent_dir.join(format!(
        ".{}.{}.{}.staging",
        manifest.id,
        std::process::id(),
        seq
    ));
    let backup_dir = parent_dir.join(format!(
        ".{}.{}.{}.bak",
        manifest.id,
        std::process::id(),
        seq
    ));

    tokio::task::spawn_blocking(move || -> Result<()> {
        use std::fs::File;
        std::fs::create_dir_all(&parent_dir)?;
        let mut staging_guard = TempPathGuard {
            path: staging_dir.clone(),
            is_dir: true,
            armed: true,
        };
        std::fs::create_dir_all(&staging_dir)?;
        let archive_file = File::open(&zip_path)?;
        let mut archive = zip::ZipArchive::new(archive_file)?;
        archive.extract(&staging_dir)?;

        let had_existing = target_dir.exists();
        if had_existing {
            if backup_dir.exists() {
                let _ = std::fs::remove_dir_all(&backup_dir);
            }
            std::fs::rename(&target_dir, &backup_dir)?;
        }
        if let Err(err) = std::fs::rename(&staging_dir, &target_dir) {
            if had_existing && backup_dir.exists() {
                let _ = std::fs::rename(&backup_dir, &target_dir);
            }
            return Err(err.into());
        }
        staging_guard.armed = false;
        if had_existing && backup_dir.exists() {
            let _ = std::fs::remove_dir_all(&backup_dir);
        }
        Ok(())
    })
    .await??;

    // Check if archive extracted into a nested directory (e.g. dist/ or uBlock0.chromium/)
    let final_dir = if !ext_dir.join("manifest.json").exists() {
        let mut found = ext_dir.clone();
        if let Ok(entries) = std::fs::read_dir(&ext_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() && p.join("manifest.json").exists() {
                    found = p;
                    break;
                }
            }
        }
        found
    } else {
        ext_dir.clone()
    };

    let ext =
        Extension::from_unpacked_dir(&final_dir, Some(manifest.id.clone())).unwrap_or_else(|_| {
            Extension {
                id: manifest.id.clone(),
                name: manifest.name,
                version: manifest.version,
                description: Some(manifest.description),
                path: final_dir,
                enabled: true,
                is_builtin: false,
                manifest_version: 3,
            }
        });

    let mut reg = ExtensionRegistry::load();
    reg.register(ext.clone())?;

    println!(
        "Extension '{}' successfully installed and registered.\n",
        manifest.id
    );
    Ok(ext)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_sha256_hash_accepts_valid_and_prefixed_hashes() {
        let payload = b"operon-extension-archive-bytes";
        let expected_hex = hex::encode(Sha256::digest(payload));

        assert!(verify_sha256_hash(payload, Some(&expected_hex)).is_ok());
        assert!(verify_sha256_hash(payload, Some(&format!("sha256:{expected_hex}"))).is_ok());
        assert!(
            verify_sha256_hash(
                payload,
                Some(&format!("SHA256:{}", expected_hex.to_uppercase()))
            )
            .is_ok()
        );
    }

    #[test]
    fn validate_extension_id_blocks_path_traversal_and_special_chars() {
        assert!(validate_extension_id("ublock").is_ok());
        assert!(validate_extension_id("cookie-injector_2").is_ok());
        assert!(validate_extension_id("").is_err());
        assert!(validate_extension_id("../evil").is_err());
        assert!(validate_extension_id("a/b").is_err());
        assert!(validate_extension_id("a\\b").is_err());
        assert!(validate_extension_id("..").is_err());
        assert!(validate_extension_id(&"a".repeat(65)).is_err());
    }

    #[test]
    fn verify_sha256_hash_rejects_missing_empty_and_mismatched_hashes() {
        let payload = b"operon-extension-archive-bytes";

        assert!(verify_sha256_hash(payload, None).is_err());
        assert!(verify_sha256_hash(payload, Some("   ")).is_err());
        assert!(verify_sha256_hash(payload, Some("sha256:")).is_err());

        let wrong_hex = "0".repeat(64);
        let err = verify_sha256_hash(payload, Some(&wrong_hex)).unwrap_err();
        assert!(err.to_string().contains("Extension hash mismatch"));
    }
}
