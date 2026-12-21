use std::path::{Component, Path, PathBuf};

use super::BrowserProfile;

pub(super) fn validate_profile_id(raw: &str) -> anyhow::Result<&str> {
    let id = raw.trim();
    if id.is_empty() || id.contains('/') || id.contains('\\') || id.contains('\0') {
        anyhow::bail!("Invalid browser profile id '{}'", raw);
    }
    let mut comps = Path::new(id).components();
    match (comps.next(), comps.next()) {
        (Some(Component::Normal(_)), None) => Ok(id),
        _ => anyhow::bail!("Invalid browser profile id '{}'", raw),
    }
}

pub fn calculate_dir_size(dir: &Path) -> u64 {
    crate::resolver::paths::calculate_dir_size(dir).unwrap_or(0)
}

impl BrowserProfile {
    pub fn get_sandbox_dir(&self, base_dir: &Path) -> PathBuf {
        base_dir.join("profiles").join(&self.id)
    }

    /// Persists profile metadata to ~/.operon/browser/profiles/<id>/profile.json.
    pub fn save(&self, base_dir: &Path) -> anyhow::Result<PathBuf> {
        validate_profile_id(&self.id)?;
        let dir = self.get_sandbox_dir(base_dir);
        std::fs::create_dir_all(&dir)?;
        let meta_path = dir.join("profile.json");
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(&meta_path, json)?;
        Ok(meta_path)
    }

    /// Loads a profile by ID, ID-prefix, or Name from ~/.operon/browser/profiles/.
    pub fn load(id_or_name: &str, base_dir: &Path) -> anyhow::Result<Self> {
        let target = id_or_name.trim();
        let profiles_dir = base_dir.join("profiles");

        if validate_profile_id(target).is_ok() {
            let direct_path = profiles_dir.join(target).join("profile.json");
            if direct_path.exists() {
                let content = std::fs::read_to_string(&direct_path)?;
                let profile = serde_json::from_str::<BrowserProfile>(&content)?;
                validate_profile_id(&profile.id)?;
                return Ok(profile);
            }
        }

        let all = Self::list_all(base_dir)?;
        if let Some(matched) = all.iter().find(|p| {
            p.id.eq_ignore_ascii_case(target)
                || p.name.eq_ignore_ascii_case(target)
                || p.id.starts_with(target)
        }) {
            return Ok(matched.clone());
        }

        anyhow::bail!(
            "Browser profile '{}' not found in {}",
            target,
            profiles_dir.display()
        )
    }

    /// Scans and returns all stored browser profiles.
    pub fn list_all(base_dir: &Path) -> anyhow::Result<Vec<Self>> {
        let profiles_dir = base_dir.join("profiles");
        if !profiles_dir.exists() {
            return Ok(vec![]);
        }

        let mut profiles = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&profiles_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    let meta_file = path.join("profile.json");
                    let profile_opt = std::fs::read_to_string(&meta_file)
                        .ok()
                        .and_then(|c| serde_json::from_str::<BrowserProfile>(&c).ok());
                    if let Some(profile) = profile_opt {
                        profiles.push(profile);
                    }
                }
            }
        }
        profiles.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(profiles)
    }

    /// Deletes a browser profile and cleans up its sandbox directory.
    pub fn delete(id_or_name: &str, base_dir: &Path) -> anyhow::Result<bool> {
        let profile = Self::load(id_or_name, base_dir)?;
        validate_profile_id(&profile.id)?;
        let sandbox_dir = profile.get_sandbox_dir(base_dir);
        if sandbox_dir.exists() {
            std::fs::remove_dir_all(&sandbox_dir)?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Calculates total disk footprint in bytes for this profile's sandbox.
    pub fn calculate_disk_size(&self, base_dir: &Path) -> u64 {
        calculate_dir_size(&self.get_sandbox_dir(base_dir))
    }

    /// Packs this profile's sandbox into a compressed .tar.zst archive, stripping cache bloat.
    pub fn pack(
        &self,
        base_dir: &Path,
        output_archive: Option<&Path>,
    ) -> anyhow::Result<crate::packer::PackReport> {
        let sandbox_dir = self.get_sandbox_dir(base_dir);
        let default_out = sandbox_dir.with_extension("tar.zst");
        let target_out = output_archive.unwrap_or(&default_out);
        crate::packer::ProfilePacker::pack(&sandbox_dir, target_out, Some(3))
    }

    /// Restores a profile from a .tar.zst archive into the SSOT sandbox directory.
    pub fn unpack_archive(
        archive_path: &Path,
        base_dir: &Path,
        expected_hash: Option<&str>,
    ) -> anyhow::Result<Self> {
        struct TempDirGuard {
            path: PathBuf,
            armed: bool,
        }
        impl Drop for TempDirGuard {
            fn drop(&mut self) {
                if self.armed {
                    let _ = std::fs::remove_dir_all(&self.path);
                }
            }
        }

        let profiles_dir = base_dir.join("profiles");
        std::fs::create_dir_all(&profiles_dir)?;
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let temp_dir = profiles_dir.join(format!(".unpack-{}-{}", std::process::id(), nonce));
        let mut temp_guard = TempDirGuard {
            path: temp_dir.clone(),
            armed: true,
        };

        let report = crate::packer::ProfilePacker::unpack(archive_path, &temp_dir, expected_hash)?;

        let meta_file = temp_dir.join("profile.json");
        if !meta_file.exists() {
            return Err(anyhow::anyhow!(
                "Archive does not contain a valid profile.json metadata file"
            ));
        }

        let content = std::fs::read_to_string(&meta_file)?;
        let mut profile = serde_json::from_str::<BrowserProfile>(&content)?;
        validate_profile_id(&profile.id)?;
        profile.storage_hash = Some(report.sha256_hash);
        profile.storage_size_bytes = Some(archive_path.metadata().map(|m| m.len()).unwrap_or(0));

        let final_dir = profile.get_sandbox_dir(base_dir);
        let backup_dir = profiles_dir.join(format!(".bak-{}-{}", std::process::id(), nonce));
        let had_existing = final_dir.exists();
        if had_existing {
            std::fs::rename(&final_dir, &backup_dir)?;
        }
        if let Err(err) = std::fs::rename(&temp_dir, &final_dir) {
            if had_existing {
                let _ = std::fs::rename(&backup_dir, &final_dir);
            }
            return Err(err.into());
        }
        temp_guard.armed = false;
        if had_existing {
            let _ = std::fs::remove_dir_all(&backup_dir);
        }
        profile.save(base_dir)?;
        Ok(profile)
    }
}
