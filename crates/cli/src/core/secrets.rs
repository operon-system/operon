//! Local Secret Store for Operon — encrypted at rest with AES-256-GCM.
//!
//! SSOT location: `~/.operon/system/secrets.json` (resolved from `DATA_DIR`).
//! Key material: `SECRET_KEY` env (base64 or hex, 32 bytes) or `~/.operon/system/.secret_key`
//! (64 hex chars, auto-generated on first write with `0600`).
//!
//! Workflows reference values as `{{secrets.<name>}}` — the value never lives in the
//! workflow graph, the job payload, or (optionally) the logs (see `SecretMasker`).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use rand::RngCore;

static SECRET_STORE_WRITE_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

pub const FILE_SECRETS_JSON: &str = "secrets.json";
pub const FILE_SECRET_KEY: &str = ".secret_key";
pub const ENV_SECRET_KEY: &str = "SECRET_KEY";
pub const SSOT_DIR_NAME: &str = ".operon";

const WIRE_VERSION: u64 = 1;
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;
const FIELD_ENVELOPE_PREFIX: &str = "enc:v1:";

/// Resolves the Secret Store directory (`<ssot>/system`).
pub fn resolve_system_dir() -> PathBuf {
    let root = std::env::var(crate::constants::ENV_DATA_DIR)
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var("HOME")
                .or_else(|_| std::env::var("USERPROFILE"))
                .ok()
                .map(|h| PathBuf::from(h).join(SSOT_DIR_NAME))
        })
        .unwrap_or_else(|| PathBuf::from(SSOT_DIR_NAME));
    root.join("system")
}

/// A local, encrypted-at-rest key/value store for workflow secrets.
#[derive(Debug, Clone)]
pub struct SecretStore {
    dir: PathBuf,
}

impl Default for SecretStore {
    fn default() -> Self {
        Self::new()
    }
}

impl SecretStore {
    pub fn new() -> Self {
        Self {
            dir: resolve_system_dir(),
        }
    }

    pub fn with_dir(dir: PathBuf) -> Self {
        Self { dir }
    }

    pub fn for_data_dir(data_dir: &str) -> Self {
        let base = std::path::Path::new(data_dir);
        let system_dir = if base.file_name().and_then(|s| s.to_str()) == Some("data") {
            base.parent().unwrap_or(base).join("system")
        } else {
            base.join("system")
        };
        Self::with_dir(system_dir)
    }

    pub fn dir(&self) -> &PathBuf {
        &self.dir
    }

    fn secrets_path(&self) -> PathBuf {
        self.dir.join(FILE_SECRETS_JSON)
    }

    fn key_path(&self) -> PathBuf {
        self.dir.join(FILE_SECRET_KEY)
    }

    /// Resolves the 32-byte key from `SECRET_KEY` env or disk (never stale across rotations).
    fn load_key(&self) -> Result<[u8; KEY_LEN], String> {
        if let Ok(raw) = std::env::var(ENV_SECRET_KEY) {
            let raw = raw.trim().to_string();
            if !raw.is_empty() {
                return decode_key(&raw);
            }
        }
        let kp = self.key_path();
        if let Ok(content) = std::fs::read_to_string(&kp) {
            return decode_key(content.trim());
        }
        Err(format!(
            "No Secret Store key found. Set {} env or run `opn secret init`.",
            ENV_SECRET_KEY
        ))
    }

    fn with_process_lock<T>(&self, f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        let _guard = SECRET_STORE_WRITE_LOCK
            .lock()
            .map_err(|_| "Secret store write lock poisoned".to_string())?;
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let lock_path = self.dir.join(".secrets.lock");
        let lock_file = open_private_rw(&lock_path).map_err(|e| e.to_string())?;
        lock_file.lock().map_err(|e| e.to_string())?;
        let result = f();
        let _ = lock_file.unlock();
        result
    }

    /// Generates a fresh key file (0600) if none exists. Returns the key.
    pub fn ensure_key(&self) -> Result<[u8; KEY_LEN], String> {
        if let Ok(k) = self.load_key() {
            return Ok(k);
        }
        self.with_process_lock(|| self.ensure_key_unlocked())
    }

