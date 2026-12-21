use sha2::Digest;
use std::io::{Cursor, Read};
use std::path::Path;

use super::cache::get_cached_update;
use super::client::{
    fetch_bytes_with_fallback, fetch_bytes_with_progress, fetch_latest_cli_release,
};
use super::types::{GITHUB_REPO, MAX_EXTRACT_BYTES, UpdateInfo};

/// Update Operon CLI, Operon Desktop, and/or standalone Web Console from GitHub Releases.
pub async fn run_update(
    desk: bool,
    web: bool,
    all: bool,
    channel: &str,
    yes: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    use super::console_apps::AppInstallOutcome;
    use crate::ui::prompt::{clack_intro, clack_outro, clack_step_info, clack_step_ok};

    clack_intro("opn update", "CLI, Desktop & Web Console Updater");

    let update_cli = (!desk && !web) || all;
    let update_desk = desk || all;
    let update_web = web || all;

    if update_cli {
        run_cli_update(yes).await?;
    }

    if update_desk {
        let meta = super::desktop::read_installed_desktop_meta();
        if all && meta.is_none() && !super::desktop::desktop_bin_path().exists() {
            clack_step_info("Operon Desktop is not installed (run 'opn desk' to install).");
        } else {
            let sp = crate::ui::prompt::ClackSpinner::start(format!(
                "Checking Operon Desktop ({channel} channel)..."
            ));
            match super::desktop::install_or_update_desktop(
                channel,
                meta.as_ref().map(|m| m.version.as_str()),
            )
            .await?
            {
                AppInstallOutcome::UpToDate(v) => {
                    sp.finish(format!("Operon Desktop is up to date (v{v})"));
                }
                AppInstallOutcome::Installed { version, path } => {
                    sp.finish(format!(
                        "Operon Desktop updated to v{version} ({})",
                        path.display()
                    ));
                }
            }
            clack_step_ok("Operon Desktop check completed.");
        }
    }

    if update_web {
        let meta = super::web::read_installed_web_meta();
        if all && meta.is_none() && !super::web::web_index_path().exists() {
            clack_step_info("Web Console is not installed (run 'opn web' to install).");
        } else {
            let sp = crate::ui::prompt::ClackSpinner::start(format!(
                "Checking Web Console ({channel} channel)..."
            ));
            match super::web::install_or_update_web(
                channel,
                meta.as_ref().map(|m| m.version.as_str()),
            )
            .await?
            {
                AppInstallOutcome::UpToDate(v) => {
                    sp.finish(format!("Web Console is up to date (v{v})"));
                }
                AppInstallOutcome::Installed { version, path } => {
                    sp.finish(format!(
                        "Web Console updated to v{version} ({})",
                        path.display()
                    ));
                }
            }
            clack_step_ok("Web Console check completed.");
        }
    }

    clack_outro("Update complete.");
    Ok(())
}

