use super::archive::{ProfileStorageMode, resolve_profile_storage, should_skip_zip_entry};
use super::profile_config::validate_name;
use crate::core::error::ApiError;
use crate::core::secrets::SecretStore;
use crate::infrastructure::db::{Browser, FingerprintConfig};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Read, Write};
use std::path::Path;
use zip::CompressionMethod;
use zip::write::SimpleFileOptions;

pub const PORTABLE_BUNDLE_SCHEMA_VERSION: &str = "operon-profile-bundle/v1";
const MAX_IMPORT_ZIP_BYTES: usize = 256 * 1024 * 1024;
const MAX_IMPORT_UNCOMPRESSED_BYTES: u64 = 512 * 1024 * 1024;
const MAX_IMPORT_ENTRIES: usize = 12_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableBundleProfileMeta {
    pub name: String,
    pub group_name: Option<String>,
    pub tags: Vec<String>,
    pub user_agent: Option<String>,
    pub timezone: Option<String>,
    pub proxy: Option<String>,
    pub extensions: Vec<String>,
    pub fingerprint_config: FingerprintConfig,
    pub startup_flags: Vec<String>,
    pub startup_urls: Vec<String>,
    pub runtime_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableBundleManifest {
    pub schema_version: String,
    pub exported_at: String,
    pub source_platform: String,
    pub source_profile_id: String,
    pub cookie_count: usize,
    pub includes_proxy_credentials: bool,
    pub profile: PortableBundleProfileMeta,
}

#[derive(Debug, Clone)]
pub struct ExportedBundleBytes {
    pub filename: String,
    pub zip_bytes: Vec<u8>,
    pub sha256: String,
    pub cookie_count: usize,
    pub storage_included: bool,
}

#[derive(Debug, Clone)]
pub struct ImportedBundleData {
    pub manifest: PortableBundleManifest,
    pub cookies: Vec<browser::PortableCookie>,
    pub storage_restored: bool,
    pub warnings: Vec<String>,
}

fn sanitize_filename_slug(raw: &str) -> String {
    let mut slug = String::with_capacity(raw.len());
    let mut prev_dash = false;
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash && !slug.is_empty() {
            slug.push('-');
            prev_dash = true;
        }
    }
    let trimmed = slug.trim_matches('-');
    if trimmed.is_empty() {
        "profile".to_string()
    } else {
        trimmed.chars().take(40).collect()
    }
}

pub fn resolve_profile_dir_sync(id: &str, data_dir: &str) -> Option<std::path::PathBuf> {
    let loc = resolve_profile_storage(id, data_dir);
    (loc.mode == ProfileStorageMode::Dir).then_some(loc.dir)
}