    fn ensure_key_unlocked(&self) -> Result<[u8; KEY_LEN], String> {
        if let Ok(k) = self.load_key() {
            return Ok(k);
        }
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let mut key = [0u8; KEY_LEN];
        rand::rngs::OsRng.fill_bytes(&mut key);
        let hex_key: String = key.iter().map(|b| format!("{:02x}", b)).collect();
        let kp = self.key_path();
        use std::io::Write;
        let mut opts = std::fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        match opts.open(&kp) {
            Ok(mut file) => {
                file.write_all(hex_key.as_bytes())
                    .map_err(|e| e.to_string())?;
                Ok(key)
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => self.load_key(),
            Err(e) => Err(e.to_string()),
        }
    }

    /// Loads all secrets. Supports the encrypted wire format and a legacy plaintext
    /// map (dev only, values that are plain JSON strings).
    pub fn load_all(&self) -> Result<BTreeMap<String, String>, String> {
        let path = self.secrets_path();
        if !path.exists() {
            return Ok(BTreeMap::new());
        }
        let raw = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        let v: serde_json::Value =
            serde_json::from_str(&raw).map_err(|e| format!("Invalid secrets.json: {}", e))?;

        let obj = v
            .as_object()
            .ok_or_else(|| "secrets.json must be a JSON object".to_string())?;

        // Encrypted envelope?
        if obj.contains_key("ciphertext") {
            let nonce_b64 = obj.get("nonce").and_then(|n| n.as_str()).unwrap_or("");
            let ct_b64 = obj.get("ciphertext").and_then(|n| n.as_str()).unwrap_or("");
            let key = self.load_key()?;
            let plaintext = decrypt(&key, nonce_b64, ct_b64)?;
            return serde_json::from_str(&plaintext)
                .map_err(|e| format!("Decrypted payload is not a JSON map: {}", e));
        }

        // Legacy plaintext map (dev) — accept `{name: value}` of strings.
        let mut out = BTreeMap::new();
        for (k, val) in obj {
            if let Some(s) = val.as_str() {
                out.insert(k.clone(), s.to_string());
            }
        }
        Ok(out)
    }

    pub fn save_all(&self, map: &BTreeMap<String, String>) -> Result<(), String> {
        self.with_process_lock(|| self.save_all_unlocked(map))
    }

    fn save_all_unlocked(&self, map: &BTreeMap<String, String>) -> Result<(), String> {
        std::fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        let key = self.ensure_key_unlocked()?;
        let plaintext = serde_json::to_string(map).map_err(|e| e.to_string())?;
        let (nonce_b64, ct_b64) = encrypt(&key, &plaintext)?;
        let wire = serde_json::json!({
            "version": WIRE_VERSION,
            "alg": "AES-256-GCM",
            "nonce": nonce_b64,
            "ciphertext": ct_b64,
        });
        let path = self.secrets_path();
        let tmp_path = self
            .dir
            .join(format!("{}.tmp.{}", FILE_SECRETS_JSON, std::process::id()));
        write_private_file(
            &tmp_path,
            serde_json::to_string_pretty(&wire)
                .map_err(|e| e.to_string())?
                .as_bytes(),
        )
        .map_err(|e| e.to_string())?;
        std::fs::rename(&tmp_path, &path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp_path);
            e.to_string()
        })?;
        Ok(())
    }

    pub fn set(&self, name: &str, value: &str) -> Result<(), String> {
        if name.trim().is_empty() {
            return Err("Secret name must not be empty".to_string());
        }
        self.with_process_lock(|| {
            let mut map = self.load_all()?;
            map.insert(name.trim().to_string(), value.to_string());
            self.save_all_unlocked(&map)
        })
    }

    pub fn remove(&self, name: &str) -> Result<bool, String> {
        self.with_process_lock(|| {
            let mut map = self.load_all()?;
            let existed = map.remove(name).is_some();
            if existed {
                self.save_all_unlocked(&map)?;
            }
            Ok(existed)
        })
    }

    pub fn get(&self, name: &str) -> Result<Option<String>, String> {
        Ok(self.load_all()?.get(name).cloned())
    }

    pub fn list(&self) -> Result<Vec<String>, String> {
        Ok(self.load_all()?.into_keys().collect())
    }

    /// Encrypts an individual sensitive field value into an `enc:v1:<nonce>:<ct>` envelope.
    pub fn seal_value(&self, plaintext: &str) -> Result<String, String> {
        if plaintext.is_empty() || plaintext.starts_with(FIELD_ENVELOPE_PREFIX) {
            return Ok(plaintext.to_string());
        }
        let key = self.ensure_key()?;
        let (nonce_b64, ct_b64) = encrypt(&key, plaintext)?;
        Ok(format!("{FIELD_ENVELOPE_PREFIX}{nonce_b64}:{ct_b64}"))
    }

    /// Decrypts a sealed `enc:v1:` value; legacy unencrypted strings pass through unchanged.
    pub fn unseal_value(&self, stored: &str) -> Result<String, String> {
        let Some(rest) = stored.strip_prefix(FIELD_ENVELOPE_PREFIX) else {
            return Ok(stored.to_string());
        };
        let (nonce_b64, ct_b64) = rest
            .split_once(':')
            .ok_or_else(|| "Malformed encrypted field envelope".to_string())?;
        let key = self.load_key()?;
        decrypt(&key, nonce_b64, ct_b64)
    }

    /// Encrypts a proxy URI only when it carries credentials (`user[:pass]@host:port`).
    pub fn seal_proxy_uri(&self, uri: &str) -> Result<String, String> {
        let trimmed = uri.trim();
        let has_creds = browser::ProxyEndpoint::parse(trimmed)
            .is_ok_and(|ep| ep.username.is_some() || ep.password.is_some());
        if has_creds {
            self.seal_value(trimmed)
        } else {
            Ok(trimmed.to_string())
        }
    }

    /// Unseals a stored proxy URI for runtime upstream use (passing through plain URIs).
    pub fn unseal_proxy_uri(&self, stored: &str) -> Result<String, String> {
        self.unseal_value(stored)
    }

    /// Returns a credential-masked display URI without exposing plaintext credentials or ciphertext.
    pub fn redact_stored_proxy_uri(&self, stored: &str) -> String {
        if stored.starts_with(FIELD_ENVELOPE_PREFIX) {
            match self.unseal_value(stored) {
                Ok(plain) => browser::redact_proxy_url(&plain),
                Err(_) => "***".to_string(),
            }
        } else {
            browser::redact_proxy_url(stored)
        }
    }
}

