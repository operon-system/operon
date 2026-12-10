pub use browser::coordinator::*;
use browser::{BrowserManager, BrowserManagerOptions, browser_registry};

pub async fn ensure_browser_worker(
    browser_id: &str,
    app_settings: &crate::core::models::settings::BrowsersSettings,
    headless_opt: Option<bool>,
    default_browser_opt: Option<String>,
) {
    let _lock = get_browser_launcher_lock(browser_id).await;
    let _guard = _lock.lock().await;

    let is_connected = {
        let browsers = connected_browsers().read().await;
        browsers.contains(&browser_id.to_string())
    };

    if is_connected {
        return;
    }

    // Clean up any stale/dead PID in registry for this browser_id
    let old_pid = {
        let mut reg = browser_registry().write().await;
        reg.remove(&browser_id.to_string())
    };
    if let Some(_pid) = old_pid {
        let mut sys = sysinfo::System::new_all();
        sys.refresh_all();
        let sys_pid = sysinfo::Pid::from(_pid as usize);
        if let Some(proc) = sys.process(sys_pid) {
            let raw_name = proc.name().to_string_lossy();
            let name_lower = raw_name.to_lowercase();
            if name_lower.contains("chrome")
                || name_lower.contains("chromium")
                || name_lower.contains("msedge")
                || name_lower.contains("operon")
            {
                tracing::info!(
                    "Terminating stale browser process PID {} ({})",
                    _pid,
                    raw_name
                );
                #[cfg(target_os = "windows")]
                {
                    let mut cmd = tokio::process::Command::new("taskkill");
                    cmd.args(["/F", "/PID", &_pid.to_string()])
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .creation_flags(0x08000000);
                    let _ = cmd.status().await;
                }
                #[cfg(not(target_os = "windows"))]
                {
                    let _ = tokio::process::Command::new("kill")
                        .args(["-9", &_pid.to_string()])
                        .stdout(std::process::Stdio::null())
                        .stderr(std::process::Stdio::null())
                        .status()
                        .await;
                }
            } else {
                tracing::warn!(
                    "Stale PID {} detected for browser {}, but process name '{}' does not match browser/operon. Skipping kill.",
                    _pid,
                    browser_id,
                    raw_name
                );
            }
        }
    }

    // Zero extension leaks: Pure native CDP controls the antidetect browser directly
    let ext_path_strings: Vec<String> = Vec::new();
    tracing::info!("[submit_job] Launching browser daemon with zero extensions (pure native CDP)");

    let headless = headless_opt.unwrap_or(app_settings.engine.headless);

    let default_browser = default_browser_opt.unwrap_or_else(|| "chromium".to_string());

    let launch_slot =
        match crate::core::browser::admission::check_and_reserve_launch_slot(app_settings).await {
            Ok(slot) => slot,
            Err(err) => {
                tracing::warn!(
                    "[ensure_browser_worker] Launch blocked by hardware guard for {}: {}",
                    browser_id,
                    err
                );
                return;
            }
        };

    let mut custom_args =
        crate::core::browser::admission::build_global_engine_args(app_settings, headless, false);
    let mut grid_guard = None;
    let mut grid_bounds = None;
    if app_settings.grid.enabled && !headless {
        let (guard, slot_idx, active_after) =
            crate::core::browser::admission::reserve_grid_slot(browser_id, &app_settings.grid)
                .await;
        grid_guard = Some(guard);
        let computed = crate::core::browser::admission::apply_grid_launch_args_for_count_async(
            &mut custom_args,
            &app_settings.grid,
            slot_idx,
            active_after,
        )
        .await;
        grid_bounds = app_settings
            .grid
            .behavior
            .enforce_cdp_bounds
            .then_some(computed);
    }

    if let Some(ref ua) = app_settings.engine.user_agent
        && !ua.is_empty()
    {
        custom_args.push(format!("--user-agent={}", ua));
    }

    let mut manager = BrowserManager::new(BrowserManagerOptions {
        default_browser,
        runtime_version: app_settings.engine.runtime_version.clone(),
        browser_id: browser_id.to_string(),
        headless,
        extension_paths: ext_path_strings,
        custom_args,
        user_data_dir: None,
        launch_timeout_secs: u64::from(app_settings.lifecycle.launch_timeout_secs),
        graceful_shutdown_timeout_ms: u64::from(
            app_settings.lifecycle.graceful_shutdown_timeout_secs,
        ) * 1000,
        window_bounds: grid_bounds,
    });

    let launch_result = manager.launch().await;
    drop(launch_slot);
    match launch_result {
        Ok(ws_url) => {
            if let Some(ref mut guard) = grid_guard {
                guard.disarm();
            }
            tracing::info!(
                "[ensure_browser_worker] Browser launched successfully via CDP: {}",
                ws_url
            );
            connected_browsers()
                .write()
                .await
                .insert(browser_id.to_string());
        }
        Err(e) => {
            eprintln!(
                "Failed to launch browser daemon (maybe already running): {}",
                e
            );
            if browser_registry()
                .read()
                .await
                .contains_key(&browser_id.to_string())
            {
                connected_browsers()
                    .write()
                    .await
                    .insert(browser_id.to_string());
            }
        }
    }
}