async fn run_cli_update(yes: bool) -> Result<(), Box<dyn std::error::Error>> {
    use crate::ui::prompt::{
        ClackSpinner, clack_confirm, clack_step_info, clack_step_ok, clack_step_warn,
    };

    let sp = ClackSpinner::start(format!(
        "Checking latest CLI release from GitHub ({})...",
        GITHUB_REPO
    ));

    let current = env!("CARGO_PKG_VERSION");
    let (info, prefetched_release) = match fetch_latest_cli_release().await {
        Ok((info, release)) => {
            sp.finish(format!(
                "Checked GitHub release channel (latest: v{})",
                info.latest_version
            ));
            (info, Some(release))
        }
        Err(e) => {
            sp.clear();
            clack_step_warn(format!(
                "Failed to reach GitHub API ({}). Checking local cache...",
                e
            ));
            if let Some(cached) = get_cached_update() {
                (cached, None)
            } else {
                return Err(format!("Unable to determine latest version: {}", e).into());
            }
        }
    };

    if !info.has_update {
        clack_step_ok(format!(
            "CLI is already up to date (Current: \x1b[1;32mv{current}\x1b[0m)"
        ));
        return Ok(());
    }

    clack_step_warn(format!(
        "New CLI version available: \x1b[38;2;251;191;36mv{current}\x1b[0m -> \x1b[1;32mv{}\x1b[0m",
        info.latest_version
    ));

    let current_exe = std::env::current_exe()?;
    let exe_lower = current_exe.to_string_lossy().to_lowercase();
    let is_scoop_install =
        exe_lower.contains("scoop\\apps\\operon") || exe_lower.contains("scoop/apps/operon");

    // 1. If installed as a dedicated Scoop app, delegate to scoop update
    if is_scoop_install {
        let has_scoop = tokio::process::Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "Get-Command scoop -ErrorAction SilentlyContinue",
            ])
            .output()
            .await
            .map(|o| o.status.success() && !o.stdout.is_empty())
            .unwrap_or(false);

        if has_scoop {
            clack_step_info("Detected Scoop installation. Executing package update...");

            if let Ok(output) = tokio::process::Command::new("powershell")
                .args(["-NoProfile", "-Command", "scoop update operon"])
                .output()
                .await
            {
                let stdout_str = String::from_utf8_lossy(&output.stdout);
                if output.status.success() && !stdout_str.contains("isn't installed") {
                    clack_step_ok(format!(
                        "Successfully updated to v{} via Scoop!",
                        info.latest_version
                    ));
                    return Ok(());
                }
            }
        }
    }

    // 2. Download, verify SHA-256, and extract BEFORE stopping the active gateway so
    // network/checksum failures never leave a healthy gateway stopped.
    let binary_bytes =
        download_and_extract_cli_update(&info, &current_exe, prefetched_release).await?;

    let gateway_port = crate::commands::desk::resolve_gateway_port();
    let gateway_was_reachable = crate::commands::desk::is_gateway_healthy(gateway_port).await;
    if gateway_was_reachable {
        clack_step_info("Stopping active gateway before binary replacement...");
        let _ = crate::commands::gateway::stop_gateway(true).await;
        for _ in 0..20 {
            if !crate::commands::desk::is_gateway_healthy(gateway_port).await {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
        }
    }

    install_cli_binary(&info, &current_exe, binary_bytes).await?;

    if gateway_was_reachable {
        let should_restart = if yes {
            true
        } else if crate::ui::is_interactive_tty() {
            clack_confirm("Restart gateway now?", true)?.unwrap_or(false)
        } else {
            false
        };

        if should_restart {
            crate::commands::desk::ensure_gateway_reachable(gateway_port).await?;
        } else {
            clack_step_info("Gateway stopped; start later with 'opn gateway start -d'.");
        }
    }

    Ok(())
}

