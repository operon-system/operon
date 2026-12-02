use std::path::{Path, PathBuf};

/// Resolves `<data_dir>/daemon/daemon.token`.
pub fn get_token_file_path(data_dir: &str) -> PathBuf {
    Path::new(data_dir)
        .join(crate::constants::DIR_WORKER)
        .join(crate::constants::FILE_WORKER_TOKEN)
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

/// Writes the ephemeral daemon token file, enforcing `0600` permissions on Unix.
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

/// Reads the active loopback token from `OPERON_DAEMON_TOKEN`, `DATA_DIR/daemon/daemon.token`,
/// or `~/.operon/daemon/daemon.token`.
pub fn read_local_daemon_token() -> Option<String> {
    if let Ok(explicit) = std::env::var(crate::constants::ENV_DAEMON_TOKEN) {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }

    let mut candidates = Vec::new();
    if let Ok(data_dir) = std::env::var(crate::constants::ENV_DATA_DIR) {
        let trimmed = data_dir.trim();
        if !trimmed.is_empty() {
            candidates.push(get_token_file_path(trimmed));
        }
    }
    candidates.push(
        crate::config::canonical_ssot_dir()
            .join(crate::constants::DIR_WORKER)
            .join(crate::constants::FILE_WORKER_TOKEN),
    );

    for path in candidates {
        if let Ok(raw) = std::fs::read_to_string(&path) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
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
