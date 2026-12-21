use crate::AppState;
use crate::core::browser::archive::{get_browsers_base_path, unzip_browser_folder};
use crate::core::browser::manager::{BrowserManager, BrowserManagerOptions, browser_registry};
use crate::core::browser::profile_config::{
    deterministic_seed_for_profile, is_valid_id, push_antidetect_args_for_driver,
    sanitize_startup_flags, validate_proxy_uri,
};
use crate::core::error::ApiError;
use crate::core::models::settings::{GridSettings, normalize_engine_start_url};
use serde_json::json;

#[derive(Debug, Default, Clone)]
pub struct WorkAreaBounds {
    pub screen_width: Option<u32>,
    pub screen_height: Option<u32>,
    pub offset_x: Option<i32>,
    pub offset_y: Option<i32>,
}

#[derive(Debug, Default, Clone)]
pub struct LaunchSessionParams {
    pub headless: Option<bool>,
    pub start_url: Option<String>,
    pub startup_urls: Option<Vec<String>>,
    pub proxy: Option<String>,
    pub args: Option<Vec<String>>,
    pub viewport: Option<Vec<u32>>,
    pub work_area: Option<WorkAreaBounds>,
}

#[derive(Debug, Clone)]
pub struct LaunchSessionResult {
    pub status: String,
    pub message: String,
    pub browser_id: String,
    pub pid: Option<u32>,
    pub debugging_port: Option<u16>,
    pub ws_url: Option<String>,
    pub user_data_dir: Option<String>,
    pub proxy_forward_port: Option<u16>,
}

/// Apply host work-area bounds (`screen.avail*`) onto a [`GridSettings`] copy.
pub fn apply_work_area_bounds(grid: &mut GridSettings, work_area: Option<&WorkAreaBounds>) {
    let Some(wa) = work_area else {
        return;
    };
    if let Some(w) = wa.screen_width.filter(|&w| w >= 320) {
        grid.display.screen_width = w;
    }
    if let Some(h) = wa.screen_height.filter(|&h| h >= 240) {
        grid.display.screen_height = h;
    }
    if let Some(ox) = wa.offset_x {
        grid.display.offset_x = ox;
    }
    if let Some(oy) = wa.offset_y {
        grid.display.offset_y = oy;
    }
}

pub fn validate_startup_url(raw: &str) -> Result<Option<String>, ApiError> {
    normalize_engine_start_url(Some(raw)).map_err(ApiError::BadRequest)
}

pub async fn find_live_session(browser_id: &str) -> Option<LaunchSessionResult> {
    let pid = { browser_registry().read().await.get(browser_id).copied() }?;
    crate::core::browser::pid_tracker::lookup_live_process_name_async(pid).await?;
    let existing_session = crate::core::browser::manager::browser_sessions()
        .read()
        .await
        .get(browser_id)
        .cloned()?;

    browser::touch_session_activity(browser_id).await;
    Some(LaunchSessionResult {
        status: "success".to_string(),
        message: "Browser session already running".to_string(),
        browser_id: browser_id.to_string(),
        pid: Some(existing_session.pid),
        debugging_port: Some(existing_session.debugging_port),
        ws_url: Some(existing_session.ws_url),
        user_data_dir: Some(existing_session.user_data_dir),
        proxy_forward_port: existing_session.proxy_forward_port,
    })
}

fn validate_fail_closed_proxy(
    fail_closed: bool,
    db_proxy_id: Option<&str>,
    effective_proxy: Option<&str>,
    has_proxy: bool,
) -> Result<(), ApiError> {
    if !fail_closed {
        return Ok(());
    }
    if db_proxy_id.is_some() && !has_proxy {
        return Err(ApiError::Conflict(
            "PROXY_FAIL_CLOSED: Assigned proxy pool has no available proxy and network.proxyFailClosed is enabled."
                .to_string(),
        ));
    }
    if let Some(raw_proxy) = effective_proxy
        && !raw_proxy.trim().is_empty()
        && let Err(err) = browser::ProxyEndpoint::parse(raw_proxy.trim())
    {
        return Err(ApiError::Conflict(format!(
            "PROXY_FAIL_CLOSED: Invalid proxy URI ({}) while network.proxyFailClosed is enabled.",
            err
        )));
    }
    Ok(())
}

