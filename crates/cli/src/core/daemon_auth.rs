use std::path::{Path, PathBuf};

/// Resolves `<root>/daemon/daemon.token`.
pub fn get_token_file_path(data_dir: &str) -> PathBuf {
    Path::new(data_dir)
        .join(crate::constants::DIR_WORKER)
        .join(crate::constants::FILE_WORKER_TOKEN)
}

/// Returns `DATA_DIR` when set and non-empty, otherwise `canonical_ssot_dir()` (`~/.operon`).
pub fn canonical_token_file_root() -> PathBuf {
    if let Ok(data_dir) = std::env::var(crate::constants::ENV_DATA_DIR) {
        let trimmed = data_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    crate::config::canonical_ssot_dir()
}

/// Returns `OPERON_DAEMON_TOKEN` if explicitly configured, or a 256-bit random hex token.
pub fn generate_daemon_token() -> String {
    if let Ok(explicit) = std::env::var(crate::constants::ENV_DAEMON_TOKEN) {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    format!(
        "{}{}",
        uuid::Uuid::new_v4().simple(),
        uuid::Uuid::new_v4().simple()
    )
}

/// Writes the ephemeral daemon token file under `<data_dir>/daemon/daemon.token`,
/// enforcing `0600` permissions on Unix.
pub fn write_daemon_token_file(data_dir: &str, token: &str) -> std::io::Result<PathBuf> {
    let path = get_token_file_path(data_dir);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(&path, format!("{token}\n"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(path)
}

/// Writes the ephemeral daemon token file under `canonical_token_file_root()`.
pub fn write_canonical_daemon_token_file(token: &str) -> std::io::Result<PathBuf> {
    let root = canonical_token_file_root();
    write_daemon_token_file(&root.to_string_lossy(), token)
}

/// Reads the daemon token from `<root>/daemon/daemon.token` if present and non-empty.
pub fn read_daemon_token_from_root(root: &Path) -> Option<String> {
    let path = get_token_file_path(&root.to_string_lossy());
    let raw = std::fs::read_to_string(path).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Reads the active loopback token from `OPERON_DAEMON_TOKEN`, `DATA_DIR/daemon/daemon.token`,
/// or `~/.operon/daemon/daemon.token`.
pub fn read_local_daemon_token() -> Option<String> {
    if let Ok(explicit) = std::env::var(crate::constants::ENV_DAEMON_TOKEN) {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }

    let mut roots = Vec::new();
    if let Ok(data_dir) = std::env::var(crate::constants::ENV_DATA_DIR) {
        let trimmed = data_dir.trim();
        if !trimmed.is_empty() {
            roots.push(PathBuf::from(trimmed));
        }
    }
    roots.push(crate::config::canonical_ssot_dir());

    for root in roots {
        if let Some(token) = read_daemon_token_from_root(&root) {
            return Some(token);
        }
    }
    None
}

/// Constant-time string comparison for bearer token checks.
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let a_bytes = a.as_bytes();
    let b_bytes = b.as_bytes();
    if a_bytes.len() != b_bytes.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a_bytes.iter().zip(b_bytes.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir()
                .join(format!("operon-daemon-auth-test-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&path).expect("create temp test dir");
            Self(path)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn write_and_read_daemon_token_round_trip_at_root() {
        let tmp = TempDir::new();
        let root_str = tmp.0.to_string_lossy().to_string();
        let expected_path = tmp
            .0
            .join(crate::constants::DIR_WORKER)
            .join(crate::constants::FILE_WORKER_TOKEN);

        let token = "test-loopback-token-0123456789abcdef";
        let written_path = write_daemon_token_file(&root_str, token).expect("write token file");

        assert_eq!(written_path, expected_path);
        assert!(expected_path.is_file());
        assert_eq!(read_daemon_token_from_root(&tmp.0).as_deref(), Some(token));
    }
}
