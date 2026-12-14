use anyhow::{Result, anyhow};
use futures::StreamExt;
use std::io::Write;
use std::path::Path;

use super::transfer::{build_download_client, set_unix_executable_perms, to_absolute_path_string};
use crate::resolver::paths::{
    get_platform_key, get_runtime_dir, get_runtime_exe_path, resolve_data_dir,
};
use crate::resolver::types::{PINNED_CHROMIUM_REVISION, PINNED_CHROMIUM_VERSION};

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

async fn download_chromium_with_resume(mirrors: &[String], temp_zip_path: &Path) -> Result<u64> {
    use tokio::io::AsyncWriteExt;

    let client = build_download_client(true)?;
    let mut downloaded_bytes: u64 = if temp_zip_path.exists() {
        std::fs::metadata(temp_zip_path)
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
            downloaded_bytes = 0;
            total_bytes = response.content_length().unwrap_or(0);
        } else if status == reqwest::StatusCode::RANGE_NOT_SATISFIABLE {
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

        let mut file = tokio::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(downloaded_bytes > 0)
            .truncate(downloaded_bytes == 0)
            .open(temp_zip_path)
            .await
            .map_err(|e| anyhow!("Failed to open temp archive {:?}: {}", temp_zip_path, e))?;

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
                            print!(
                                "\r[ChromiumDownloader] {:>5.1}% ({:.1} MB / {:.1} MB)...",
                                pct.min(100.0),
                                downloaded_bytes as f64 / 1_048_576.0,
                                total_bytes as f64 / 1_048_576.0
                            );
                        } else {
                            print!(
                                "\r[ChromiumDownloader] Downloaded {:.1} MB...",
                                downloaded_bytes as f64 / 1_048_576.0
                            );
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
            break;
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

    Ok(downloaded_bytes)
}

async fn install_chromium_archive(temp_zip_path: &Path, platform: &str) -> Result<String> {
    let data_dir = resolve_data_dir();
    let runtimes_dir = data_dir.join("runtimes");
    if !runtimes_dir.exists() {
        std::fs::create_dir_all(&runtimes_dir)?;
    }

    let extract_dir = runtimes_dir.clone();
    let zip_clone = temp_zip_path.to_path_buf();

    tokio::task::spawn_blocking(move || -> Result<()> {
        let archive_file = std::fs::File::open(&zip_clone)?;
        let mut archive = zip::ZipArchive::new(archive_file)?;
        archive.extract(&extract_dir)?;
        Ok(())
    })
    .await??;

    let _ = tokio::fs::remove_file(temp_zip_path).await;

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

    set_unix_executable_perms(&target_exe, None);

    println!(
        "[ChromiumDownloader] Dedicated Open-Source Chromium provisioned at: {:?}",
        target_exe
    );
    println!("============================================================");

    Ok(to_absolute_path_string(&target_exe))
}

/// Downloads and installs official Open-Source Chromium into <data_dir>/runtimes/chromium-<platform>/
pub async fn download_chromium_runtime(
    force: bool,
    custom_revision: Option<&str>,
) -> Result<String> {
    let exe_path = get_runtime_exe_path();
    if !force && exe_path.exists() {
        return Ok(to_absolute_path_string(&exe_path));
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

    let temp_zip_path =
        std::env::temp_dir().join(format!("chromium_oss_{}_{}.zip", platform, revision));

    let downloaded_bytes = download_chromium_with_resume(&mirrors, &temp_zip_path).await?;
    println!(
        "\n[ChromiumDownloader] Download completed ({:.1} MB). Extracting archive...",
        downloaded_bytes as f64 / 1_048_576.0
    );

    install_chromium_archive(&temp_zip_path, platform).await
}
