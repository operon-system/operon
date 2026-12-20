use std::path::{Path, PathBuf};

/// Synchronous lookup of the relative base folder where browser profiles are saved.
pub fn get_browsers_base_path_sync(data_dir: &str) -> String {
    let settings_path = Path::new(data_dir).join("settings.json");
    if let Ok(content) = std::fs::read_to_string(&settings_path)
        && let Ok(json) = serde_json::from_str::<serde_json::Value>(&content)
        && let Some(path) = json.get("browsersPath").and_then(|p| p.as_str())
    {
        return path.to_string();
    }
    "browsers".to_string()
}

/// Get relative base folder where browser profiles are saved
pub async fn get_browsers_base_path(data_dir: &str) -> String {
    let settings_path = Path::new(data_dir).join("settings.json");
    if let Ok(content) = tokio::fs::read_to_string(&settings_path).await
        && let Ok(json) = serde_json::from_str::<serde_json::Value>(&content)
        && let Some(path) = json.get("browsersPath").and_then(|p| p.as_str())
    {
        return path.to_string();
    }
    "browsers".to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileStorageMode {
    Dir,
    Zip,
    Missing,
}

impl ProfileStorageMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Dir => "dir",
            Self::Zip => "zip",
            Self::Missing => "missing",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileStorageLocation {
    pub dir: PathBuf,
    pub zip_path: PathBuf,
    pub mode: ProfileStorageMode,
    pub has_cookies_db: bool,
}

fn has_cookies_db_in_dir(profile_dir: &Path) -> bool {
    profile_dir
        .join("Default")
        .join("Network")
        .join("Cookies")
        .is_file()
        || profile_dir.join("Default").join("Cookies").is_file()
}

/// Resolves storage using pre-fetched `base_rel` and `ssot_profiles_dir` to avoid repeated disk reads.
pub fn resolve_profile_storage_with_base(
    id: &str,
    data_dir: &str,
    base_rel: &str,
    ssot_profiles_dir: &Path,
) -> ProfileStorageLocation {
    let root = PathBuf::from(data_dir).join(base_rel);
    let data_profile_dir = root.join(id);
    let zip_path = root.join(format!("{}.zip", id));
    let ssot_dir = ssot_profiles_dir.join(id);

    if data_profile_dir.is_dir() {
        let has_cookies_db = has_cookies_db_in_dir(&data_profile_dir);
        ProfileStorageLocation {
            dir: data_profile_dir,
            zip_path,
            mode: ProfileStorageMode::Dir,
            has_cookies_db,
        }
    } else if zip_path.is_file() {
        let non_empty_zip = std::fs::metadata(&zip_path)
            .map(|m| m.len() > 22)
            .unwrap_or(false);
        ProfileStorageLocation {
            dir: data_profile_dir,
            zip_path,
            mode: ProfileStorageMode::Zip,
            has_cookies_db: non_empty_zip,
        }
    } else if ssot_dir.is_dir() {
        let has_cookies_db = has_cookies_db_in_dir(&ssot_dir);
        ProfileStorageLocation {
            dir: ssot_dir,
            zip_path,
            mode: ProfileStorageMode::Dir,
            has_cookies_db,
        }
    } else {
        ProfileStorageLocation {
            dir: data_profile_dir,
            zip_path,
            mode: ProfileStorageMode::Missing,
            has_cookies_db: false,
        }
    }
}

/// Single source of truth for locating a browser profile's on-disk storage folder or `.zip` archive.
pub fn resolve_profile_storage(id: &str, data_dir: &str) -> ProfileStorageLocation {
    let base_rel = get_browsers_base_path_sync(data_dir);
    let ssot_profiles_dir = browser::BrowserProfile::default_profiles_dir();
    resolve_profile_storage_with_base(id, data_dir, &base_rel, &ssot_profiles_dir)
}

/// Resolves the storage directory path, persistence mode (`"dir" | "zip" | "missing"`),
/// and whether a Chromium Cookies database or non-empty archive exists on disk using pre-fetched base paths.
pub fn inspect_profile_storage_with_base(
    id: &str,
    data_dir: &str,
    base_rel: &str,
    ssot_profiles_dir: &Path,
) -> (String, String, bool) {
    let loc = resolve_profile_storage_with_base(id, data_dir, base_rel, ssot_profiles_dir);
    (
        loc.dir.to_string_lossy().to_string(),
        loc.mode.as_str().to_string(),
        loc.has_cookies_db,
    )
}

/// Resolves the storage directory path, persistence mode (`"dir" | "zip" | "missing"`),
/// and whether a Chromium Cookies database or non-empty archive exists on disk.
pub fn inspect_profile_storage(id: &str, data_dir: &str) -> (String, String, bool) {
    let loc = resolve_profile_storage(id, data_dir);
    (
        loc.dir.to_string_lossy().to_string(),
        loc.mode.as_str().to_string(),
        loc.has_cookies_db,
    )
}

pub fn should_skip_zip_entry(name: &str, ignore_patterns: &[&str]) -> bool {
    let norm = name.trim_matches('/');
    let file_name = norm.rsplit('/').next().unwrap_or(norm);

    ignore_patterns.iter().any(|&raw_pat| {
        if let Some(dir_pat) = raw_pat.strip_suffix('/') {
            norm == dir_pat
                || norm.starts_with(&format!("{dir_pat}/"))
                || norm.ends_with(&format!("/{dir_pat}"))
                || norm.contains(&format!("/{dir_pat}/"))
        } else if let Some(ext_pat) = raw_pat.strip_prefix('*') {
            file_name.ends_with(ext_pat)
        } else if let Some(prefix_pat) = raw_pat.strip_suffix('*') {
            file_name.starts_with(prefix_pat)
        } else {
            file_name == raw_pat || norm == raw_pat
        }
    })
}

pub fn append_entry_to_zip<W: std::io::Write + std::io::Seek>(
    zip: &mut zip::ZipWriter<W>,
    path: &Path,
    name: &str,
    options: zip::write::SimpleFileOptions,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    if path.is_dir() {
        zip.add_directory(name, options)?;
    } else if path.is_file() {
        zip.start_file(name, options)?;
        let mut f = std::fs::File::open(path)?;
        std::io::copy(&mut f, zip)?;
    }
    Ok(())
}

/// Compress an inactive browser profile directory into an archive .zip
pub async fn zip_browser_folder(
    id: &str,
    data_dir: &str,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let browsers_base_path = get_browsers_base_path(data_dir).await;

    let user_data_dir = PathBuf::from(data_dir).join(&browsers_base_path).join(id);

    let zip_path = PathBuf::from(data_dir)
        .join(&browsers_base_path)
        .join(format!("{}.zip", id));
    let tmp_zip_path = PathBuf::from(data_dir)
        .join(&browsers_base_path)
        .join(format!("{}.zip.tmp", id));

    if !user_data_dir.exists() {
        return Ok(());
    }

    // Pre-sanitize profile before zipping: remove locks and volatile cache
    crate::core::browser::sanitize_browser_profile(&user_data_dir, false).await;

    let user_data_dir_clone = user_data_dir.clone();
    let zip_path_clone = zip_path.clone();
    let tmp_zip_path_clone = tmp_zip_path.clone();

    tokio::task::spawn_blocking(move || {
        let write_result = (|| -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
            let file = std::fs::File::create(&tmp_zip_path_clone)?;
            let mut zip = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated)
                .unix_permissions(0o755);

            let mut dirs = vec![user_data_dir_clone.clone()];
            while let Some(dir) = dirs.pop() {
                let entries = std::fs::read_dir(&dir)?;

                for entry in entries {
                    let entry = entry?;
                    let path = entry.path();
                    let name = path
                        .strip_prefix(&user_data_dir_clone)
                        .unwrap_or(path.as_path())
                        .to_string_lossy()
                        .replace("\\", "/");

                    // Note: `DEFAULT_PROFILE_IGNORE` never skips `Network/` (Chrome 96+ cookies live in `Default/Network/Cookies`).
                    if should_skip_zip_entry(&name, browser::DEFAULT_PROFILE_IGNORE) {
                        continue;
                    }
                    if entry.file_type()?.is_symlink() {
                        continue;
                    }

                    if path.is_dir() {
                        dirs.push(path.clone());
                    }
                    append_entry_to_zip(&mut zip, &path, &name, options)?;
                }
            }
            let file = zip.finish()?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&tmp_zip_path_clone, &zip_path_clone)?;
            Ok(())
        })();

        if let Err(e) = write_result {
            let _ = std::fs::remove_file(&tmp_zip_path_clone);
            return Err(e);
        }
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    })
    .await??;

    tokio::fs::remove_dir_all(user_data_dir).await?;
    Ok(())
}

