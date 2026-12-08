use anyhow::{Result, anyhow};
use futures::StreamExt;
use std::env;
use std::io::Write;

use super::config::{canonical_ssot_dir, set_active_version};
use super::extractor::unpack_archive_file;
use super::paths::{
    get_platform_exe_rel_path, get_platform_key, get_runtime_dir, get_runtime_exe_path,
    resolve_data_dir,
};
use super::types::{PINNED_CHROMIUM_REVISION, PINNED_CHROMIUM_VERSION};

/// Constructs the list of official high-speed CDN download mirror URLs for Open-Source Chromium
pub fn get_download_urls(revision: &str) -> Vec<String> {
    let platform_asset = match get_platform_key() {
        "win64" => "chromium-win64.zip",
        "linux64" => "chromium-linux.zip",
        "mac-arm64" => "chromium-mac-arm64.zip",
        "mac-x64" => "chromium-mac.zip",
        _ => "chromium-win64.zip",
    };
    vec![
        // Direct Microsoft Azure Blob CDN (avoids 307 redirect and edge instability)
        format!(
            "https://playwright.download.prss.microsoft.com/dbazure/download/playwright/builds/chromium/{}/{}",
            revision, platform_asset
        ),
        // Azure Edge CDN
        format!(
            "https://playwright.azureedge.net/builds/chromium/{}/{}",
            revision, platform_asset
        ),
    ]
}

/// Constructs the primary CDN download URL for Open-Source Chromium
pub fn get_download_url(revision: &str) -> String {
    get_download_urls(revision).into_iter().next().unwrap()
}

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

struct ActiveDriverDownload {
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    aliases: Vec<String>,
    result_tx: tokio::sync::broadcast::Sender<std::result::Result<String, String>>,
}

static IN_FLIGHT_DOWNLOADS: std::sync::OnceLock<
    tokio::sync::Mutex<std::collections::HashMap<String, std::sync::Arc<ActiveDriverDownload>>>,
> = std::sync::OnceLock::new();

static PROGRESS_BROADCASTER: std::sync::OnceLock<
    tokio::sync::broadcast::Sender<DownloadProgressEvent>,
> = std::sync::OnceLock::new();

static TEMP_SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn in_flight_downloads() -> &'static tokio::sync::Mutex<
    std::collections::HashMap<String, std::sync::Arc<ActiveDriverDownload>>,
> {
    IN_FLIGHT_DOWNLOADS.get_or_init(|| tokio::sync::Mutex::new(std::collections::HashMap::new()))
}

fn progress_broadcaster() -> &'static tokio::sync::broadcast::Sender<DownloadProgressEvent> {
    PROGRESS_BROADCASTER.get_or_init(|| {
        let (tx, _) = tokio::sync::broadcast::channel(128);
        tx
    })
}

/// Subscribes to daemon-wide driver download and failure events.
pub fn subscribe_driver_downloads() -> tokio::sync::broadcast::Receiver<DownloadProgressEvent> {
    progress_broadcaster().subscribe()
}

