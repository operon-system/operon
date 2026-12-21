use anyhow::{Result, anyhow};
use futures::StreamExt;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use tokio::sync::{Mutex, broadcast};

use super::transfer::{
    DownloadProgressEvent, TempDownloadGuard, build_download_client, classify_driver_error_code,
    compute_download_percent, emit_progress_event, extract_archive_extension, next_temp_seq,
    progress_broadcaster, set_unix_executable_perms, verify_expected_sha256,
};
use crate::resolver::config::{canonical_ssot_dir, set_active_version};
use crate::resolver::extractor::unpack_archive_file;
use crate::resolver::paths::{get_platform_exe_rel_path, get_platform_key, get_runtime_exe_path};

struct ActiveDriverDownload {
    cancel: Arc<AtomicBool>,
    aliases: Vec<String>,
    progress: std::sync::Mutex<DownloadProgressEvent>,
    result_tx: broadcast::Sender<std::result::Result<String, String>>,
}

static IN_FLIGHT_DOWNLOADS: OnceLock<Mutex<HashMap<String, Arc<ActiveDriverDownload>>>> =
    OnceLock::new();

fn in_flight_downloads() -> &'static Mutex<HashMap<String, Arc<ActiveDriverDownload>>> {
    IN_FLIGHT_DOWNLOADS.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Lists snapshots of all driver downloads currently in flight inside this process.
pub async fn list_active_driver_downloads() -> Vec<DownloadProgressEvent> {
    let guard = in_flight_downloads().lock().await;
    guard
        .values()
        .filter_map(|entry| entry.progress.lock().ok().map(|p| p.clone()))
        .collect()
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
            entry.cancel.store(true, Ordering::SeqCst);
            matched = true;
        }
    }
    matched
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
    ensure_stealth_runtime_single_flight_with_progress(force, query, update_active, |_| {}).await
}