/// Downloads release asset, verifies SHA-256 checksum, and extracts executable bytes in memory.
async fn download_and_extract_cli_update(
    info: &UpdateInfo,
    current_exe: &Path,
    prefetched_release: Option<serde_json::Value>,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    println!();
    println!("Initiating in-place self-update...");
    println!("  Current version   : v{}", info.current_version);
    println!("  Target version    : v{}", info.latest_version);
    println!("  Target executable : {}", current_exe.display());
    println!();

    let release_json = match prefetched_release {
        Some(rel) => rel,
        None => fetch_latest_cli_release().await?.1,
    };
    let assets = release_json
        .get("assets")
        .and_then(|v| v.as_array())
        .ok_or("No assets found in selected CLI GitHub release")?;

    // Determine target platform asset patterns
    let os = std::env::consts::OS;
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x64",
        "aarch64" => "arm64",
        other => other,
    };

    let prefix = format!("{}-{}", os, arch);

    // Match release binary asset (prefer canonical `operon-<prefix>`, fallback to `opn-<prefix>`)
    let mut selected_asset: Option<(String, String, u64, Option<String>)> = None;
    let mut checksum_asset: Option<(String, String)> = None;
    let preferred_names = [format!("operon-{prefix}.exe"), format!("operon-{prefix}")];
    let fallback_names = [format!("opn-{prefix}.exe"), format!("opn-{prefix}")];

    for asset in assets {
        if let (Some(name), Some(download_url)) = (
            asset.get("name").and_then(|v| v.as_str()),
            asset.get("browser_download_url").and_then(|v| v.as_str()),
        ) {
            let size = asset.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
            let digest = asset
                .get("digest")
                .and_then(|v| v.as_str())
                .map(str::to_string);

            if name.eq_ignore_ascii_case("sha256sums.txt")
                || name.eq_ignore_ascii_case("checksums.txt")
                || name.ends_with(".sha256")
            {
                checksum_asset = Some((name.to_string(), download_url.to_string()));
            }

            if preferred_names.iter().any(|p| p == name) {
                selected_asset = Some((name.to_string(), download_url.to_string(), size, digest));
                continue;
            }
            if selected_asset.is_none()
                && (fallback_names.iter().any(|f| f == name)
                    || (name.starts_with(&prefix)
                        && (name.ends_with(".zip") || name.ends_with(".tar.gz")))
                    || (name.contains("operon")
                        && name.contains(arch)
                        && name.contains(os)
                        && name.ends_with(".zip"))
                    || matches!(name, "operon.exe" | "operon" | "opn.exe" | "opn"))
            {
                selected_asset = Some((name.to_string(), download_url.to_string(), size, digest));
            }
        }
    }

    let (asset_name, download_url, asset_size, asset_digest) = selected_asset.ok_or_else(|| {
        format!(
            "No compatible release binary found for target: {} ({}) on GitHub",
            os, arch
        )
    })?;

    let known_total = (asset_size > 0).then_some(asset_size);
    let sp_dl = crate::ui::prompt::ClackSpinner::start(crate::ui::prompt::format_download_bar(
        &format!("Downloading {asset_name}"),
        0,
        known_total,
    ));

    let mut last_rendered = 0u64;
    let downloaded_bytes = fetch_bytes_with_progress(&download_url, 120, |dl, total| {
        let tot = total.or(known_total);
        if dl.saturating_sub(last_rendered) >= 65_536 || tot.is_some_and(|t| dl >= t) {
            last_rendered = dl;
            sp_dl.set_message(crate::ui::prompt::format_download_bar(
                &format!("Downloading {asset_name}"),
                dl,
                tot,
            ));
        }
    })
    .await?;

    sp_dl.finish(format!(
        "Downloaded \x1b[38;2;56;189;248m{asset_name}\x1b[0m ({:.1} MB)",
        downloaded_bytes.len() as f64 / 1_048_576.0
    ));

    let checksum_text = if let Some((_, csum_url)) = checksum_asset {
        let csum_bytes = fetch_bytes_with_fallback(&csum_url, 30)
            .await
            .map_err(|e| {
                format!("Security Alert: Failed to download checksum manifest from {csum_url}: {e}")
            })?;
        Some(
            String::from_utf8(csum_bytes)
                .map_err(|e| format!("Security Alert: Invalid UTF-8 in checksum manifest: {e}"))?,
        )
    } else {
        None
    };

    verify_binary_sha256(
        &asset_name,
        &downloaded_bytes,
        checksum_text.as_deref(),
        asset_digest.as_deref(),
    )?;
    crate::ui::prompt::clack_step_ok("Verified SHA256 checksum: \x1b[38;2;34;197;94mMATCH\x1b[0m");

    // Extract binary in-memory from archive with size caps inside spawn_blocking.
    let asset_name_owned = asset_name.clone();
    let binary_bytes = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, String> {
        if asset_name_owned.ends_with(".zip") {
            let cursor = Cursor::new(&downloaded_bytes);
            let mut archive = zip::ZipArchive::new(cursor).map_err(|e| e.to_string())?;
            for i in 0..archive.len() {
                let file = archive.by_index(i).map_err(|e| e.to_string())?;
                let raw_name = file.name().map_err(|e| e.to_string())?.to_string();
                let base_name = Path::new(&raw_name)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("");
                if matches!(base_name, "opn.exe" | "opn" | "operon.exe" | "operon") {
                    let mut buf = Vec::new();
                    file.take(MAX_EXTRACT_BYTES + 1)
                        .read_to_end(&mut buf)
                        .map_err(|e| e.to_string())?;
                    if buf.len() as u64 > MAX_EXTRACT_BYTES {
                        return Err(format!(
                            "Extracted binary exceeds size limit ({MAX_EXTRACT_BYTES} bytes)"
                        ));
                    }
                    return Ok(buf);
                }
            }
            Err("Failed to locate 'opn' executable inside the downloaded ZIP archive".to_string())
        } else if asset_name_owned.ends_with(".tar.gz") {
            let cursor = Cursor::new(&downloaded_bytes);
            let gz_decoder = flate2::read::GzDecoder::new(cursor);
            let mut tar_archive = tar::Archive::new(gz_decoder);
            for entry in tar_archive.entries().map_err(|e| e.to_string())? {
                let entry = entry.map_err(|e| e.to_string())?;
                let path_str = entry
                    .path()
                    .map_err(|e| e.to_string())?
                    .to_string_lossy()
                    .to_string();
                let base_name = Path::new(&path_str)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("");
                if matches!(base_name, "opn.exe" | "opn" | "operon.exe" | "operon") {
                    let mut buf = Vec::new();
                    entry
                        .take(MAX_EXTRACT_BYTES + 1)
                        .read_to_end(&mut buf)
                        .map_err(|e| e.to_string())?;
                    if buf.len() as u64 > MAX_EXTRACT_BYTES {
                        return Err(format!(
                            "Extracted binary exceeds size limit ({MAX_EXTRACT_BYTES} bytes)"
                        ));
                    }
                    return Ok(buf);
                }
            }
            Err(
                "Failed to locate 'opn' executable inside the downloaded tarball archive"
                    .to_string(),
            )
        } else {
            Ok(downloaded_bytes)
        }
    })
    .await??;

    Ok(binary_bytes)
}

