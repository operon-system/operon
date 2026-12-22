use std::path::{Path, PathBuf};

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rand::RngCore;
use sha2::{Digest, Sha256};

pub const ACCESS_TOKEN_PREFIX: &str = "opn_tok_";

/// Computes lowercase hex SHA-256 hash for an access token.
pub fn hash_access_token(raw: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(raw.as_bytes());
    hex::encode(hasher.finalize())
}

/// Generates a new access token `(raw_token, display_prefix, sha256_hex_hash)`.
pub fn generate_access_token() -> (String, String, String) {
    let mut bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    let encoded = URL_SAFE_NO_PAD.encode(bytes);
    let raw = format!("{ACCESS_TOKEN_PREFIX}{encoded}");
    let prefix_len = (ACCESS_TOKEN_PREFIX.len() + 4).min(raw.len());
    let prefix = raw[..prefix_len].to_string();
    let hash = hash_access_token(&raw);
    (raw, prefix, hash)
}

/// Resolves `<root>/gateway/gateway.token`.
pub fn get_token_file_path(data_dir: &str) -> PathBuf {
    Path::new(data_dir)
        .join(crate::constants::DIR_WORKER)
        .join(crate::constants::FILE_WORKER_TOKEN)
}

/// Returns `DATA_DIR` when set and non-empty, otherwise `~/.operon` (SSOT).
pub fn canonical_token_file_root() -> PathBuf {
    crate::config::canonical_ssot_dir()
}

fn normalize_lexical_path(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if let Some(Component::Normal(_)) = normalized.components().next_back() {
                    normalized.pop();
                } else if !matches!(
                    normalized.components().next_back(),
                    Some(Component::RootDir | Component::Prefix(_))
                ) {
                    normalized.push(component);
                }
            }
            other => normalized.push(other),
        }
    }
    normalized
}

fn normalize_path_for_compare(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| normalize_lexical_path(path))
}

/// Returns `OPERON_GATEWAY_TOKEN` if explicitly configured, or a 256-bit random hex token.
pub fn generate_gateway_token() -> String {
    if let Ok(explicit) = std::env::var(crate::constants::ENV_GATEWAY_TOKEN) {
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

/// Resolves the root directory where `gateway/gateway.token` should be stored.
/// Uses `$DATA_DIR` or explicit non-default `--data-dir`, otherwise `~/.operon` (SSOT).
pub fn resolve_token_file_root(data_dir: &str) -> PathBuf {
    let default_data_dir = crate::config::canonical_ssot_dir().join(crate::constants::DIR_DATA);
    if normalize_path_for_compare(Path::new(data_dir))
        == normalize_path_for_compare(&default_data_dir)
    {
        canonical_token_file_root()
    } else {
        PathBuf::from(data_dir)
    }
}

/// Writes the ephemeral gateway token file under `<data_dir>/gateway/gateway.token`,
/// enforcing `0600` permissions on Unix.
pub fn write_gateway_token_file(data_dir: &str, token: &str) -> std::io::Result<PathBuf> {
    let path = get_token_file_path(data_dir);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    crate::core::secrets::write_private_file(&path, format!("{token}\n").as_bytes())?;
    Ok(path)
}

/// Reads the gateway token from `<root>/gateway/gateway.token` if present and non-empty.
pub fn read_gateway_token_from_root(root: &Path) -> Option<String> {
    let path = get_token_file_path(&root.to_string_lossy());
    let raw = std::fs::read_to_string(path).ok()?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Reads the active loopback token from `OPERON_GATEWAY_TOKEN`, `DATA_DIR/gateway/gateway.token`,
/// or `~/.operon/gateway/gateway.token`.
pub fn read_local_gateway_token() -> Option<String> {
    if let Ok(explicit) = std::env::var(crate::constants::ENV_GATEWAY_TOKEN) {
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
        if let Some(token) = read_gateway_token_from_root(&root) {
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
                .join(format!("operon-gateway-auth-test-{}", uuid::Uuid::new_v4()));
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
    fn write_and_read_gateway_token_round_trip_at_root() {
        let tmp = TempDir::new();
        let root_str = tmp.0.to_string_lossy().to_string();
        let expected_path = tmp
            .0
            .join(crate::constants::DIR_WORKER)
            .join(crate::constants::FILE_WORKER_TOKEN);

        let token = "test-loopback-token-0123456789abcdef";
        let written_path = write_gateway_token_file(&root_str, token).expect("write token file");

        assert_eq!(written_path, expected_path);
        assert!(expected_path.is_file());
        assert_eq!(read_gateway_token_from_root(&tmp.0).as_deref(), Some(token));
    }

    #[test]
    fn resolve_token_file_root_uses_ssot_for_default_data_dir_and_keeps_custom_dir() {
        let ssot = crate::config::canonical_ssot_dir();
        let default_data_dir = ssot.join(crate::constants::DIR_DATA);
        assert_eq!(
            resolve_token_file_root(&default_data_dir.to_string_lossy()),
            canonical_token_file_root()
        );

        let non_canonical_default = ssot
            .join(".")
            .join("tmp")
            .join("..")
            .join(crate::constants::DIR_DATA);
        assert_eq!(
            resolve_token_file_root(&non_canonical_default.to_string_lossy()),
            canonical_token_file_root()
        );

        assert_eq!(
            normalize_lexical_path(Path::new("/../operon/./data/../data")),
            PathBuf::from("/operon/data")
        );

        let custom = std::env::temp_dir().join("operon-custom-instance");
        assert_eq!(resolve_token_file_root(&custom.to_string_lossy()), custom);
    }
}