/// Requests cancellation of any active single-flight driver download matching `version_or_query`.
pub async fn cancel_driver_download(version_or_query: &str) -> bool {
    let clean = version_or_query.trim();
    let stripped = clean.strip_prefix('v').unwrap_or(clean);
    let guard = in_flight_downloads().lock().await;
    let mut matched = false;
    for entry in guard.values() {
        if entry
            .aliases
            .iter()
            .any(|a| a.eq_ignore_ascii_case(clean) || a.eq_ignore_ascii_case(stripped))
        {
            entry
                .cancel
                .store(true, std::sync::atomic::Ordering::SeqCst);
            matched = true;
        }
    }
    matched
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

struct TempDownloadGuard {
    archive_path: Option<std::path::PathBuf>,
    extract_dir: Option<std::path::PathBuf>,
    armed: bool,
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

fn emit_progress_event<F>(on_progress: &mut F, ev: DownloadProgressEvent)
where
    F: FnMut(DownloadProgressEvent),
{
    let _ = progress_broadcaster().send(ev.clone());
    on_progress(ev);
}

fn compute_download_percent(downloaded: u64, total: u64) -> u8 {
    if total == 0 {
        return 10;
    }
    let ratio = (downloaded as f64 / total as f64).clamp(0.0, 1.0);
    (5.0 + ratio * 80.0).round() as u8
}

/// Downloads and provisions the C++ Antidetect Engine without a progress callback.
pub async fn download_stealth_runtime(force: bool, query: Option<&str>) -> Result<String> {
    download_stealth_runtime_with_progress(force, query, |_| {}).await
}

/// Ensures a target driver is installed, sharing a single-flight download if already in progress.
pub async fn ensure_stealth_runtime_single_flight(
    force: bool,
    query: Option<&str>,
    update_active: bool,
) -> Result<String> {
    let raw_target = query
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("lts");
    let target_query = raw_target
        .strip_prefix('v')
        .unwrap_or(raw_target)
        .to_string();

    let canonical_key = {
        let manifest = crate::manifest::fetch_manifest(false)
            .await
            .unwrap_or_else(|_| crate::manifest::BrowserManifest::get_embedded());
        manifest
            .find_release(&target_query)
            .map(|r| r.version.clone())
            .unwrap_or_else(|| target_query.clone())
    };

    let mut existing_rx = None;
    let entry_arc = {
        let mut guard = in_flight_downloads().lock().await;
        if let Some(existing) = guard.get(&canonical_key) {
            existing_rx = Some(existing.result_tx.subscribe());
            std::sync::Arc::clone(existing)
        } else {
            let (tx, _) = tokio::sync::broadcast::channel(4);
            let mut aliases = vec![canonical_key.clone(), target_query.clone()];
            if raw_target != target_query {
                aliases.push(raw_target.to_string());
            }
            let created = std::sync::Arc::new(ActiveDriverDownload {
                cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
                aliases,
                result_tx: tx,
            });
            guard.insert(canonical_key.clone(), std::sync::Arc::clone(&created));
            created
        }
    };

    if let Some(mut rx) = existing_rx {
        return match rx.recv().await {
            Ok(Ok(path)) => Ok(path),
            Ok(Err(err_msg)) => Err(anyhow!("{}", err_msg)),
            Err(_) => Err(anyhow!(
                "DRIVER_NETWORK_ERROR: Active download channel closed unexpectedly"
            )),
        };
    }

    let cancel_flag = std::sync::Arc::clone(&entry_arc.cancel);
    let outcome = download_stealth_runtime_internal(
        force,
        Some(&target_query),
        update_active,
        cancel_flag,
        |_| {},
    )
    .await;

    {
        let mut guard = in_flight_downloads().lock().await;
        guard.remove(&canonical_key);
    }

    match outcome {
        Ok(path) => {
            let _ = entry_arc.result_tx.send(Ok(path.clone()));
            Ok(path)
        }
        Err(err) => {
            let err_str = err.to_string();
            let code = classify_driver_error_code(&err_str);
            let stage = if code == "DRIVER_DOWNLOAD_CANCELED" {
                "canceled"
            } else {
                "error"
            };
            let _ = progress_broadcaster().send(DownloadProgressEvent {
                version: canonical_key,
                stage,
                percent: 0,
                downloaded_bytes: 0,
                total_bytes: 0,
                error_code: Some(code),
                error: Some(err_str.clone()),
            });
            let formatted = if err_str.starts_with(code) {
                err_str
            } else {
                format!("{code}: {err_str}")
            };
            let _ = entry_arc.result_tx.send(Err(formatted.clone()));
            Err(anyhow!("{}", formatted))
        }
    }
}

/// Downloads and provisions the C++ Antidetect Engine while streaming byte & stage progress.
pub async fn download_stealth_runtime_with_progress<F>(
    force: bool,
    query: Option<&str>,
    on_progress: F,
) -> Result<String>
where
    F: FnMut(DownloadProgressEvent) + Send,
{
    download_stealth_runtime_internal(
        force,
        query,
        true,
        std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        on_progress,
    )
    .await
}

async fn download_stealth_runtime_internal<F>(
    force: bool,
    query: Option<&str>,
    update_active: bool,
    cancel_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,
    mut on_progress: F,
) -> Result<String>
where
    F: FnMut(DownloadProgressEvent) + Send,
{
    use sha2::{Digest, Sha256};
    use std::sync::atomic::Ordering;
    use tokio::io::AsyncWriteExt;

    let target_query = query.unwrap_or("lts");
    let manifest = crate::manifest::fetch_manifest(false).await?;
    let release = manifest.find_release(target_query).ok_or_else(|| {
        anyhow!(
            "DRIVER_VERSION_NOT_FOUND: Release '{}' not found in browser manifest. Run 'opn browser search' to see available releases.",
            target_query
        )
    })?;

    emit_progress_event(
        &mut on_progress,
        DownloadProgressEvent {
            version: release.version.clone(),
            stage: "downloading",
            percent: 5,
            downloaded_bytes: 0,
            total_bytes: 0,
            error_code: None,
            error: None,
        },
    );

    let platform_key = get_platform_key();
    let asset = release.platforms.get(platform_key).ok_or_else(|| {
        anyhow!(
            "Release v{} does not have a precompiled binary for platform '{}'",
            release.version,
            platform_key
        )
    })?;

    let runtimes_root = canonical_ssot_dir().join("browser").join("runtimes");
    let _ = std::fs::create_dir_all(&runtimes_root);

    let is_lts = target_query == "lts"
        || release.version
            == manifest
                .channels
                .get("lts")
                .map(|s| s.as_str())
                .unwrap_or("148.0.7778.215");

    let target_dir =
        if (is_lts || target_query == "stealth") && runtimes_root.join("stealth").exists() {
            runtimes_root.join("stealth")
        } else {
            runtimes_root.join(format!("v{}", release.version))
        };

    let target_exe = target_dir.join(get_platform_exe_rel_path());
    if !force && target_exe.exists() {
        return Ok(target_exe.to_string_lossy().to_string());
    }

    if release.status == "buggy" {
        eprintln!(
            "\n⚠️ WARNING: Release v{} is marked as BUGGY in the manifest!",
            release.version
        );
        eprintln!("  Notes: {}\n", release.notes);
    }

    println!("============================================================");
    println!(" Browser - C++ Antidetect Engine Provisioning");
    println!("============================================================");
    println!(
        " Version:    v{} (Channel: {}, Status: {})",
        release.version, release.channel, release.status
    );
    println!(" Platform:   {}", platform_key);
    println!(" Asset:      {}", asset.asset_name);
    println!(" Source:     {}", asset.url);
    println!(" Target:     {}", target_exe.display());
    println!("------------------------------------------------------------");

    // Client builder with proxy awareness
    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(10))
        .connect_timeout(std::time::Duration::from_secs(30))
        .timeout(std::time::Duration::from_secs(600));

    let proxy_candidate = env::var("ALL_PROXY")
        .or_else(|_| env::var("all_proxy"))
        .or_else(|_| env::var("HTTPS_PROXY"))
        .or_else(|_| env::var("https_proxy"))
        .ok();

    if let Some(proxy_str) = proxy_candidate
        && let Ok(proxy) = reqwest::Proxy::all(&proxy_str)
    {
        builder = builder.proxy(proxy);
    }

    let client = builder.build()?;
    let extension = if asset.asset_name.ends_with(".tar.xz") {
        "tar.xz"
    } else if asset.asset_name.ends_with(".zip") {
        "zip"
    } else {
        asset
            .asset_name
            .rsplit_once('.')
            .map(|(_, ext)| ext)
            .unwrap_or("archive")
    };
    let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let temp_archive_path = std::env::temp_dir().join(format!(
        "stealth_chromium_{}_{}_{}_{}.{}",
        platform_key,
        release.version,
        std::process::id(),
        seq,
        extension
    ));
    let mut cleanup_guard = TempDownloadGuard {
        archive_path: Some(temp_archive_path.clone()),
        extract_dir: None,
        armed: true,
    };

    let mut file = tokio::fs::File::create(&temp_archive_path).await?;
    let response = client.get(&asset.url).send().await?;
    if !response.status().is_success() {
        return Err(anyhow!(
            "Failed to download {}: HTTP {}",
            asset.url,
            response.status()
        ));
    }

    let total_bytes = response
        .content_length()
        .filter(|&len| len > 0)
        .unwrap_or(asset.size);
    let mut downloaded_bytes: u64 = 0;
    let mut stream = response.bytes_stream();
    let mut last_reported = std::time::Instant::now();
    let mut hasher = Sha256::new();

    emit_progress_event(
        &mut on_progress,
        DownloadProgressEvent {
            version: release.version.clone(),
            stage: "downloading",
            percent: 5,
            downloaded_bytes: 0,
            total_bytes,
            error_code: None,
            error: None,
        },
    );

    while let Some(chunk_res) = stream.next().await {
        if cancel_flag.load(Ordering::SeqCst) {
            return Err(anyhow!(
                "DRIVER_DOWNLOAD_CANCELED: Driver v{} download canceled by user",
                release.version
            ));
        }
        let chunk = chunk_res?;
        file.write_all(&chunk).await?;
        hasher.update(&chunk);
        downloaded_bytes += chunk.len() as u64;

        if last_reported.elapsed().as_millis() >= 250
            || (total_bytes > 0 && downloaded_bytes >= total_bytes)
        {
            let pct = if total_bytes > 0 {
                (downloaded_bytes as f64 / total_bytes as f64) * 100.0
            } else {
                0.0
            };
            emit_progress_event(
                &mut on_progress,
                DownloadProgressEvent {
                    version: release.version.clone(),
                    stage: "downloading",
                    percent: compute_download_percent(downloaded_bytes, total_bytes),
                    downloaded_bytes,
                    total_bytes,
                    error_code: None,
                    error: None,
                },
            );
            print!(
                "\r[StealthDownloader] {:>5.1}% ({:.1} MB / {:.1} MB)...",
                pct.min(100.0),
                downloaded_bytes as f64 / 1_048_576.0,
                total_bytes as f64 / 1_048_576.0
            );
            let _ = std::io::stdout().flush();
            last_reported = std::time::Instant::now();
        }
    }

    if cancel_flag.load(Ordering::SeqCst) {
        return Err(anyhow!(
            "DRIVER_DOWNLOAD_CANCELED: Driver v{} download canceled by user",
            release.version
        ));
    }

    file.flush().await?;
    drop(file);

    let calculated_hash = hex::encode(hasher.finalize());
    println!(
        "\n[StealthDownloader] Download completed ({:.1} MB). SHA256: {}",
        downloaded_bytes as f64 / 1_048_576.0,
        calculated_hash
    );

    verify_expected_sha256(asset.sha256.as_deref(), &calculated_hash)?;
    println!("[StealthDownloader] ✓ SHA256 checksum verified successfully.");

    println!("[StealthDownloader] Extracting archive...");
    emit_progress_event(
        &mut on_progress,
        DownloadProgressEvent {
            version: release.version.clone(),
            stage: "extracting",
            percent: 90,
            downloaded_bytes,
            total_bytes,
            error_code: None,
            error: None,
        },
    );
    let archive_clone = temp_archive_path.clone();
    let temp_extract = runtimes_root.join(format!("temp_extract_{}_{}", release.version, seq));
    cleanup_guard.extract_dir = Some(temp_extract.clone());
    let _ = std::fs::remove_dir_all(&temp_extract);
    std::fs::create_dir_all(&temp_extract)?;

    let temp_extract_clone = temp_extract.clone();
    tokio::task::spawn_blocking(move || -> Result<()> {
        unpack_archive_file(&archive_clone, &temp_extract_clone)
    })
    .await??;

    let _ = tokio::fs::remove_file(&temp_archive_path).await;
    cleanup_guard.archive_path = None;

    // Discover unpacked root folder
    let mut source_dir = temp_extract.clone();
    if let Ok(entries) = std::fs::read_dir(&temp_extract) {
        let items: Vec<_> = entries.flatten().collect();
        if items.len() == 1 && items[0].path().is_dir() {
            source_dir = items[0].path();
        }
    }

    if target_dir.exists() {
        let _ = std::fs::remove_dir_all(&target_dir);
    }
    if source_dir != temp_extract {
        std::fs::rename(&source_dir, &target_dir)?;
        let _ = std::fs::remove_dir_all(&temp_extract);
    } else {
        std::fs::rename(&temp_extract, &target_dir)?;
    }

    let target_exe = target_dir.join(get_platform_exe_rel_path());
    let effective_exe = if target_exe.exists() {
        target_exe
    } else {
        let mut found = None;
        if let Ok(entries) = std::fs::read_dir(&target_dir) {
            for entry in entries.flatten() {
                let p = entry.path().join(get_platform_exe_rel_path());
                if p.exists() {
                    found = Some(p);
                    break;
                }
            }
        }
        found.unwrap_or(target_exe)
    };

    if !effective_exe.exists() {
        return Err(anyhow!(
            "Extraction completed but executable not found at {:?}",
            effective_exe
        ));
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(entries) = std::fs::read_dir(&target_dir) {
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
        if let Ok(meta) = std::fs::metadata(&effective_exe) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = std::fs::set_permissions(&effective_exe, perms);
        }
    }

    cleanup_guard.armed = false;
    if update_active || !get_runtime_exe_path().exists() {
        let _ = set_active_version(&release.version);
    }

    println!(
        "✓ Successfully installed C++ Antidetect Chromium v{} at: {}",
        release.version,
        effective_exe.display()
    );
    emit_progress_event(
        &mut on_progress,
        DownloadProgressEvent {
            version: release.version.clone(),
            stage: "ready",
            percent: 100,
            downloaded_bytes,
            total_bytes,
            error_code: None,
            error: None,
        },
    );
    Ok(effective_exe.to_string_lossy().to_string())
}

/// Downloads and installs official Open-Source Chromium into <data_dir>/runtimes/chromium-<platform>/
pub async fn download_chromium_runtime(
    force: bool,
    custom_revision: Option<&str>,
) -> Result<String> {
    use tokio::io::AsyncWriteExt;

    let exe_path = get_runtime_exe_path();
    if !force && exe_path.exists() {
        let abs_path = if !exe_path.is_absolute() {
            std::env::current_dir()
                .map(|cwd| cwd.join(&exe_path))
                .unwrap_or_else(|_| exe_path.clone())
        } else {
            exe_path.clone()
        };
        return Ok(abs_path.to_string_lossy().to_string());
    }

    let revision = custom_revision.unwrap_or(PINNED_CHROMIUM_REVISION);
    let mirrors = get_download_urls(revision);
    let platform = get_platform_key();

    println!("============================================================");
    println!(" Browser - Open-Source Chromium Provisioning");
    println!("============================================================");
    println!(" Engine:     Chromium (Pure Open Source - BSD 3-Clause)");
    println!(
        " Version:    v{} (Revision {})",
        PINNED_CHROMIUM_VERSION, revision
    );
    println!(" Platform:   {}", platform);
    println!(" Primary:    {}", mirrors[0]);
    println!(" Target:     {}", exe_path.display());
    println!("------------------------------------------------------------");

    // Configure proxy-aware HTTP client
    let mut builder = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::limited(10))
        .connect_timeout(std::time::Duration::from_secs(30))
        .timeout(std::time::Duration::from_secs(600));

    let proxy_candidate = env::var("ALL_PROXY")
        .or_else(|_| env::var("all_proxy"))
        .or_else(|_| env::var("HTTPS_PROXY"))
        .or_else(|_| env::var("https_proxy"))
        .or_else(|_| env::var("HTTP_PROXY"))
        .or_else(|_| env::var("http_proxy"))
        .ok();

    if let Some(proxy_str) = proxy_candidate
        && let Ok(proxy) = reqwest::Proxy::all(&proxy_str)
    {
        builder = builder.proxy(proxy);
    }

    let client = builder.build()?;

    let temp_zip_path =
        std::env::temp_dir().join(format!("chromium_oss_{}_{}.zip", platform, revision));

    let mut downloaded_bytes: u64 = if temp_zip_path.exists() {
        std::fs::metadata(&temp_zip_path)
            .map(|m| m.len())
            .unwrap_or(0)
    } else {
        0
    };

    let mut total_bytes: u64 = 0;
    let mut mirror_idx = 0;
    let mut attempts = 0;
    let max_attempts = 10;

    while attempts < max_attempts {
        attempts += 1;
        let url = &mirrors[mirror_idx % mirrors.len()];

        let mut req = client.get(url);
        if downloaded_bytes > 0 {
            req = req.header("Range", format!("bytes={}-", downloaded_bytes));
        }

        let response = match req.send().await {
            Ok(res) => res,
            Err(e) => {
                eprintln!(
                    "\n[ChromiumDownloader] Mirror {} connection error: {}. Retrying with next mirror...",
                    url, e
                );
                mirror_idx += 1;
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                continue;
            }
        };

        let status = response.status();
        if status == reqwest::StatusCode::PARTIAL_CONTENT {
            // Resuming download
            if total_bytes == 0 {
                if let Some(cr) = response
                    .headers()
                    .get("Content-Range")
                    .and_then(|h| h.to_str().ok())
                    && let Some(slash_idx) = cr.rfind('/')
                    && let Ok(tot) = cr[slash_idx + 1..].trim().parse::<u64>()
                {
                    total_bytes = tot;
                }
                if total_bytes == 0 {
                    total_bytes = downloaded_bytes + response.content_length().unwrap_or(0);
                }
            }
        } else if status.is_success() {
            // Fresh download (server didn't accept Range or fresh start)
            downloaded_bytes = 0;
            total_bytes = response.content_length().unwrap_or(0);
        } else if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
            // Already fully downloaded!
            break;
        } else {
            eprintln!(
                "\n[ChromiumDownloader] Server returned HTTP {}. Switching mirror...",
                status
            );
            mirror_idx += 1;
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            continue;
        }

        let mut file = match tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(downloaded_bytes > 0)
            .truncate(downloaded_bytes == 0)
            .open(&temp_zip_path)
            .await
        {
            Ok(f) => f,
            Err(e) => {
                return Err(anyhow!(
                    "Failed to open temp archive {:?}: {}",
                    temp_zip_path,
                    e
                ));
            }
        };

        let mut stream = response.bytes_stream();
        let mut stream_failed = false;
        let mut last_reported = std::time::Instant::now();

        while let Some(chunk_res) = stream.next().await {
            match chunk_res {
                Ok(chunk) => {
                    if let Err(e) = file.write_all(&chunk).await {
                        eprintln!("\n[ChromiumDownloader] Error writing chunk to disk: {}", e);
                        stream_failed = true;
                        break;
                    }
                    downloaded_bytes += chunk.len() as u64;

                    if last_reported.elapsed().as_millis() >= 300
                        || (total_bytes > 0 && downloaded_bytes >= total_bytes)
                    {
                        if total_bytes > 0 {
                            let pct = (downloaded_bytes as f64 / total_bytes as f64) * 100.0;
                            let mb_down = downloaded_bytes as f64 / 1_048_576.0;
                            let mb_tot = total_bytes as f64 / 1_048_576.0;
                            print!(
                                "\r[ChromiumDownloader] {:>5.1}% ({:.1} MB / {:.1} MB)...",
                                pct.min(100.0),
                                mb_down,
                                mb_tot
                            );
                        } else {
                            let mb_down = downloaded_bytes as f64 / 1_048_576.0;
                            print!("\r[ChromiumDownloader] Downloaded {:.1} MB...", mb_down);
                        }
                        let _ = std::io::stdout().flush();
                        last_reported = std::time::Instant::now();
                    }
                }
                Err(e) => {
                    eprintln!(
                        "\n[ChromiumDownloader] Stream interrupted at {:.1} MB ({}). Automatically resuming...",
                        downloaded_bytes as f64 / 1_048_576.0,
                        e
                    );
                    stream_failed = true;
                    break;
                }
            }
        }

        let _ = file.flush().await;
        drop(file);

        if !stream_failed && (total_bytes == 0 || downloaded_bytes >= total_bytes) {
            break; // Complete!
        }

        mirror_idx += 1;
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }

    if total_bytes > 0 && downloaded_bytes < total_bytes {
        return Err(anyhow!(
            "Failed to complete Chromium download after {} attempts. Downloaded {:.1} MB of {:.1} MB.",
            max_attempts,
            downloaded_bytes as f64 / 1_048_576.0,
            total_bytes as f64 / 1_048_576.0
        ));
    }

    println!(
        "\n[ChromiumDownloader] Download completed ({:.1} MB). Extracting archive...",
        downloaded_bytes as f64 / 1_048_576.0
    );

    let data_dir = resolve_data_dir();
    let runtimes_dir = data_dir.join("runtimes");
    if !runtimes_dir.exists() {
        std::fs::create_dir_all(&runtimes_dir)?;
    }

    let extract_dir = runtimes_dir.clone();
    let zip_clone = temp_zip_path.clone();

    tokio::task::spawn_blocking(move || -> Result<()> {
        use std::fs::File;
        let archive_file = File::open(&zip_clone)?;
        let mut archive = zip::ZipArchive::new(archive_file)?;
        archive.extract(&extract_dir)?;
        Ok(())
    })
    .await??;

    let _ = tokio::fs::remove_file(&temp_zip_path).await;

    // Open-Source Chromium archives extract to chrome-win, chrome-linux, or chrome-mac
    let raw_folder_name = match platform {
        "win64" => "chrome-win",
        "linux64" => "chrome-linux",
        _ => "chrome-mac",
    };

    let raw_extracted_path = runtimes_dir.join(raw_folder_name);
    let target_dir = get_runtime_dir();

    if target_dir.exists() {
        let _ = std::fs::remove_dir_all(&target_dir);
    }

    if raw_extracted_path.exists() {
        std::fs::rename(&raw_extracted_path, &target_dir).map_err(|e| {
            anyhow!(
                "Failed to rename extracted folder {:?} to {:?}: {}",
                raw_extracted_path,
                target_dir,
                e
            )
        })?;
    }

    let target_exe = get_runtime_exe_path();
    if !target_exe.exists() {
        return Err(anyhow!(
            "Extraction completed but executable not found at {:?}",
            target_exe
        ));
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(metadata) = std::fs::metadata(&target_exe) {
            let mut perms = metadata.permissions();
            perms.set_mode(0o755);
            let _ = std::fs::set_permissions(&target_exe, perms);
        }
    }

    println!(
        "[ChromiumDownloader] Dedicated Open-Source Chromium provisioned at: {:?}",
        target_exe
    );
    println!("============================================================");

    let abs_path = if !target_exe.is_absolute() {
        std::env::current_dir()
            .map(|cwd| cwd.join(&target_exe))
            .unwrap_or_else(|_| target_exe)
    } else {
        target_exe
    };
    Ok(abs_path.to_string_lossy().to_string())
}