/// Atomically swaps the currently executing `opn` binary on disk using pre-verified bytes.
async fn install_cli_binary(
    info: &UpdateInfo,
    current_exe: &Path,
    binary_bytes: Vec<u8>,
) -> Result<(), Box<dyn std::error::Error>> {
    println!(
        "{} Performing atomic in-place binary swap (opn)...",
        crate::ui::badge_step("SWAP")
    );

    let bin_name = platform_binary_name();
    let target_primary = current_exe
        .parent()
        .map(|p| p.join(bin_name))
        .unwrap_or_else(|| current_exe.to_path_buf());
    let target_swap = target_primary.clone();
    tokio::task::spawn_blocking(move || -> Result<(), String> {
        atomic_swap_binary(&target_swap, &binary_bytes).map_err(|e| e.to_string())?;
        remove_legacy_operon_binary(target_swap.parent());

        let ssot_bin = crate::config::canonical_dir().join("bin");
        if ssot_bin.exists() {
            let candidate = ssot_bin.join(bin_name);
            if candidate != target_swap {
                let _ = atomic_swap_binary(&candidate, &binary_bytes);
                remove_legacy_operon_binary(Some(&ssot_bin));
            }
        }
        Ok(())
    })
    .await??;

    println!();
    println!("CLI update completed successfully.");
    println!("  Previous version  : v{}", info.current_version);
    println!("  Active version    : v{}", info.latest_version);
    println!("  Target executable : {}", target_primary.display());
    println!();

    Ok(())
}

fn platform_binary_name() -> &'static str {
    #[cfg(windows)]
    {
        "opn.exe"
    }
    #[cfg(not(windows))]
    {
        "opn"
    }
}

fn remove_legacy_operon_binary(dir: Option<&Path>) {
    let Some(dir) = dir else {
        return;
    };
    #[cfg(windows)]
    let legacy = dir.join("operon.exe");
    #[cfg(not(windows))]
    let legacy = dir.join("operon");

    if legacy.exists() {
        let _ = std::fs::remove_file(legacy);
    }
}