async fn verify_fail_closed_proxy_reachable(
    fail_closed: bool,
    effective_proxy: Option<&str>,
    timeout_secs: u32,
) -> Result<(), ApiError> {
    if !fail_closed {
        return Ok(());
    }
    let Some(raw_proxy) = effective_proxy.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let ep = browser::ProxyEndpoint::parse(raw_proxy).map_err(|err| {
        ApiError::Conflict(format!(
            "PROXY_FAIL_CLOSED: Invalid proxy URI ({err}) while network.proxyFailClosed is enabled."
        ))
    })?;
    let timeout = std::time::Duration::from_secs(u64::from(timeout_secs.clamp(1, 5)));
    match tokio::time::timeout(
        timeout,
        tokio::net::TcpStream::connect((ep.host.as_str(), ep.port)),
    )
    .await
    {
        Ok(Ok(stream)) => {
            drop(stream);
            Ok(())
        }
        Ok(Err(err)) => Err(ApiError::Conflict(format!(
            "PROXY_FAIL_CLOSED: Upstream proxy {}:{} is unreachable ({err}). Launch aborted to prevent IP leak.",
            ep.host, ep.port
        ))),
        Err(_) => Err(ApiError::Conflict(format!(
            "PROXY_FAIL_CLOSED: Timed out probing upstream proxy {}:{} after {}s. Launch aborted to prevent IP leak.",
            ep.host,
            ep.port,
            timeout.as_secs()
        ))),
    }
}

async fn ensure_runtime_available(effective_runtime_version: Option<&str>) -> Result<(), ApiError> {
    if browser::resolve_installed_runtime_executable_path(effective_runtime_version).is_none() {
        browser::resolve_runtime_executable_path(effective_runtime_version)
            .await
            .map_err(|err| {
                let msg = err.to_string();
                match browser::classify_driver_error_code(&msg) {
                    "DRIVER_DOWNLOAD_CANCELED" => ApiError::Conflict(msg),
                    "DRIVER_VERSION_NOT_FOUND" => ApiError::BadRequest(msg),
                    _ => ApiError::ExecutionFailed(msg),
                }
            })?;
    }
    Ok(())
}