async fn ensure_stealth_runtime_single_flight_with_progress<F>(
    force: bool,
    query: Option<&str>,
    update_active: bool,
    mut on_progress: F,
) -> Result<String>
where
    F: FnMut(DownloadProgressEvent) + Send,
{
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
    let mut progress_rx = None;
    let entry_arc = {
        let mut guard = in_flight_downloads().lock().await;
        if let Some(existing) = guard.get(&canonical_key) {
            existing_rx = Some(existing.result_tx.subscribe());
            progress_rx = Some(progress_broadcaster().subscribe());
            Arc::clone(existing)
        } else {
            let (tx, _) = broadcast::channel(4);
            let mut aliases = vec![canonical_key.clone(), target_query.clone()];
            if raw_target != target_query {
                aliases.push(raw_target.to_string());
            }
            let created = Arc::new(ActiveDriverDownload {
                cancel: Arc::new(AtomicBool::new(false)),
                aliases,
                progress: std::sync::Mutex::new(DownloadProgressEvent {
                    version: canonical_key.clone(),
                    stage: "downloading",
                    percent: 5,
                    downloaded_bytes: 0,
                    total_bytes: 0,
                    error_code: None,
                    error: None,
                }),
                result_tx: tx,
            });
            guard.insert(canonical_key.clone(), Arc::clone(&created));
            created
        }
    };

    if let Some(mut rx) = existing_rx {
        if let Ok(snap) = entry_arc.progress.lock() {
            on_progress(snap.clone());
        }
        let mut prog_rx = progress_rx.unwrap_or_else(|| progress_broadcaster().subscribe());
        loop {
            tokio::select! {
                res = rx.recv() => {
                    return match res {
                        Ok(Ok(path)) => Ok(path),
                        Ok(Err(err_msg)) => Err(anyhow!("{}", err_msg)),
                        Err(_) => Err(anyhow!(
                            "DRIVER_NETWORK_ERROR: Active download channel closed unexpectedly"
                        )),
                    };
                }
                prog = prog_rx.recv() => {
                    if let Ok(ev) = prog
                        && ev.version == canonical_key
                    {
                        on_progress(ev);
                    }
                }
            }
        }
    }

    let cancel_flag = Arc::clone(&entry_arc.cancel);
    let progress_ref = Arc::clone(&entry_arc);
    let outcome = download_stealth_runtime_internal(
        force,
        Some(&target_query),
        update_active,
        cancel_flag,
        move |ev| {
            if let Ok(mut snap) = progress_ref.progress.lock() {
                *snap = ev.clone();
            }
            on_progress(ev);
        },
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
    ensure_stealth_runtime_single_flight_with_progress(force, query, true, on_progress).await
}

struct ResolvedStealthPlan {
    version: String,
    asset_url: String,
    asset_name: String,
    asset_size: u64,
    expected_sha256: Option<String>,
    platform_key: &'static str,
    runtimes_root: PathBuf,
    target_dir: PathBuf,
    target_exe: PathBuf,
}

async fn resolve_stealth_plan(
    query: Option<&str>,
    on_progress: &mut impl FnMut(DownloadProgressEvent),
) -> Result<ResolvedStealthPlan> {
    let target_query = query.unwrap_or("lts");
    let manifest = crate::manifest::fetch_manifest(false).await?;
    let release = manifest.find_release(target_query).ok_or_else(|| {
        anyhow!(
            "DRIVER_VERSION_NOT_FOUND: Release '{}' not found in browser manifest. Run 'opn browser search' to see available releases.",
            target_query
        )
    })?;

    emit_progress_event(
        on_progress,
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

    Ok(ResolvedStealthPlan {
        version: release.version.clone(),
        asset_url: asset.url.clone(),
        asset_name: asset.asset_name.clone(),
        asset_size: asset.size,
        expected_sha256: asset.sha256.clone(),
        platform_key,
        runtimes_root,
        target_dir,
        target_exe,
    })
}

async fn stream_and_verify_stealth_archive<F>(
    plan: &ResolvedStealthPlan,
    archive_path: &Path,
    cancel_flag: &AtomicBool,
    on_progress: &mut F,
) -> Result<(u64, u64)>
where
    F: FnMut(DownloadProgressEvent) + Send,
{
    use sha2::{Digest, Sha256};
    use tokio::io::AsyncWriteExt;

    let client = build_download_client(false)?;
    let mut file = tokio::fs::File::create(archive_path).await?;
    let response = client.get(&plan.asset_url).send().await?;
    if !response.status().is_success() {
        return Err(anyhow!(
            "Failed to download {}: HTTP {}",
            plan.asset_url,
            response.status()
        ));
    }

    let total_bytes = response
        .content_length()
        .filter(|&len| len > 0)
        .unwrap_or(plan.asset_size);
    let mut downloaded_bytes: u64 = 0;
    let mut stream = response.bytes_stream();
    let mut last_reported = std::time::Instant::now();
    let mut hasher = Sha256::new();

    emit_progress_event(
        on_progress,
        DownloadProgressEvent {
            version: plan.version.clone(),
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
                plan.version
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
                on_progress,
                DownloadProgressEvent {
                    version: plan.version.clone(),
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
            plan.version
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

    verify_expected_sha256(plan.expected_sha256.as_deref(), &calculated_hash)?;
    println!("[StealthDownloader] ✓ SHA256 checksum verified successfully.");

    Ok((downloaded_bytes, total_bytes))
}

async fn install_extracted_stealth_runtime(
    plan: &ResolvedStealthPlan,
    archive_path: &Path,
    seq: u64,
    cleanup_guard: &mut TempDownloadGuard,
) -> Result<PathBuf> {
    let archive_clone = archive_path.to_path_buf();
    let temp_extract = plan
        .runtimes_root
        .join(format!("temp_extract_{}_{}", plan.version, seq));
    cleanup_guard.extract_dir = Some(temp_extract.clone());
    let _ = std::fs::remove_dir_all(&temp_extract);
    std::fs::create_dir_all(&temp_extract)?;

    let temp_extract_clone = temp_extract.clone();
    tokio::task::spawn_blocking(move || -> Result<()> {
        unpack_archive_file(&archive_clone, &temp_extract_clone)
    })
    .await??;

    let _ = tokio::fs::remove_file(archive_path).await;
    cleanup_guard.archive_path = None;

    // Discover unpacked root folder when archive wraps contents in a single subdirectory.
    let mut source_dir = temp_extract.clone();
    if let Ok(entries) = std::fs::read_dir(&temp_extract) {
        let items: Vec<_> = entries.flatten().collect();
        if items.len() == 1 && items[0].path().is_dir() {
            source_dir = items[0].path();
        }
    }

    if plan.target_dir.exists() {
        let _ = std::fs::remove_dir_all(&plan.target_dir);
    }
    if source_dir != temp_extract {
        std::fs::rename(&source_dir, &plan.target_dir)?;
        let _ = std::fs::remove_dir_all(&temp_extract);
    } else {
        std::fs::rename(&temp_extract, &plan.target_dir)?;
    }

    let target_exe = plan.target_dir.join(get_platform_exe_rel_path());
    let effective_exe = if target_exe.exists() {
        target_exe
    } else {
        let mut found = None;
        if let Ok(entries) = std::fs::read_dir(&plan.target_dir) {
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

    set_unix_executable_perms(&effective_exe, Some(&plan.target_dir));
    cleanup_guard.armed = false;
    Ok(effective_exe)
}

async fn download_stealth_runtime_internal<F>(
    force: bool,
    query: Option<&str>,
    update_active: bool,
    cancel_flag: Arc<AtomicBool>,
    mut on_progress: F,
) -> Result<String>
where
    F: FnMut(DownloadProgressEvent) + Send,
{
    let plan = resolve_stealth_plan(query, &mut on_progress).await?;
    if !force && plan.target_exe.exists() {
        return Ok(plan.target_exe.to_string_lossy().to_string());
    }

    let extension = extract_archive_extension(&plan.asset_name);
    let seq = next_temp_seq();
    let temp_archive_path = std::env::temp_dir().join(format!(
        "stealth_chromium_{}_{}_{}_{}.{}",
        plan.platform_key,
        plan.version,
        std::process::id(),
        seq,
        extension
    ));
    let mut cleanup_guard = TempDownloadGuard {
        archive_path: Some(temp_archive_path.clone()),
        extract_dir: None,
        armed: true,
    };

    let (downloaded_bytes, total_bytes) = stream_and_verify_stealth_archive(
        &plan,
        &temp_archive_path,
        &cancel_flag,
        &mut on_progress,
    )
    .await?;

    println!("[StealthDownloader] Extracting archive...");
    emit_progress_event(
        &mut on_progress,
        DownloadProgressEvent {
            version: plan.version.clone(),
            stage: "extracting",
            percent: 90,
            downloaded_bytes,
            total_bytes,
            error_code: None,
            error: None,
        },
    );

    let effective_exe =
        install_extracted_stealth_runtime(&plan, &temp_archive_path, seq, &mut cleanup_guard)
            .await?;

    if update_active || !get_runtime_exe_path().exists() {
        let _ = set_active_version(&plan.version);
    }

    println!(
        "✓ Successfully installed C++ Antidetect Chromium v{} at: {}",
        plan.version,
        effective_exe.display()
    );
    emit_progress_event(
        &mut on_progress,
        DownloadProgressEvent {
            version: plan.version,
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