/// Restore a browser profile from a compressed .zip archive
pub async fn unzip_browser_folder(
    id: &str,
    data_dir: &str,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let browsers_base_path = get_browsers_base_path(data_dir).await;

    let user_data_dir = PathBuf::from(data_dir).join(&browsers_base_path).join(id);

    let zip_path = PathBuf::from(data_dir)
        .join(&browsers_base_path)
        .join(format!("{}.zip", id));

    if !zip_path.exists() {
        return Ok(());
    }

    if user_data_dir.exists() {
        tracing::warn!(
            "Browser folder already exists alongside zip. Skipping unzip to preserve crash state."
        );
        return Ok(());
    }

    let user_data_dir_clone = user_data_dir.clone();
    let zip_path_clone = zip_path.clone();

    tokio::task::spawn_blocking(move || {
        let file = std::fs::File::open(&zip_path_clone)?;
        let mut archive = zip::ZipArchive::new(file)?;

        for i in 0..archive.len() {
            let mut file = archive.by_index(i)?;
            let outpath = match file.enclosed_name() {
                Some(path) => user_data_dir_clone.join(path),
                None => continue,
            };

            if file.is_dir() {
                std::fs::create_dir_all(&outpath)?;
            } else {
                if let Some(p) = outpath.parent()
                    && !p.exists()
                {
                    std::fs::create_dir_all(p)?;
                }
                let mut outfile = std::fs::File::create(&outpath)?;
                std::io::copy(&mut file, &mut outfile)?;
            }
        }
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    })
    .await??;

    let _ = tokio::fs::remove_file(zip_path).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Seek, SeekFrom, Write};

    struct FailingWriter {
        fail_after: usize,
        written: usize,
    }

    impl Write for FailingWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if self.written >= self.fail_after {
                return Err(std::io::Error::other("simulated disk full"));
            }
            let allowed = (self.fail_after - self.written).min(buf.len());
            self.written += allowed;
            Ok(allowed)
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    impl Seek for FailingWriter {
        fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
            match pos {
                SeekFrom::Start(n) => Ok(n),
                SeekFrom::Current(_) | SeekFrom::End(_) => Ok(self.written as u64),
            }
        }
    }

    #[tokio::test]
    async fn test_zip_browser_folder_happy_path() {
        let base = std::env::temp_dir().join(format!("operon_archive_ok_{}", uuid::Uuid::new_v4()));
        let profile_id = "profile-happy";
        let cookies_dir = base.join("browsers").join(profile_id).join("Default");
        std::fs::create_dir_all(&cookies_dir).unwrap();
        let cookies_file = cookies_dir.join("Cookies");
        std::fs::write(&cookies_file, b"cookie-payload-v1").unwrap();

        let data_dir = base.to_string_lossy().to_string();
        zip_browser_folder(profile_id, &data_dir).await.unwrap();

        let user_data_dir = base.join("browsers").join(profile_id);
        let zip_path = base.join("browsers").join(format!("{}.zip", profile_id));
        let tmp_path = base
            .join("browsers")
            .join(format!("{}.zip.tmp", profile_id));

        assert!(
            !user_data_dir.exists(),
            "user_data_dir should be removed after zip"
        );
        assert!(zip_path.exists(), "<id>.zip should exist");
        assert!(!tmp_path.exists(), "<id>.zip.tmp should not remain");

        let file = std::fs::File::open(&zip_path).unwrap();
        let mut archive = zip::ZipArchive::new(file).unwrap();
        let mut entry = archive.by_name("Default/Cookies").unwrap();
        let mut contents = Vec::new();
        entry.read_to_end(&mut contents).unwrap();
        assert_eq!(contents, b"cookie-payload-v1");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn test_zip_browser_folder_preserves_profile_on_error() {
        let base =
            std::env::temp_dir().join(format!("operon_archive_err_{}", uuid::Uuid::new_v4()));
        let profile_id = "profile-err";
        let default_dir = base.join("browsers").join(profile_id).join("Default");
        std::fs::create_dir_all(&default_dir).unwrap();
        let cookies_file = default_dir.join("Cookies");
        std::fs::write(&cookies_file, b"important-session-data").unwrap();

        #[cfg(windows)]
        let _locked_handle = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .share_mode(0)
                .open(&cookies_file)
                .unwrap()
        };

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&cookies_file, std::fs::Permissions::from_mode(0o000))
                .unwrap();
        }

        let data_dir = base.to_string_lossy().to_string();
        let res = zip_browser_folder(profile_id, &data_dir).await;
        assert!(
            res.is_err(),
            "zip_browser_folder must propagate open/read error"
        );

        #[cfg(windows)]
        drop(_locked_handle);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&cookies_file, std::fs::Permissions::from_mode(0o644))
                .unwrap();
        }

        let user_data_dir = base.join("browsers").join(profile_id);
        let zip_path = base.join("browsers").join(format!("{}.zip", profile_id));
        let tmp_path = base
            .join("browsers")
            .join(format!("{}.zip.tmp", profile_id));

        assert!(
            user_data_dir.exists(),
            "user_data_dir must be preserved on error"
        );
        assert_eq!(
            std::fs::read(&cookies_file).unwrap(),
            b"important-session-data"
        );
        assert!(!zip_path.exists(), "partial <id>.zip must not exist");
        assert!(!tmp_path.exists(), "<id>.zip.tmp must be cleaned up");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_append_entry_to_zip_propagates_write_error() {
        let base = std::env::temp_dir().join(format!("operon_append_err_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&base).unwrap();
        let src_file = base.join("data.bin");
        std::fs::write(&src_file, vec![b'x'; 4096]).unwrap();

        let writer = FailingWriter {
            fail_after: 16,
            written: 0,
        };
        let mut zip = zip::ZipWriter::new(writer);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);

        let res = append_entry_to_zip(&mut zip, &src_file, "data.bin", options);
        assert!(
            res.is_err(),
            "append_entry_to_zip must propagate write/copy error"
        );

        let _ = std::fs::remove_dir_all(&base);
    }
}