pub async fn launch_browser_session(
    state: &AppState,
    browser_id: &str,
    params: LaunchSessionParams,
) -> Result<LaunchSessionResult, ApiError> {
    if !is_valid_id(browser_id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }
    let browser_id = browser_id.to_string();

    let validated_proxy = validate_proxy_uri(params.proxy.as_deref())?;
    let validated_args = match params.args.as_deref() {
        Some(extra_args) => Some(sanitize_startup_flags(extra_args)?),
        None => None,
    };
    let validated_startup_urls = match params.startup_urls {
        Some(ref urls) => {
            let mut clean_urls = Vec::with_capacity(urls.len());
            for url in urls {
                if let Some(valid) = validate_startup_url(url)? {
                    clean_urls.push(valid);
                }
            }
            Some(clean_urls)
        }
        None => None,
    };
    let validated_start_url = match params.start_url.as_deref() {
        Some(url) => validate_startup_url(url)?,
        None => None,
    };

    let _lock =
        crate::core::browser::worker_coordinator::get_browser_launcher_lock(&browser_id).await;
    let _guard = _lock.lock().await;

    if let Some(running) = find_live_session(&browser_id).await {
        return Ok(running);
    }

    {
        browser_registry().write().await.remove(&browser_id);
        crate::core::browser::manager::browser_sessions()
            .write()
            .await
            .remove(&browser_id);
    }

    let id_for_read = browser_id.clone();
    let secret_store = crate::core::secrets::SecretStore::for_data_dir(&state.config.data_dir);
    let (profile_opt, pool_proxy_uri, app_settings) = state
        .db
        .read(move |db| {
            let prof = db.browsers().get_browser(&id_for_read).ok().flatten();
            let pool_uri = match prof
                .as_ref()
                .and_then(|p| p.proxy_id.as_deref())
                .and_then(|pid| db.proxies().get_proxy(pid).ok().flatten())
                .filter(|px| px.is_active)
            {
                Some(px) => {
                    let unsealed_pw = match px.password.as_deref() {
                        Some(pw) => Some(secret_store.unseal_value(pw).map_err(|e| {
                            ApiError::Internal(format!(
                                "Failed to decrypt pool proxy password: {e}"
                            ))
                        })?),
                        None => None,
                    };
                    Some(px.to_uri_with_password(unsealed_pw.as_deref()))
                }
                None => None,
            };
            let settings = db.settings().get_settings().unwrap_or_default();
            Ok((prof, pool_uri, settings))
        })
        .await?;

    let profile = profile_opt
        .ok_or_else(|| ApiError::NotFound(format!("Browser profile '{}' not found", browser_id)))?;

    let (
        workspace_id,
        db_user_agent,
        db_timezone,
        db_proxy,
        db_proxy_id,
        db_extensions,
        mut db_fp,
        db_flags,
        db_urls,
        db_runtime_version,
    ) = (
        profile.workspace_id,
        profile.user_agent,
        profile.timezone,
        profile.proxy,
        profile.proxy_id,
        profile.extensions,
        profile.fingerprint_config,
        profile.startup_flags,
        profile.startup_urls,
        profile.runtime_version,
    );

    let headless = params.headless.unwrap_or(app_settings.engine.headless);
    let use_grid = app_settings.grid.enabled && !headless;

    let secret_store = crate::core::secrets::SecretStore::for_data_dir(&state.config.data_dir);
    let unsealed_db_proxy =
        match db_proxy.as_deref() {
            Some(raw) => Some(secret_store.unseal_proxy_uri(raw).map_err(|e| {
                ApiError::Internal(format!("Failed to decrypt profile proxy: {e}"))
            })?),
            None => None,
        };
    let effective_proxy = validated_proxy.or(unsealed_db_proxy).or(pool_proxy_uri);
    let has_proxy = effective_proxy
        .as_deref()
        .is_some_and(|p| !p.trim().is_empty());

    validate_fail_closed_proxy(
        app_settings.network.proxy_fail_closed,
        db_proxy_id.as_deref(),
        effective_proxy.as_deref(),
        has_proxy,
    )?;
    verify_fail_closed_proxy_reachable(
        app_settings.network.proxy_fail_closed,
        effective_proxy.as_deref(),
        app_settings.network.proxy_probe_timeout_secs,
    )
    .await?;

    let browsers_base_path = get_browsers_base_path(&state.config.data_dir).await;
    let target_dir = std::path::Path::new(&state.config.data_dir)
        .join(&browsers_base_path)
        .join(&browser_id);
    crate::core::browser::manager::sanitize_browser_profile(&target_dir, false).await;

    if let Err(e) = unzip_browser_folder(&browser_id, &state.config.data_dir).await {
        tracing::error!("Failed to unzip browser folder: {}", e);
        return Err(ApiError::Internal(format!(
            "Failed to unzip browser: {}",
            e
        )));
    }

    let effective_runtime_version = db_runtime_version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| app_settings.engine.runtime_version.clone());

    ensure_runtime_available(effective_runtime_version.as_deref()).await?;

    // Reserve capacity slot & enforce CPU/RAM crash guards only after driver download finishes
    let launch_slot =
        crate::core::browser::admission::check_and_reserve_launch_slot(&app_settings).await?;

    let mut custom_args = crate::core::browser::admission::build_global_engine_args(
        &app_settings,
        headless,
        has_proxy,
    );

    let effective_ua = db_user_agent.or(app_settings.engine.user_agent.clone());
    if let Some(ref ua) = effective_ua
        && !ua.is_empty()
    {
        custom_args.push(format!("--user-agent={}", ua));
    }

    // Only inject timezone spoofing when routing through a proxy; direct launches use host IP timezone.
    if has_proxy
        && let Some(ref tz) = db_timezone
        && !tz.is_empty()
    {
        custom_args.push(format!("--timezone={}", tz));
    }

    if let Some(ref proxy) = effective_proxy
        && !proxy.trim().is_empty()
    {
        custom_args.push(format!("--proxy-server={}", proxy.trim()));
    }

    if db_fp.seed.unwrap_or(0) == 0 {
        db_fp.seed = Some(deterministic_seed_for_profile(&browser_id));
    }
    if db_fp.webrtc_mode.is_none() {
        db_fp.webrtc_mode = Some(app_settings.network.webrtc_mode.clone());
    }
    if has_proxy
        && db_fp.lang.is_none()
        && let Some(ref tz) = db_timezone
        && let Some((auto_lang, auto_accept_lang)) =
            crate::core::browser::randomizer::infer_locale_for_timezone(tz)
    {
        db_fp.lang = Some(auto_lang.to_string());
        if db_fp.accept_lang.is_none() {
            db_fp.accept_lang = Some(auto_accept_lang.to_string());
        }
    }

    push_antidetect_args_for_driver(
        &mut custom_args,
        &db_fp,
        has_proxy,
        use_grid,
        effective_runtime_version.as_deref(),
    );

    let mut effective_grid = app_settings.grid.clone();
    apply_work_area_bounds(&mut effective_grid, params.work_area.as_ref());

    let mut grid_slot_guard = None;
    let grid_bounds = if use_grid {
        let (guard, slot_idx, active_after) =
            crate::core::browser::admission::reserve_grid_slot(&browser_id, &effective_grid).await;
        grid_slot_guard = Some(guard);
        let computed = crate::core::browser::admission::apply_grid_launch_args_for_count_async(
            &mut custom_args,
            &effective_grid,
            slot_idx,
            active_after,
        )
        .await;
        effective_grid
            .behavior
            .enforce_cdp_bounds
            .then_some(computed)
    } else {
        None
    };

    if !use_grid
        && let Some(ref vp) = params.viewport
        && vp.len() >= 2
    {
        custom_args.retain(|a| !a.starts_with("--window-size="));
        custom_args.push(format!("--window-size={},{}", vp[0], vp[1]));
    }

    for flag in db_flags {
        if !custom_args.contains(&flag) {
            custom_args.push(flag);
        }
    }

    if let Some(ref extra_args) = validated_args {
        custom_args.extend(extra_args.clone());
    }

    let profile_urls = validated_startup_urls.unwrap_or(db_urls);
    for url in &profile_urls {
        if let Some(clean) = validate_startup_url(url)?
            && !custom_args.iter().any(|a| a == &clean)
        {
            custom_args.push(clean);
        }
    }

    let fallback_start_url = if validated_start_url.is_none() && profile_urls.is_empty() {
        app_settings
            .engine
            .start_url
            .as_deref()
            .and_then(|raw| validate_startup_url(raw).ok().flatten())
    } else {
        None
    };

    if let Some(ref start_url) = validated_start_url.or(fallback_start_url)
        && !custom_args.iter().any(|a| a == start_url)
    {
        custom_args.push(start_url.clone());
    }

    let profile_ext_ids = db_extensions.unwrap_or_default();
    let resolved_ext_paths = browser::resolve_profile_extension_paths(&profile_ext_ids).await;
    let ext_path_strings: Vec<String> = resolved_ext_paths
        .into_iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();

    let mut manager = BrowserManager::new(BrowserManagerOptions {
        default_browser: "chromium".to_string(),
        runtime_version: effective_runtime_version,
        browser_id: browser_id.clone(),
        headless,
        extension_paths: ext_path_strings,
        custom_args,
        user_data_dir: Some(target_dir.to_string_lossy().to_string()),
        launch_timeout_secs: u64::from(app_settings.lifecycle.launch_timeout_secs),
        graceful_shutdown_timeout_ms: u64::from(
            app_settings.lifecycle.graceful_shutdown_timeout_secs,
        ) * 1000,
        window_bounds: grid_bounds,
    });

    let ws_url = manager
        .launch()
        .await
        .map_err(|e| ApiError::Internal(format!("Failed to launch browser: {}", e)))?;
    if let Some(ref mut guard) = grid_slot_guard {
        guard.disarm();
    }
    drop(launch_slot);

    if use_grid
        && effective_grid.mode.eq_ignore_ascii_case("auto")
        && effective_grid.behavior.enforce_cdp_bounds
    {
        let _ = crate::core::browser::admission::teleport_live_grid_windows(&effective_grid).await;
    }

    let pid = manager.get_pid();
    let (debugging_port, actual_user_data_dir, proxy_forward_port) = {
        let sessions = crate::core::browser::manager::browser_sessions()
            .read()
            .await;
        if let Some(sess) = sessions.get(&browser_id) {
            (
                Some(sess.debugging_port),
                Some(sess.user_data_dir.clone()),
                sess.proxy_forward_port,
            )
        } else {
            (None, Some(target_dir.to_string_lossy().to_string()), None)
        }
    };

    let bid_for_log = browser_id.clone();
    let detail_str = match (pid, debugging_port) {
        (Some(p), Some(port)) => format!("PID {p} · :{port}"),
        (None, Some(port)) => format!(":{port}"),
        (Some(p), None) => format!("PID {p}"),
        _ => String::new(),
    };
    let start_url_for_log = params.start_url.clone();
    let _ = state
        .db
        .write(move |db| {
            let _ = db.browsers().append_browser_activity(
                &bid_for_log,
                "session_start",
                Some("Session started"),
                start_url_for_log.as_deref(),
                if detail_str.is_empty() {
                    None
                } else {
                    Some(detail_str.as_str())
                },
                None,
            );
            Ok(())
        })
        .await;

    let _ = state.tx.send(
        json!({
            "type": "browser_running",
            "id": browser_id,
            "workspaceId": workspace_id,
            "pid": pid,
            "debuggingPort": debugging_port,
            "wsUrl": ws_url,
            "proxyForwardPort": proxy_forward_port,
        })
        .to_string(),
    );

    Ok(LaunchSessionResult {
        status: "success".to_string(),
        message: "Browser session launched successfully".to_string(),
        browser_id,
        pid,
        debugging_port,
        ws_url: Some(ws_url),
        user_data_dir: actual_user_data_dir,
        proxy_forward_port,
    })
}