pub fn pack_portable_bundle(
    profile: &Browser,
    data_dir: &str,
    profile_dir_opt: Option<&Path>,
    cookies: &[browser::PortableCookie],
    include_proxy: bool,
) -> Result<ExportedBundleBytes, ApiError> {
    let secret_store = SecretStore::for_data_dir(data_dir);
    let exported_proxy = if include_proxy {
        match profile
            .proxy
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(raw) => Some(secret_store.unseal_proxy_uri(raw).map_err(|e| {
                ApiError::Internal(format!("Failed to decrypt profile proxy: {e}"))
            })?),
            None => None,
        }
    } else {
        None
    };

    let manifest = PortableBundleManifest {
        schema_version: PORTABLE_BUNDLE_SCHEMA_VERSION.to_string(),
        exported_at: chrono::Utc::now().to_rfc3339(),
        source_platform: std::env::consts::OS.to_string(),
        source_profile_id: profile.id.clone(),
        cookie_count: cookies.len(),
        includes_proxy_credentials: include_proxy && exported_proxy.is_some(),
        profile: PortableBundleProfileMeta {
            name: profile.name.clone(),
            group_name: profile.group_name.clone(),
            tags: profile.tags.clone(),
            user_agent: profile.user_agent.clone(),
            timezone: profile.timezone.clone(),
            proxy: exported_proxy,
            extensions: profile.extensions.clone().unwrap_or_default(),
            fingerprint_config: profile.fingerprint_config.clone(),
            startup_flags: profile.startup_flags.clone(),
            startup_urls: profile.startup_urls.clone(),
            runtime_version: profile.runtime_version.clone(),
        },
    };

    let manifest_bytes = serde_json::to_vec_pretty(&manifest)
        .map_err(|e| ApiError::Internal(format!("Failed to serialize bundle manifest: {e}")))?;
    let cookies_bytes = serde_json::to_vec_pretty(cookies)
        .map_err(|e| ApiError::Internal(format!("Failed to serialize portable cookies: {e}")))?;

    let mut buffer = Vec::new();
    let mut storage_included = false;
    {
        let cursor = Cursor::new(&mut buffer);
        let mut zip = zip::ZipWriter::new(cursor);
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .unix_permissions(0o644);

        zip.start_file("manifest.json", options)
            .map_err(|e| ApiError::Internal(format!("ZIP write error (manifest): {e}")))?;
        zip.write_all(&manifest_bytes)
            .map_err(|e| ApiError::Internal(format!("ZIP write error (manifest body): {e}")))?;

        zip.start_file("portable_cookies.json", options)
            .map_err(|e| ApiError::Internal(format!("ZIP write error (cookies): {e}")))?;
        zip.write_all(&cookies_bytes)
            .map_err(|e| ApiError::Internal(format!("ZIP write error (cookies body): {e}")))?;

        if let Some(root_dir) = profile_dir_opt
            && root_dir.is_dir()
        {
            storage_included = true;
            let mut dirs = vec![root_dir.to_path_buf()];
            while let Some(dir) = dirs.pop() {
                let Ok(entries) = std::fs::read_dir(&dir) else {
                    continue;
                };
                for entry in entries.flatten() {
                    let path = entry.path();
                    let rel = path
                        .strip_prefix(root_dir)
                        .unwrap_or(path.as_path())
                        .to_string_lossy()
                        .replace('\\', "/");
                    if rel.is_empty()
                        || should_skip_zip_entry(&rel, browser::DEFAULT_PROFILE_IGNORE)
                    {
                        continue;
                    }
                    let Ok(ft) = entry.file_type() else {
                        continue;
                    };
                    if ft.is_symlink() {
                        continue;
                    }
                    let archive_name = format!("profile/{rel}");
                    if ft.is_dir() {
                        dirs.push(path);
                        let _ = zip.add_directory(format!("{archive_name}/"), options);
                    } else if ft.is_file() {
                        // Open before starting the ZIP entry so locked files never leave empty/corrupt entries.
                        let Ok(mut f) = std::fs::File::open(&path) else {
                            continue;
                        };
                        zip.start_file(&archive_name, options).map_err(|e| {
                            ApiError::Internal(format!("ZIP write error ({archive_name}): {e}"))
                        })?;
                        std::io::copy(&mut f, &mut zip).map_err(|e| {
                            ApiError::Internal(format!("ZIP copy error ({archive_name}): {e}"))
                        })?;
                    }
                }
            }
        }

        zip.finish()
            .map_err(|e| ApiError::Internal(format!("Failed to finalize bundle ZIP: {e}")))?;
    }

    let sha256 = hex::encode(Sha256::digest(&buffer));
    let slug = sanitize_filename_slug(&profile.name);
    let filename = format!("{slug}-{}.zip", profile.id);

    Ok(ExportedBundleBytes {
        filename,
        zip_bytes: buffer,
        sha256,
        cookie_count: cookies.len(),
        storage_included,
    })
}

fn remove_stale_dpapi_and_locks(target_dir: &Path, clear_cookie_db: bool) {
    for lock in [
        "SingletonLock",
        "SingletonCookie",
        "SingletonSocket",
        "lockfile",
        "parent.lock",
    ] {
        let p = target_dir.join(lock);
        if p.exists() {
            let _ = std::fs::remove_file(p);
        }
    }

    // `Local State` carries machine/user-bound `os_crypt.encrypted_key` (Windows DPAPI) which fails on other hosts.
    let local_state = target_dir.join("Local State");
    if local_state.exists() {
        let _ = std::fs::remove_file(local_state);
    }

    if clear_cookie_db {
        for rel in [
            "Default/Network/Cookies",
            "Default/Network/Cookies-journal",
            "Default/Network/Cookies-wal",
            "Default/Cookies",
            "Default/Cookies-journal",
        ] {
            let p = target_dir.join(rel);
            if p.exists() {
                let _ = std::fs::remove_file(p);
            }
        }
    }
}