pub(super) fn atomic_swap_binary(
    target_exe: &Path,
    binary_bytes: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(windows)]
    {
        let old_exe = target_exe.with_extension("exe.old");
        if old_exe.exists() {
            let _ = std::fs::remove_file(&old_exe);
        }

        if target_exe.exists() {
            // On Windows NTFS, an open executable handle can be renamed, but not overwritten directly.
            std::fs::rename(target_exe, &old_exe).map_err(|e| {
                format!(
                    "Failed to rename running executable '{}' to backup: {}",
                    target_exe.display(),
                    e
                )
            })?;
        }

        if let Err(e) = std::fs::write(target_exe, binary_bytes) {
            if old_exe.exists() {
                let _ = std::fs::rename(&old_exe, target_exe);
            }
            return Err(format!(
                "Failed to write new binary to '{}': {}. Reverted to previous version.",
                target_exe.display(),
                e
            )
            .into());
        }
        let _ = std::fs::remove_file(&old_exe);
    }

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let tmp_new = target_exe.with_extension("tmp_new");
        std::fs::write(&tmp_new, binary_bytes)?;
        let _ = std::fs::set_permissions(&tmp_new, std::fs::Permissions::from_mode(0o755));

        std::fs::rename(&tmp_new, target_exe).map_err(|e| {
            format!(
                "Failed to atomically swap binary at '{}': {}",
                target_exe.display(),
                e
            )
        })?;
    }

    Ok(())
}

pub(super) fn verify_binary_sha256(
    asset_name: &str,
    downloaded_bytes: &[u8],
    checksum_text: Option<&str>,
    asset_digest: Option<&str>,
) -> Result<(), String> {
    let actual_hash = hex::encode(sha2::Sha256::digest(downloaded_bytes));
    let mut expected_hash: Option<&str> = None;

    if let Some(text) = checksum_text {
        for line in text.lines() {
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                let candidate = parts[1].trim_start_matches('*');
                let base_name = Path::new(candidate)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(candidate);
                if base_name == asset_name {
                    expected_hash = Some(parts[0].trim());
                    break;
                }
            }
        }
    }

    if expected_hash.is_none()
        && let Some(raw_digest) = asset_digest
    {
        let stripped = raw_digest
            .trim()
            .strip_prefix("sha256:")
            .unwrap_or(raw_digest.trim());
        if !stripped.is_empty() {
            expected_hash = Some(stripped);
        }
    }

    let expected = expected_hash.ok_or_else(|| {
        format!("Security Alert: No SHA256 checksum published for release asset '{asset_name}'")
    })?;

    if !expected.eq_ignore_ascii_case(&actual_hash) {
        return Err(format!(
            "Security Alert: SHA256 checksum mismatch for {asset_name}! Expected {expected}, got {actual_hash}"
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_binary_sha256_fails_without_checksum_and_on_mismatch() {
        let payload = b"operon-binary-bytes";
        let valid_digest = hex::encode(sha2::Sha256::digest(payload));

        assert!(verify_binary_sha256("operon-linux-x64", payload, None, None).is_err());
        assert!(
            verify_binary_sha256(
                "operon-linux-x64",
                payload,
                Some("deadbeef  other-file.tar.gz\n"),
                None
            )
            .is_err()
        );
        assert!(
            verify_binary_sha256(
                "operon-linux-x64",
                payload,
                Some("00000000  operon-linux-x64\n"),
                None
            )
            .is_err()
        );
        assert!(
            verify_binary_sha256(
                "operon-linux-x64",
                payload,
                Some(&format!("{valid_digest}  operon-linux-x64\n")),
                None
            )
            .is_ok()
        );
        assert!(
            verify_binary_sha256(
                "operon-linux-x64",
                payload,
                Some(&format!("{valid_digest}  operon-linux-x64.sig\n")),
                None
            )
            .is_err()
        );
        assert!(
            verify_binary_sha256(
                "operon-linux-x64",
                payload,
                Some(&format!("{valid_digest}  *operon-linux-x64\n")),
                None
            )
            .is_ok()
        );
        assert!(
            verify_binary_sha256(
                "operon-linux-x64",
                payload,
                None,
                Some(&format!("sha256:{valid_digest}"))
            )
            .is_ok()
        );
    }
}