fn open_private_rw(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(path)
}

pub(crate) fn write_private_file(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path)?;
    file.write_all(bytes)?;
    Ok(())
}

fn decode_key(raw: &str) -> Result<[u8; KEY_LEN], String> {
    // hex (64 chars)
    if raw.len() == KEY_LEN * 2 && raw.chars().all(|c| c.is_ascii_hexdigit()) {
        let mut out = [0u8; KEY_LEN];
        for i in 0..KEY_LEN {
            out[i] = u8::from_str_radix(&raw[i * 2..i * 2 + 2], 16)
                .map_err(|e| format!("bad hex key: {}", e))?;
        }
        return Ok(out);
    }
    // base64
    if let Ok(bytes) = B64.decode(raw) {
        if bytes.len() == KEY_LEN {
            let mut out = [0u8; KEY_LEN];
            out.copy_from_slice(&bytes);
            return Ok(out);
        }
    }
    // raw 32 bytes
    if raw.len() == KEY_LEN {
        let mut out = [0u8; KEY_LEN];
        out.copy_from_slice(raw.as_bytes());
        return Ok(out);
    }
    Err(format!(
        "{} must be 32 bytes (hex/base64/raw); got {} chars",
        ENV_SECRET_KEY,
        raw.len()
    ))
}

fn encrypt(key: &[u8; KEY_LEN], plaintext: &str) -> Result<(String, String), String> {
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rand::rngs::OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ct = cipher
        .encrypt(nonce, plaintext.as_bytes())
        .map_err(|e| format!("AES-GCM encrypt failed: {}", e))?;
    Ok((B64.encode(nonce_bytes), B64.encode(ct)))
}

fn decrypt(key: &[u8; KEY_LEN], nonce_b64: &str, ct_b64: &str) -> Result<String, String> {
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    let nonce_bytes = B64.decode(nonce_b64).map_err(|e| e.to_string())?;
    if nonce_bytes.len() != NONCE_LEN {
        return Err("Invalid nonce length in secrets.json".to_string());
    }
    let ct = B64.decode(ct_b64).map_err(|e| e.to_string())?;
    let pt = cipher
        .decrypt(Nonce::from_slice(&nonce_bytes), ct.as_ref())
        .map_err(|_| "AES-GCM decrypt failed (wrong key or corrupted store)".to_string())?;
    String::from_utf8(pt).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_roundtrip_with_isolated_key_file() {
        let dir = std::env::temp_dir().join(format!(
            "tq_secrets_test_{}_{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let hex_key = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
        assert_eq!(decode_key(hex_key).unwrap().len(), KEY_LEN);
        std::fs::write(dir.join(FILE_SECRET_KEY), hex_key).unwrap();

        let store = SecretStore::with_dir(dir.clone());
        store.set("hrms_password", "s3cr3t-test-value").unwrap();
        let all = store.load_all().unwrap();
        assert_eq!(
            all.get("hrms_password"),
            Some(&"s3cr3t-test-value".to_string())
        );
        // file must be an encrypted envelope (no plaintext leak)
        let raw = std::fs::read_to_string(dir.join(FILE_SECRETS_JSON)).unwrap();
        assert!(
            !raw.contains("s3cr3t-test-value"),
            "plaintext leaked into secrets.json"
        );
        assert!(raw.contains("ciphertext"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_concurrent_ensure_key_generates_single_consistent_key() {
        let dir = std::env::temp_dir().join(format!(
            "tq_secrets_race_{}_{}",
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        ));
        let _ = std::fs::remove_dir_all(&dir);

        let handles: Vec<_> = (0..8)
            .map(|i| {
                let d = dir.clone();
                std::thread::spawn(move || {
                    let store = SecretStore::with_dir(d);
                    let key = store.ensure_key().unwrap();
                    let sealed = store.seal_value(&format!("secret-{i}")).unwrap();
                    (key, sealed)
                })
            })
            .collect();

        let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let first_key = results[0].0;
        let verifier = SecretStore::with_dir(dir.clone());
        for (i, (key, sealed)) in results.iter().enumerate() {
            assert_eq!(*key, first_key);
            assert_eq!(
                verifier.unseal_value(sealed).unwrap(),
                format!("secret-{i}")
            );
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