pub fn unpack_portable_bundle(
    zip_bytes: &[u8],
    target_dir: &Path,
) -> Result<ImportedBundleData, ApiError> {
    if zip_bytes.is_empty() {
        return Err(ApiError::BadRequest("Empty ZIP archive".to_string()));
    }
    if zip_bytes.len() > MAX_IMPORT_ZIP_BYTES {
        return Err(ApiError::BadRequest(
            "Bundle ZIP exceeds 256 MiB size limit".to_string(),
        ));
    }

    let cursor = Cursor::new(zip_bytes);
    let mut archive = zip::ZipArchive::new(cursor)
        .map_err(|e| ApiError::BadRequest(format!("Invalid ZIP archive: {e}")))?;

    if archive.len() > MAX_IMPORT_ENTRIES {
        return Err(ApiError::BadRequest(
            "Bundle ZIP contains too many entries".to_string(),
        ));
    }

    const MAX_MANIFEST_BYTES: u64 = 4 * 1024 * 1024;
    const MAX_COOKIES_BYTES: u64 = 32 * 1024 * 1024;

    let manifest: PortableBundleManifest = {
        let entry = archive.by_name("manifest.json").map_err(|_| {
            ApiError::BadRequest(
                "Missing 'manifest.json' (expected an Operon portable profile ZIP)".to_string(),
            )
        })?;
        let mut raw = String::new();
        let read = entry
            .take(MAX_MANIFEST_BYTES + 1)
            .read_to_string(&mut raw)
            .map_err(|e| ApiError::BadRequest(format!("Failed reading manifest.json: {e}")))?;
        if (read as u64) > MAX_MANIFEST_BYTES {
            return Err(ApiError::BadRequest(
                "manifest.json exceeds 4 MiB limit".to_string(),
            ));
        }
        serde_json::from_str(&raw)
            .map_err(|e| ApiError::BadRequest(format!("Malformed manifest.json: {e}")))?
    };

    if manifest.schema_version != PORTABLE_BUNDLE_SCHEMA_VERSION {
        return Err(ApiError::BadRequest(format!(
            "Unsupported bundle schema '{}' (expected '{}')",
            manifest.schema_version, PORTABLE_BUNDLE_SCHEMA_VERSION
        )));
    }
    let _ = validate_name(&manifest.profile.name)?;

    let cookies: Vec<browser::PortableCookie> = match archive.by_name("portable_cookies.json") {
        Ok(entry) => {
            let mut raw = String::new();
            let read = entry
                .take(MAX_COOKIES_BYTES + 1)
                .read_to_string(&mut raw)
                .map_err(|e| {
                    ApiError::BadRequest(format!("Failed reading portable_cookies.json: {e}"))
                })?;
            if (read as u64) > MAX_COOKIES_BYTES {
                return Err(ApiError::BadRequest(
                    "portable_cookies.json exceeds 32 MiB limit".to_string(),
                ));
            }
            serde_json::from_str(&raw).map_err(|e| {
                ApiError::BadRequest(format!("Malformed portable_cookies.json: {e}"))
            })?
        }
        Err(_) => Vec::new(),
    };

    struct TargetDirGuard<'a> {
        path: &'a Path,
        armed: bool,
    }
    impl Drop for TargetDirGuard<'_> {
        fn drop(&mut self) {
            if self.armed {
                let _ = std::fs::remove_dir_all(self.path);
            }
        }
    }

    let created_target = !target_dir.exists();
    std::fs::create_dir_all(target_dir)
        .map_err(|e| ApiError::Internal(format!("Failed creating target directory: {e}")))?;
    let mut target_guard = TargetDirGuard {
        path: target_dir,
        armed: created_target,
    };

    let mut remaining_bytes: u64 = MAX_IMPORT_UNCOMPRESSED_BYTES;
    let mut storage_restored = false;

    for i in 0..archive.len() {
        let mut file = archive
            .by_index(i)
            .map_err(|e| ApiError::BadRequest(format!("Corrupt ZIP entry: {e}")))?;
        let Some(enclosed) = file.enclosed_name() else {
            continue;
        };
        let Ok(rel_in_profile) = enclosed.strip_prefix("profile") else {
            continue;
        };
        if rel_in_profile.as_os_str().is_empty() {
            continue;
        }
        let rel_str = rel_in_profile.to_string_lossy().replace('\\', "/");
        if should_skip_zip_entry(&rel_str, browser::DEFAULT_PROFILE_IGNORE) {
            continue;
        }

        let out_path = target_dir.join(rel_in_profile);
        if file.is_dir() {
            std::fs::create_dir_all(&out_path)
                .map_err(|e| ApiError::Internal(format!("Failed creating dir: {e}")))?;
        } else {
            if let Some(parent) = out_path.parent()
                && !parent.exists()
            {
                std::fs::create_dir_all(parent)
                    .map_err(|e| ApiError::Internal(format!("Failed creating parent dir: {e}")))?;
            }
            let mut out = std::fs::File::create(&out_path)
                .map_err(|e| ApiError::Internal(format!("Failed writing restored file: {e}")))?;
            let copied = std::io::copy(&mut (&mut file).take(remaining_bytes + 1), &mut out)
                .map_err(|e| ApiError::Internal(format!("Failed copying zip payload: {e}")))?;
            if copied > remaining_bytes {
                return Err(ApiError::BadRequest(
                    "Uncompressed bundle exceeds 512 MiB limit".to_string(),
                ));
            }
            remaining_bytes -= copied;
            storage_restored = true;
        }
    }
    target_guard.armed = false;

    let mut warnings = Vec::new();
    let cross_host_or_portable =
        !cookies.is_empty() || manifest.source_platform != std::env::consts::OS;
    if cross_host_or_portable {
        // Clear host-bound DPAPI `Local State` (and stale Cookies SQLite when re-injecting portable_cookies.json).
        remove_stale_dpapi_and_locks(target_dir, !cookies.is_empty());
    } else {
        remove_stale_dpapi_and_locks(target_dir, false);
        if storage_restored && manifest.cookie_count > 0 && cookies.is_empty() {
            warnings.push(
                "Bundle has no portable_cookies.json; cookies rely on source machine DPAPI/keychain."
                    .to_string(),
            );
        }
    }

    Ok(ImportedBundleData {
        manifest,
        cookies,
        storage_restored,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_browser(sealed_proxy: Option<String>) -> Browser {
        Browser {
            id: "prf_0a3611223344".to_string(),
            workspace_id: "ws_local".to_string(),
            name: "Hồ sơ 0a36-1".to_string(),
            group_name: Some("fb-ads".to_string()),
            tags: vec!["fb".to_string(), "warm".to_string()],
            user_agent: None,
            timezone: Some("Asia/Ho_Chi_Minh".to_string()),
            proxy: sealed_proxy,
            proxy_id: None,
            extensions: Some(vec![]),
            fingerprint_config: FingerprintConfig {
                seed: Some(7_137_395),
                os_platform: Some("windows".to_string()),
                brand: Some("Chrome".to_string()),
                ..Default::default()
            },
            startup_flags: vec![],
            startup_urls: vec!["https://facebook.com".to_string()],
            runtime_version: Some("148.0.7778.215".to_string()),
            deleted_at: None,
            created_at: "2026-12-10T00:00:00Z".to_string(),
            updated_at: "2026-12-10T00:00:00Z".to_string(),
        }
    }

    #[test]
    fn pack_and_unpack_roundtrips_fingerprint_local_storage_and_portable_cookies() {
        let base =
            std::env::temp_dir().join(format!("operon_bundle_test_{}", uuid::Uuid::new_v4()));
        let data_dir = base.join("data");
        let src_profile = data_dir.join("browsers").join("prf_0a3611223344");
        std::fs::create_dir_all(src_profile.join("Default/Network")).unwrap();
        std::fs::create_dir_all(src_profile.join("Default/Local Storage/leveldb")).unwrap();
        std::fs::create_dir_all(src_profile.join("Default/Cache")).unwrap();
        std::fs::write(src_profile.join("Local State"), b"dpapi-key-machine-a").unwrap();
        std::fs::write(
            src_profile.join("Default/Network/Cookies"),
            b"dpapi-cookies-a",
        )
        .unwrap();
        std::fs::write(
            src_profile.join("Default/Local Storage/leveldb/000003.log"),
            b"fb-local-storage",
        )
        .unwrap();
        std::fs::write(src_profile.join("Default/Cache/junk.bin"), b"skip-cache").unwrap();

        let store = SecretStore::for_data_dir(&data_dir.to_string_lossy());
        let sealed_px = store
            .seal_proxy_uri("socks5://user:pass@1.2.3.4:1080")
            .unwrap();
        let browser = sample_browser(Some(sealed_px));
        let cookies = vec![
            browser::PortableCookie {
                name: "c_user".to_string(),
                value: "1000012345".to_string(),
                domain: ".facebook.com".to_string(),
                path: "/".to_string(),
                expires: Some(1_893_456_000.0),
                http_only: false,
                secure: true,
                same_site: Some("None".to_string()),
            },
            browser::PortableCookie {
                name: "xs".to_string(),
                value: "secret-session-token".to_string(),
                domain: ".facebook.com".to_string(),
                path: "/".to_string(),
                expires: Some(1_893_456_000.0),
                http_only: true,
                secure: true,
                same_site: Some("None".to_string()),
            },
        ];

        // 1. Default export strips proxy credentials
        let safe_export = pack_portable_bundle(
            &browser,
            &data_dir.to_string_lossy(),
            Some(&src_profile),
            &cookies,
            false,
        )
        .unwrap();
        assert_eq!(safe_export.cookie_count, 2);
        assert!(safe_export.storage_included);

        let dst_safe = base.join("imported_safe");
        let unpacked_safe = unpack_portable_bundle(&safe_export.zip_bytes, &dst_safe).unwrap();
        assert_eq!(unpacked_safe.manifest.profile.proxy, None);
        assert!(!unpacked_safe.manifest.includes_proxy_credentials);
        assert_eq!(
            unpacked_safe.manifest.profile.fingerprint_config.seed,
            Some(7_137_395)
        );
        assert_eq!(unpacked_safe.cookies.len(), 2);
        assert!(
            dst_safe
                .join("Default/Local Storage/leveldb/000003.log")
                .is_file()
        );
        assert!(!dst_safe.join("Default/Cache/junk.bin").exists());
        assert!(
            !dst_safe.join("Local State").exists(),
            "stale DPAPI Local State must be removed when re-injecting portable cookies"
        );
        assert!(
            !dst_safe.join("Default/Network/Cookies").exists(),
            "stale encrypted Cookies DB must be cleared before CDP re-injection"
        );

        // 2. Export with include_proxy unseals proxy URI for cross-machine import
        let with_proxy = pack_portable_bundle(
            &browser,
            &data_dir.to_string_lossy(),
            Some(&src_profile),
            &cookies,
            true,
        )
        .unwrap();
        let dst_px = base.join("imported_proxy");
        let unpacked_px = unpack_portable_bundle(&with_proxy.zip_bytes, &dst_px).unwrap();
        assert_eq!(
            unpacked_px.manifest.profile.proxy.as_deref(),
            Some("socks5://user:pass@1.2.3.4:1080")
        );
        assert!(unpacked_px.manifest.includes_proxy_credentials);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn unpack_rejects_missing_manifest() {
        let mut buf = Vec::new();
        {
            let mut zip = zip::ZipWriter::new(Cursor::new(&mut buf));
            let opts = SimpleFileOptions::default();
            zip.start_file("profile/Default/Cookies", opts).unwrap();
            zip.write_all(b"abc").unwrap();
            zip.finish().unwrap();
        }
        let err = unpack_portable_bundle(&buf, &std::env::temp_dir().join("bad_bundle_unpack"))
            .unwrap_err();
        assert!(matches!(err, ApiError::BadRequest(_)));
    }
}
