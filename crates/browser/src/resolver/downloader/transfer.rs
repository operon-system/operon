use anyhow::{Result, anyhow};
use std::env;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::broadcast;

/// Real-time progress snapshot emitted while downloading and extracting a browser driver.
#[derive(Debug, Clone)]
pub struct DownloadProgressEvent {
    pub version: String,
    pub stage: &'static str,
    pub percent: u8,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub error_code: Option<&'static str>,
    pub error: Option<String>,
}

static PROGRESS_BROADCASTER: OnceLock<broadcast::Sender<DownloadProgressEvent>> = OnceLock::new();
static TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

pub(super) fn progress_broadcaster() -> &'static broadcast::Sender<DownloadProgressEvent> {
    PROGRESS_BROADCASTER.get_or_init(|| {
        let (tx, _) = broadcast::channel(128);
        tx
    })
}

/// Subscribes to gateway-wide driver download and failure events.
pub fn subscribe_driver_downloads() -> broadcast::Receiver<DownloadProgressEvent> {
    progress_broadcaster().subscribe()
}

pub(super) fn emit_progress_event<F>(on_progress: &mut F, ev: DownloadProgressEvent)
where
    F: FnMut(DownloadProgressEvent),
{
    let _ = progress_broadcaster().send(ev.clone());
    on_progress(ev);
}

pub(super) fn next_temp_seq() -> u64 {
    TEMP_SEQ.fetch_add(1, Ordering::Relaxed)
}

/// Classifies raw download/extraction errors into stable actionable recovery codes.
pub fn classify_driver_error_code(err_msg: &str) -> &'static str {
    let lower = err_msg.to_ascii_lowercase();
    if lower.contains("driver_download_canceled") || lower.contains("canceled by user") {
        return "DRIVER_DOWNLOAD_CANCELED";
    }
    if lower.contains("checksum") || lower.contains("sha256") {
        return "DRIVER_CHECKSUM_MISMATCH";
    }
    if lower.contains("no space left")
        || lower.contains("not enough space")
        || lower.contains("disk full")
        || lower.contains("os error 112")
        || lower.contains("os error 28")
    {
        return "DRIVER_DISK_FULL";
    }
    if lower.contains("timed out") || lower.contains("timeout") {
        return "DRIVER_TIMEOUT";
    }
    if lower.contains("not found in browser manifest") {
        return "DRIVER_VERSION_NOT_FOUND";
    }
    "DRIVER_NETWORK_ERROR"
}

pub(super) struct TempDownloadGuard {
    pub(super) archive_path: Option<PathBuf>,
    pub(super) extract_dir: Option<PathBuf>,
    pub(super) armed: bool,
}

impl Drop for TempDownloadGuard {
    fn drop(&mut self) {
        if !self.armed {
            return;
        }
        if let Some(ref p) = self.archive_path {
            let _ = std::fs::remove_file(p);
        }
        if let Some(ref d) = self.extract_dir {
            let _ = std::fs::remove_dir_all(d);
        }
    }
}

pub(super) fn compute_download_percent(downloaded: u64, total: u64) -> u8 {
    if total == 0 {
        return 10;
    }
    let ratio = (downloaded as f64 / total as f64).clamp(0.0, 1.0);
    (5.0 + ratio * 80.0).round() as u8
}

/// Builds or reuses a cached proxy-aware HTTP client for runtime downloads.
pub(super) fn build_download_client(include_http_proxy: bool) -> Result<reqwest::Client> {
    type DownloadClientCache =
        std::sync::Mutex<std::collections::HashMap<Option<String>, reqwest::Client>>;
    static CLIENT_CACHE: OnceLock<DownloadClientCache> = OnceLock::new();

    let proxy_candidate = env::var("ALL_PROXY")
        .or_else(|_| env::var("all_proxy"))
        .or_else(|_| env::var("HTTPS_PROXY"))
        .or_else(|_| env::var("https_proxy"))
        .ok()
        .or_else(|| {
            if include_http_proxy {
                env::var("HTTP_PROXY")
                    .or_else(|_| env::var("http_proxy"))
                    .ok()
            } else {
                None
            }
        });

    let cache =
        CLIENT_CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some(existing) = guard.get(&proxy_candidate)
    {
        return Ok(existing.clone());
    }

    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(10))
        .connect_timeout(std::time::Duration::from_secs(30))
        .timeout(std::time::Duration::from_secs(600));

    if let Some(ref proxy_str) = proxy_candidate
        && let Ok(proxy) = reqwest::Proxy::all(proxy_str)
    {
        builder = builder.proxy(proxy);
    }

    let client = builder.build()?;
    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= 16 && !guard.contains_key(&proxy_candidate) {
            guard.clear();
        }
        guard.insert(proxy_candidate, client.clone());
    }
    Ok(client)
}

pub(super) fn extract_archive_extension(asset_name: &str) -> &str {
    if asset_name.ends_with(".tar.xz") {
        "tar.xz"
    } else if asset_name.ends_with(".zip") {
        "zip"
    } else {
        asset_name
            .rsplit_once('.')
            .map(|(_, ext)| ext)
            .unwrap_or("archive")
    }
}

pub(super) fn to_absolute_path_string(path: &Path) -> String {
    let abs_path = if !path.is_absolute() {
        env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    } else {
        path.to_path_buf()
    };
    abs_path.to_string_lossy().to_string()
}

pub(super) fn set_unix_executable_perms(exe_path: &Path, also_scan_dir: Option<&Path>) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Some(dir) = also_scan_dir
            && let Ok(entries) = std::fs::read_dir(dir)
        {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() {
                    let file_name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                    if (file_name == "chrome"
                        || file_name == "chrome-sandbox"
                        || file_name == "chrome_crashpad_handler"
                        || file_name.ends_with(".so"))
                        && let Ok(meta) = std::fs::metadata(&p)
                    {
                        let mut perms = meta.permissions();
                        perms.set_mode(0o755);
                        let _ = std::fs::set_permissions(&p, perms);
                    }
                }
            }
        }
        if let Ok(meta) = std::fs::metadata(exe_path) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = std::fs::set_permissions(exe_path, perms);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (exe_path, also_scan_dir);
    }
}

pub(crate) fn verify_expected_sha256(expected: Option<&str>, actual_hex: &str) -> Result<()> {
    let expected = expected
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow!("Missing expected SHA256 checksum for runtime asset"))?;

    if !actual_hex.eq_ignore_ascii_case(expected) {
        return Err(anyhow!(
            "SHA256 checksum mismatch!\nExpected: {}\nComputed: {}",
            expected,
            actual_hex
        ));
    }
    Ok(())
}