/// Fast non-downloading check whether the requested runtime executable already exists on disk.
pub fn resolve_installed_runtime_executable_path(runtime_version: Option<&str>) -> Option<String> {
    if let Ok(path) = env::var("CHROME_PATH") {
        let trimmed = path.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }

    if let Some(target_ver) = runtime_version.map(str::trim).filter(|s| !s.is_empty()) {
        let stripped = target_ver.strip_prefix('v').unwrap_or(target_ver);
        let installed = super::detector::list_installed_runtimes();
        if let Some(matched) = installed.into_iter().find(|r| {
            r.version == stripped
                || r.major_version == stripped
                || r.id == target_ver
                || r.id == stripped
                || r.channel.eq_ignore_ascii_case(stripped)
        }) {
            return Some(matched.path);
        }
        return None;
    }

    let cached_exe = get_runtime_exe_path();
    if cached_exe.exists() {
        let abs_path = if !cached_exe.is_absolute() {
            std::env::current_dir()
                .map(|cwd| cwd.join(&cached_exe))
                .unwrap_or_else(|_| cached_exe.clone())
        } else {
            cached_exe
        };
        return Some(abs_path.to_string_lossy().to_string());
    }
    None
}

/// Resolves the executable path of a specific or active antidetect Chromium runtime.
///
/// Priority:
/// 1. `CHROME_PATH` environment variable override (explicit debug/CI binary).
/// 2. Explicit `runtime_version` installed under `~/.operon/browser/runtimes/` (auto-downloads via single-flight if missing).
/// 3. Active standalone C++ Antidetect Chromium runtime (auto-downloads Golden LTS via single-flight if missing).
pub async fn resolve_runtime_executable_path(runtime_version: Option<&str>) -> Result<String> {
    if let Some(found) = resolve_installed_runtime_executable_path(runtime_version) {
        return Ok(found);
    }

    if let Some(target_ver) = runtime_version.map(str::trim).filter(|s| !s.is_empty()) {
        tracing::info!(
            "Pinned driver '{}' missing locally. Starting single-flight download...",
            target_ver
        );
        return ensure_stealth_runtime_single_flight(false, Some(target_ver), false).await;
    }

    tracing::info!(
        "Dedicated C++ Antidetect Chromium runtime not found. Starting single-flight Golden LTS download..."
    );
    ensure_stealth_runtime_single_flight(false, Some("lts"), true).await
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_expected_sha256_requires_and_matches_digest() {
        let digest = "70d239830332e5820aa34dfcb284161cac0429eee25da642830afe04bda717f4";
        assert!(verify_expected_sha256(None, digest).is_err());
        assert!(verify_expected_sha256(Some("   "), digest).is_err());
        assert!(
            verify_expected_sha256(Some("0000"), digest).is_err(),
            "mismatched checksum must fail"
        );
        assert!(verify_expected_sha256(Some(&digest.to_uppercase()), digest).is_ok());
    }

    #[test]
    fn classify_driver_error_code_categorizes_failures() {
        assert_eq!(
            classify_driver_error_code("DRIVER_DOWNLOAD_CANCELED: canceled"),
            "DRIVER_DOWNLOAD_CANCELED"
        );
        assert_eq!(
            classify_driver_error_code("SHA256 checksum mismatch!"),
            "DRIVER_CHECKSUM_MISMATCH"
        );
        assert_eq!(
            classify_driver_error_code("No space left on device (os error 28)"),
            "DRIVER_DISK_FULL"
        );
        assert_eq!(
            classify_driver_error_code("operation timed out after 30s"),
            "DRIVER_TIMEOUT"
        );
        assert_eq!(
            classify_driver_error_code("connection reset by peer"),
            "DRIVER_NETWORK_ERROR"
        );
    }

    #[test]
    fn temp_download_guard_removes_partial_files_on_drop() {
        let unique = format!("operon_dl_guard_{}", std::process::id());
        let dir = std::env::temp_dir().join(&unique);
        let archive = std::env::temp_dir().join(format!("{unique}.tar.xz"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&archive, b"partial").unwrap();
        {
            let _guard = TempDownloadGuard {
                archive_path: Some(archive.clone()),
                extract_dir: Some(dir.clone()),
                armed: true,
            };
        }
        assert!(!archive.exists());
        assert!(!dir.exists());
    }
}
