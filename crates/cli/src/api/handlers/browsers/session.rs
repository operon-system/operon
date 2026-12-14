use super::types::StopBrowserResponse;
use crate::AppState;
use crate::core::browser::archive::{get_browsers_base_path, unzip_browser_folder};
use crate::core::browser::lifecycle::{emit_browser_sync_sse, emit_browser_sync_sse_tx};
pub(crate) use crate::core::browser::lifecycle::{
    stop_browser_session, yield_input_sync_for_profiles,
};
use crate::core::browser::manager::{BrowserManager, BrowserManagerOptions, browser_registry};
use crate::core::browser::profile_config::{
    deterministic_seed_for_profile, is_valid_id, push_antidetect_args_for_driver,
    sanitize_startup_flags, validate_proxy_uri,
};
use crate::core::error::ApiError;
use axum::body::Bytes;
use axum::extract::{Json, Path, Query, State};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{IntoParams, ToSchema};

#[derive(Debug, Deserialize, ToSchema, Default, Clone)]
#[serde(rename_all = "camelCase")]
/// Optional host display work-area bounds reported by UI (`screen.avail*`).
pub struct GridWorkArea {
    pub screen_width: Option<u32>,
    pub screen_height: Option<u32>,
    pub offset_x: Option<i32>,
    pub offset_y: Option<i32>,
}

#[derive(Debug, Deserialize, ToSchema, Default, Clone)]
#[serde(rename_all = "camelCase")]
#[schema(example = json!({
    "headless": false,
    "startUrl": "https://www.google.com",
    "proxy": "socks5://127.0.0.1:1080",
    "args": ["--start-maximized"]
}))]
/// Request options when initiating a browser session
pub struct StartBrowserSessionRequest {
    pub headless: Option<bool>,
    pub start_url: Option<String>,
    pub startup_urls: Option<Vec<String>>,
    pub proxy: Option<String>,
    pub args: Option<Vec<String>>,
    pub viewport: Option<Vec<u32>>,
    pub work_area: Option<GridWorkArea>,
}

#[derive(Debug, Deserialize, ToSchema, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TileBrowserWindowsRequest {
    pub work_area: Option<GridWorkArea>,
    pub enabled: Option<bool>,
    pub mode: Option<String>,
    pub columns: Option<u32>,
    pub rows: Option<u32>,
    pub margin: Option<u32>,
    pub scale_factor: Option<f64>,
    pub monitor_index: Option<u32>,
    pub persist: Option<bool>,
    pub browser_ids: Option<Vec<String>>,
    pub window_state: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
pub struct FocusBrowserResponse {
    pub status: String,
    pub message: String,
    pub browser_id: String,
    pub target_id: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TileBrowserWindowsResponse {
    pub tiled: usize,
    pub failed: usize,
    pub skipped_no_cdp: usize,
    pub columns: u32,
    pub rows: u32,
    pub mode: String,
}

fn apply_tile_overrides(
    grid: &mut crate::core::models::settings::GridSettings,
    req: &TileBrowserWindowsRequest,
) -> Result<(), ApiError> {
    apply_work_area_override(grid, req.work_area.as_ref());
    if let Some(enabled) = req.enabled {
        grid.enabled = enabled;
    }
    if let Some(ref raw_mode) = req.mode {
        grid.mode = raw_mode.clone();
    }
    if let Some(cols) = req.columns {
        grid.matrix.columns = cols;
    }
    if let Some(rows) = req.rows {
        grid.matrix.rows = rows;
    }
    if let Some(margin) = req.margin {
        grid.display.margin = margin;
    }
    if let Some(scale) = req.scale_factor {
        grid.behavior.scale_factor = scale;
    }
    if let Some(mon_idx) = req.monitor_index {
        grid.display.monitor_index = mon_idx;
    }
    grid.normalize_and_validate().map_err(ApiError::BadRequest)
}

fn apply_work_area_override(
    grid: &mut crate::core::models::settings::GridSettings,
    work_area: Option<&GridWorkArea>,
) {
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

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
/// Response descriptor containing active browser session connection parameters
pub struct StartBrowserSessionResponse {
    pub status: String,
    pub message: String,
    pub browser_id: String,
    pub pid: Option<u32>,
    pub debugging_port: Option<u16>,
    pub ws_url: Option<String>,
    pub user_data_dir: Option<String>,
    pub proxy_forward_port: Option<u16>,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/session",
    operation_id = "start_browser",
    summary = "Launch isolated browser profile instance",
    description = "Spawns a Chromium process with deterministic antidetect fingerprint args, proxy auth forwarding, local lock verification, and extensions.",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier")
    ),
    request_body = StartBrowserSessionRequest,
    responses(
        (status = 200, description = "Browser session started", body = StartBrowserSessionResponse),
        (status = 400, description = "Invalid browser ID or configuration error", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Browser profile not found", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Profile session is already locked locally", body = crate::core::error::ApiErrorResponse),
        (status = 429, description = "Host concurrency limit or hardware safety guard reached", body = crate::core::error::ApiErrorResponse),
        (status = 500, description = "Process spawn failure", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn start_browser(
    State(state): State<AppState>,
    Path(browser_id): Path<String>,
    body: Bytes,
) -> Result<Json<StartBrowserSessionResponse>, ApiError> {
    let req: StartBrowserSessionRequest = if body.is_empty() {
        StartBrowserSessionRequest::default()
    } else {
        serde_json::from_slice::<StartBrowserSessionRequest>(&body)
            .map_err(|e| ApiError::BadRequest(format!("Invalid JSON payload: {e}")))?
    };
    let resp = launch_browser_session(&state, &browser_id, req).await?;
    Ok(Json(resp))
}

pub(crate) fn validate_startup_url(raw: &str) -> Result<Option<String>, ApiError> {
    crate::core::models::settings::normalize_engine_start_url(Some(raw))
        .map_err(ApiError::BadRequest)
}

pub(crate) async fn launch_browser_session(
    state: &AppState,
    browser_id: &str,
    req: StartBrowserSessionRequest,
) -> Result<StartBrowserSessionResponse, ApiError> {
    if !is_valid_id(browser_id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }
    let browser_id = browser_id.to_string();

    let validated_proxy = validate_proxy_uri(req.proxy.as_deref())?;
    let validated_args = match req.args.as_deref() {
        Some(extra_args) => Some(sanitize_startup_flags(extra_args)?),
        None => None,
    };
    let validated_startup_urls = match req.startup_urls {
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
    let validated_start_url = match req.start_url.as_deref() {
        Some(url) => validate_startup_url(url)?,
        None => None,
    };

    let _lock =
        crate::core::browser::worker_coordinator::get_browser_launcher_lock(&browser_id).await;
    let _guard = _lock.lock().await;

    let existing_session = {
        let registry = browser_registry().read().await;
        let pid_opt = registry.get(&browser_id).copied();
        if let Some(pid) = pid_opt {
            let mut sys = sysinfo::System::new();
            sys.refresh_processes(sysinfo::ProcessesToUpdate::All, false);
            if sys.process(sysinfo::Pid::from_u32(pid)).is_some() {
                crate::core::browser::manager::browser_sessions()
                    .read()
                    .await
                    .get(&browser_id)
                    .cloned()
            } else {
                None
            }
        } else {
            None
        }
    };

    if let Some(sess) = existing_session {
        browser::touch_session_activity(&browser_id).await;
        return Ok(StartBrowserSessionResponse {
            status: "success".to_string(),
            message: "Browser session already running".to_string(),
            browser_id,
            pid: Some(sess.pid),
            debugging_port: Some(sess.debugging_port),
            ws_url: Some(sess.ws_url),
            user_data_dir: Some(sess.user_data_dir),
            proxy_forward_port: sess.proxy_forward_port,
        });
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
            let pool_uri = prof
                .as_ref()
                .and_then(|p| p.proxy_id.as_deref())
                .and_then(|pid| db.proxies().get_proxy(pid).ok().flatten())
                .filter(|px| px.is_active)
                .map(|px| {
                    let unsealed_pw = px
                        .password
                        .as_deref()
                        .and_then(|pw| secret_store.unseal_value(pw).ok());
                    px.to_uri_with_password(unsealed_pw.as_deref())
                });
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

    let headless = req.headless.unwrap_or(app_settings.engine.headless);
    let use_grid = app_settings.grid.enabled && !headless;

    let secret_store = crate::core::secrets::SecretStore::for_data_dir(&state.config.data_dir);
    let unsealed_db_proxy = db_proxy
        .as_deref()
        .map(|raw| secret_store.unseal_proxy_uri(raw));
    let effective_proxy = validated_proxy.or(unsealed_db_proxy).or(pool_proxy_uri);
    let has_proxy = effective_proxy
        .as_deref()
        .is_some_and(|p| !p.trim().is_empty());

    if app_settings.network.proxy_fail_closed {
        if db_proxy_id.is_some() && !has_proxy {
            return Err(ApiError::Conflict(
                "PROXY_FAIL_CLOSED: Assigned proxy pool has no available proxy and network.proxyFailClosed is enabled."
                    .to_string(),
            ));
        }
        if let Some(ref raw_proxy) = effective_proxy
            && !raw_proxy.trim().is_empty()
            && let Err(err) = browser::ProxyEndpoint::parse(raw_proxy.trim())
        {
            return Err(ApiError::Conflict(format!(
                "PROXY_FAIL_CLOSED: Invalid proxy URI ({}) while network.proxyFailClosed is enabled.",
                err
            )));
        }
    }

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

    if browser::resolve_installed_runtime_executable_path(effective_runtime_version.as_deref())
        .is_none()
    {
        browser::resolve_runtime_executable_path(effective_runtime_version.as_deref())
            .await
            .map_err(|err| {
                let msg = err.to_string();
                let code = browser::classify_driver_error_code(&msg);
                match code {
                    "DRIVER_DOWNLOAD_CANCELED" => ApiError::Conflict(msg),
                    "DRIVER_VERSION_NOT_FOUND" => ApiError::BadRequest(msg),
                    _ => ApiError::ExecutionFailed(msg),
                }
            })?;
    }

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
    apply_work_area_override(&mut effective_grid, req.work_area.as_ref());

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
        && let Some(ref vp) = req.viewport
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
        let clean = url.trim();
        if !clean.is_empty() && !custom_args.iter().any(|a| a == clean) {
            custom_args.push(clean.to_string());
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
    let start_url_for_log = req.start_url.clone();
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

    Ok(StartBrowserSessionResponse {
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

#[derive(Debug, Deserialize, IntoParams)]
pub struct StopBrowserQuery {
    /// If true, forcefully kills the process immediately without graceful closing or saving cache
    pub force: Option<bool>,
}

#[utoipa::path(
    tag = "Browsers",
    delete,
    path = "/api/v1/browsers/{id}/session",
    operation_id = "stop_browser_session",
    summary = "Terminate or stop an active browser session",
    description = "Gracefully closes the running browser process (or forcefully if force=true), sanitizes volatile caches, cleans up locks, and syncs profile data.",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier"),
        StopBrowserQuery
    ),
    responses(
        (status = 200, description = "Browser session terminated successfully", body = StopBrowserResponse),
        (status = 400, description = "Invalid browser ID", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn stop_browser(
    State(state): State<crate::AppState>,
    Path(browser_id): Path<String>,
    Query(query): Query<StopBrowserQuery>,
) -> Result<Json<StopBrowserResponse>, ApiError> {
    let outcome = stop_browser_session(&state, &browser_id, query.force.unwrap_or(false)).await?;
    Ok(Json(StopBrowserResponse {
        status: "success".to_string(),
        message: outcome.message,
    }))
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/focus",
    operation_id = "focus_browser",
    summary = "Restore and bring a running browser session window to the front",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier")
    ),
    responses(
        (status = 200, description = "Browser window focused", body = FocusBrowserResponse),
        (status = 400, description = "Invalid browser ID", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Browser profile not found", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Browser session is not running", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn focus_browser(
    State(state): State<AppState>,
    Path(browser_id): Path<String>,
) -> Result<Json<FocusBrowserResponse>, ApiError> {
    if !is_valid_id(&browser_id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    let id_for_db = browser_id.clone();
    let exists = state
        .db
        .read(move |db| Ok(db.browsers().get_browser(&id_for_db)?))
        .await?
        .is_some();
    if !exists {
        return Err(ApiError::NotFound("Browser profile not found".to_string()));
    }

    let (pid_opt, ws_url_opt) = {
        let reg = browser_registry().read().await;
        let sessions = crate::core::browser::manager::browser_sessions()
            .read()
            .await;
        let sess = sessions.get(&browser_id);
        let pid = reg
            .get(&browser_id)
            .copied()
            .or_else(|| sess.map(|s| s.pid));
        let ws_url = sess.map(|s| s.ws_url.clone());
        (pid, ws_url)
    };

    if pid_opt.is_none() && ws_url_opt.is_none() {
        return Err(ApiError::Conflict(
            "Browser session is not running".to_string(),
        ));
    }

    let target_id = browser::focus_browser_window(ws_url_opt.as_deref(), pid_opt)
        .await
        .map_err(ApiError::Internal)?;

    browser::touch_session_activity(&browser_id).await;

    Ok(Json(FocusBrowserResponse {
        status: "success".to_string(),
        message: "Browser window focused".to_string(),
        browser_id,
        target_id,
    }))
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/grid/tile",
    operation_id = "tile_browser_windows",
    summary = "Arrange running browser windows across screen grid cells via CDP",
    request_body = TileBrowserWindowsRequest,
    responses(
        (status = 200, description = "Running windows arranged inside window grid", body = TileBrowserWindowsResponse),
        (status = 400, description = "Invalid browser IDs or window state", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn tile_browser_windows(
    State(state): State<AppState>,
    body: Bytes,
) -> Result<Json<TileBrowserWindowsResponse>, ApiError> {
    let req: TileBrowserWindowsRequest = if body.is_empty() {
        TileBrowserWindowsRequest::default()
    } else {
        serde_json::from_slice::<TileBrowserWindowsRequest>(&body)
            .map_err(|e| ApiError::BadRequest(format!("Invalid JSON payload: {e}")))?
    };

    let normalized_state = match req.window_state.as_deref().map(str::trim) {
        None | Some("") | Some("normal") => "normal",
        Some("minimized") => "minimized",
        Some(other) => {
            return Err(ApiError::BadRequest(format!(
                "Unsupported windowState '{other}'; expected 'normal' or 'minimized'"
            )));
        }
    };

    let filter_ids = match req.browser_ids.as_ref() {
        Some(ids) => {
            let mut set = std::collections::HashSet::with_capacity(ids.len());
            for id in ids {
                if !is_valid_id(id) {
                    return Err(ApiError::BadRequest(format!("Invalid browser ID '{id}'")));
                }
                set.insert(id.clone());
            }
            Some(set)
        }
        None => None,
    };

    let mut settings = state
        .db
        .read(|db| Ok(db.settings().get_settings().unwrap_or_default()))
        .await?;
    apply_tile_overrides(&mut settings.grid, &req)?;

    if req.persist == Some(true) {
        settings
            .normalize_and_validate()
            .map_err(ApiError::BadRequest)?;
        let saved = settings.clone();
        state
            .db
            .write(move |db| {
                db.settings().save_settings(&saved)?;
                Ok(())
            })
            .await?;
        let _ = state
            .tx
            .send(serde_json::json!({ "type": "settings_updated" }).to_string());
    }

    let outcome = if normalized_state == "minimized" {
        crate::core::browser::admission::minimize_live_grid_windows(filter_ids.as_ref()).await
    } else {
        crate::core::browser::admission::teleport_live_grid_windows_filtered(
            &settings.grid,
            filter_ids.as_ref(),
        )
        .await
    };

    Ok(Json(TileBrowserWindowsResponse {
        tiled: outcome.tiled,
        failed: outcome.failed,
        skipped_no_cdp: outcome.skipped_no_cdp,
        columns: outcome.dimensions.0,
        rows: outcome.dimensions.1,
        mode: if normalized_state == "minimized" {
            "minimized".to_string()
        } else {
            settings.grid.mode
        },
    }))
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BrowserSyncOptionsDto {
    #[serde(default = "sync_default_true")]
    pub mirror_mouse: bool,
    #[serde(default = "sync_default_true")]
    pub mirror_keyboard: bool,
    #[serde(default = "sync_default_true")]
    pub mirror_scroll: bool,
    #[serde(default)]
    pub mirror_navigation: bool,
}

fn sync_default_true() -> bool {
    true
}

impl From<browser::InputSyncOptions> for BrowserSyncOptionsDto {
    fn from(v: browser::InputSyncOptions) -> Self {
        Self {
            mirror_mouse: v.mirror_mouse,
            mirror_keyboard: v.mirror_keyboard,
            mirror_scroll: v.mirror_scroll,
            mirror_navigation: v.mirror_navigation,
        }
    }
}

impl From<BrowserSyncOptionsDto> for browser::InputSyncOptions {
    fn from(v: BrowserSyncOptionsDto) -> Self {
        Self {
            mirror_mouse: v.mirror_mouse,
            mirror_keyboard: v.mirror_keyboard,
            mirror_scroll: v.mirror_scroll,
            mirror_navigation: v.mirror_navigation,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StartBrowserSyncRequest {
    pub master_id: String,
    pub slave_ids: Vec<String>,
    pub leader_target_id: Option<String>,
    pub options: Option<BrowserSyncOptionsDto>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BrowserSyncStatusResponse {
    pub active: bool,
    pub master_id: Option<String>,
    pub slave_ids: Vec<String>,
    pub options: BrowserSyncOptionsDto,
    pub started_at: Option<String>,
    pub tab_mode: String,
    pub multi_tab_warning: Option<String>,
}

impl From<browser::InputSyncStateSnapshot> for BrowserSyncStatusResponse {
    fn from(snap: browser::InputSyncStateSnapshot) -> Self {
        Self {
            active: snap.active,
            master_id: snap.master_id,
            slave_ids: snap.slave_ids,
            options: snap.options.into(),
            started_at: snap.started_at,
            tab_mode: snap.tab_mode,
            multi_tab_warning: snap.multi_tab_warning,
        }
    }
}

#[utoipa::path(
    tag = "Browsers",
    get,
    path = "/api/v1/browsers/sync",
    operation_id = "get_browser_sync_status",
    summary = "Get active local multi-session input sync status",
    responses((status = 200, description = "Current input sync state", body = BrowserSyncStatusResponse))
)]
pub async fn get_browser_sync_status() -> Json<BrowserSyncStatusResponse> {
    let snap = browser::InputSyncManager::global().status().await;
    Json(snap.into())
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/sync/start",
    operation_id = "start_browser_sync",
    summary = "Start mirroring pointer, scroll, keyboard, and navigation events from one leader session to followers",
    request_body = StartBrowserSyncRequest,
    responses(
        (status = 200, description = "Input sync started", body = BrowserSyncStatusResponse),
        (status = 400, description = "Invalid master or slave IDs", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Leader or follower sessions are not running with CDP", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn start_browser_sync(
    State(state): State<AppState>,
    Json(req): Json<StartBrowserSyncRequest>,
) -> Result<Json<BrowserSyncStatusResponse>, ApiError> {
    if !is_valid_id(&req.master_id) {
        return Err(ApiError::BadRequest(
            "Invalid master browser ID".to_string(),
        ));
    }
    let slave_ids: Vec<String> = req
        .slave_ids
        .iter()
        .filter(|id| id.as_str() != req.master_id.as_str())
        .cloned()
        .collect();
    if slave_ids.is_empty() {
        return Err(ApiError::BadRequest(
            "Select at least one follower session different from masterId".to_string(),
        ));
    }
    for sid in &slave_ids {
        if !is_valid_id(sid) {
            return Err(ApiError::BadRequest(format!(
                "Invalid follower browser ID '{sid}'"
            )));
        }
    }

    let (leader_target, follower_targets) = {
        let guard = crate::core::browser::manager::browser_sessions()
            .read()
            .await;
        let master_sess = guard.get(&req.master_id).ok_or_else(|| {
            ApiError::Conflict("Leader browser session is not running".to_string())
        })?;
        if master_sess.debugging_port == 0 || master_sess.ws_url.starts_with("zero-port") {
            return Err(ApiError::Conflict(
                "Leader session does not have an active CDP port".to_string(),
            ));
        }
        let leader = browser::InputSyncTarget {
            browser_id: req.master_id.clone(),
            port: master_sess.debugging_port,
            target_id: req.leader_target_id.clone(),
        };
        let mut followers = Vec::new();
        for sid in &slave_ids {
            if let Some(sess) = guard.get(sid)
                && sess.debugging_port > 0
                && !sess.ws_url.starts_with("zero-port")
            {
                followers.push(browser::InputSyncTarget {
                    browser_id: sid.clone(),
                    port: sess.debugging_port,
                    target_id: None,
                });
            }
        }
        if followers.is_empty() {
            return Err(ApiError::Conflict(
                "None of the selected follower sessions are running with CDP".to_string(),
            ));
        }
        (leader, followers)
    };

    let options: browser::InputSyncOptions = req.options.unwrap_or_default().into();
    let started_at = chrono::Utc::now().to_rfc3339();
    let sse_tx = state.tx.clone();
    let on_unexpected_stop: browser::SyncStopCallback = std::sync::Arc::new(move |snap| {
        emit_browser_sync_sse_tx(&sse_tx, &snap);
    });
    let snap = browser::InputSyncManager::global()
        .start(
            leader_target,
            follower_targets,
            options,
            started_at,
            Some(on_unexpected_stop),
        )
        .await
        .map_err(ApiError::Internal)?;

    emit_browser_sync_sse(&state, &snap);

    Ok(Json(snap.into()))
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/sync/stop",
    operation_id = "stop_browser_sync",
    summary = "Stop active local multi-session input sync",
    responses((status = 200, description = "Input sync stopped", body = BrowserSyncStatusResponse))
)]
pub async fn stop_browser_sync(State(state): State<AppState>) -> Json<BrowserSyncStatusResponse> {
    let snap = browser::InputSyncManager::global().stop().await;
    emit_browser_sync_sse(&state, &snap);
    Json(snap.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::infrastructure::db::OperonDbPool;
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    use std::sync::Arc;

    fn create_test_state() -> AppState {
        let db = OperonDbPool::new_in_memory().unwrap();
        let config = Arc::new(AppConfig::load());
        let (tx, _) = tokio::sync::broadcast::channel(16);
        AppState {
            db,
            config,
            tx,
            daemon_token: None,
        }
    }

    #[tokio::test]
    async fn start_browser_rejects_malformed_json() {
        let state = create_test_state();
        let err = start_browser(
            State(state),
            Path("prf_test".to_string()),
            Bytes::from_static(b"{not-valid-json"),
        )
        .await
        .unwrap_err();
        assert!(matches!(err, ApiError::BadRequest(_)));
        assert_eq!(err.into_response().status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn launch_browser_session_rejects_blocked_args_and_invalid_proxy() {
        let state = create_test_state();

        let err = launch_browser_session(
            &state,
            "prf_test",
            StartBrowserSessionRequest {
                args: Some(vec!["--no-sandbox".to_string()]),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(err, ApiError::BadRequest(_)));
        assert_eq!(err.into_response().status(), StatusCode::BAD_REQUEST);

        let proxy_err = launch_browser_session(
            &state,
            "prf_test",
            StartBrowserSessionRequest {
                proxy: Some("ftp://127.0.0.1:21".to_string()),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(proxy_err, ApiError::BadRequest(_)));
    }

    #[tokio::test]
    async fn launch_browser_session_rejects_invalid_start_and_startup_urls() {
        let state = create_test_state();

        let flag_url_err = launch_browser_session(
            &state,
            "prf_test",
            StartBrowserSessionRequest {
                start_url: Some("--remote-debugging-port=9222".to_string()),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(flag_url_err, ApiError::BadRequest(_)));
        assert_eq!(
            flag_url_err.into_response().status(),
            StatusCode::BAD_REQUEST
        );

        let bad_scheme_err = launch_browser_session(
            &state,
            "prf_test",
            StartBrowserSessionRequest {
                startup_urls: Some(vec!["file:///etc/passwd".to_string()]),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(bad_scheme_err, ApiError::BadRequest(_)));

        assert_eq!(
            validate_startup_url("https://example.com").unwrap(),
            Some("https://example.com".to_string())
        );
        assert_eq!(
            validate_startup_url("about:blank").unwrap(),
            Some("about:blank".to_string())
        );
        assert_eq!(validate_startup_url("   ").unwrap(), None);
    }

    #[tokio::test]
    async fn launch_browser_session_rejects_inactive_pool_proxy_when_fail_closed() {
        let tmp_dir =
            std::env::temp_dir().join(format!("operon_sess_proxy_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let mut cfg = AppConfig::load();
        cfg.data_dir = tmp_dir.to_string_lossy().to_string();
        let (tx, _) = tokio::sync::broadcast::channel(16);
        let state = AppState {
            db: OperonDbPool::new_in_memory().unwrap(),
            config: Arc::new(cfg),
            tx,
            daemon_token: None,
        };

        state
            .db
            .write(|db| {
                db.proxies()
                    .create_proxy(&crate::infrastructure::db::CreateProxyRecord {
                        id: "px_disabled",
                        workspace_id: "local-default",
                        protocol: "socks5",
                        host: "127.0.0.1",
                        port: 1080,
                        ..Default::default()
                    })
                    .unwrap();
                db.proxies()
                    .patch_proxy(
                        "px_disabled",
                        &crate::infrastructure::db::PatchProxyRecord {
                            is_active: Some(false),
                            ..Default::default()
                        },
                    )
                    .unwrap();
                db.browsers()
                    .create_browser_record(&crate::infrastructure::db::CreateBrowserRecord {
                        id: "prf_px_test",
                        workspace_id: "local-default",
                        name: "Proxy Fail Closed Test",
                        proxy_id: Some("px_disabled"),
                        ..Default::default()
                    })
                    .unwrap();
                Ok(())
            })
            .await
            .unwrap();

        let err =
            launch_browser_session(&state, "prf_px_test", StartBrowserSessionRequest::default())
                .await
                .unwrap_err();
        assert!(matches!(err, ApiError::Conflict(_)));
        assert_eq!(err.into_response().status(), StatusCode::CONFLICT);
        assert!(
            std::fs::read_dir(&tmp_dir).unwrap().count() == 0,
            "fail-closed block must leave no extracted profile directory on disk"
        );

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[tokio::test]
    async fn launch_browser_session_rejects_unknown_profile_with_not_found() {
        let state = create_test_state();
        let err = launch_browser_session(
            &state,
            "prf_missing_id",
            StartBrowserSessionRequest::default(),
        )
        .await
        .unwrap_err();
        assert!(matches!(err, ApiError::NotFound(_)));
        assert_eq!(err.into_response().status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn focus_browser_validates_existence_and_running_state() {
        let state = create_test_state();
        let missing_err = focus_browser(State(state.clone()), Path("prf_missing".to_string()))
            .await
            .unwrap_err();
        assert!(matches!(missing_err, ApiError::NotFound(_)));

        state
            .db
            .write(|db| {
                db.browsers()
                    .create_browser_record(&crate::infrastructure::db::CreateBrowserRecord {
                        id: "prf_stopped_focus",
                        workspace_id: "local-default",
                        name: "Stopped Profile",
                        ..Default::default()
                    })
                    .unwrap();
                Ok(())
            })
            .await
            .unwrap();

        let stopped_err = focus_browser(State(state), Path("prf_stopped_focus".to_string()))
            .await
            .unwrap_err();
        assert!(matches!(stopped_err, ApiError::Conflict(_)));
    }

    #[tokio::test]
    async fn tile_browser_windows_validates_filter_ids_and_window_state() {
        let state = create_test_state();
        let bad_state_err = tile_browser_windows(
            State(state.clone()),
            Bytes::from_static(br#"{"windowState":"invalid_state"}"#),
        )
        .await
        .unwrap_err();
        assert!(matches!(bad_state_err, ApiError::BadRequest(_)));

        let bad_id_err = tile_browser_windows(
            State(state.clone()),
            Bytes::from_static(br#"{"browserIds":["../bad"]}"#),
        )
        .await
        .unwrap_err();
        assert!(matches!(bad_id_err, ApiError::BadRequest(_)));

        let ok_res = tile_browser_windows(
            State(state),
            Bytes::from_static(br#"{"browserIds":["prf_none"],"windowState":"minimized"}"#),
        )
        .await
        .unwrap();
        assert_eq!(ok_res.0.tiled, 0);
        assert_eq!(ok_res.0.mode, "minimized");
    }

    #[tokio::test]
    async fn browser_sync_validates_master_and_follower_requirements() {
        let state = create_test_state();
        let initial = get_browser_sync_status().await;
        assert!(!initial.0.active);
        assert_eq!(initial.0.tab_mode, "single_tab");
        assert!(!initial.0.options.mirror_navigation);

        let same_target = start_browser_sync(
            State(state.clone()),
            Json(StartBrowserSyncRequest {
                master_id: "prf_a".to_string(),
                slave_ids: vec!["prf_a".to_string()],
                ..Default::default()
            }),
        )
        .await
        .unwrap_err();
        assert!(matches!(same_target, ApiError::BadRequest(_)));

        let stopped_leader = start_browser_sync(
            State(state.clone()),
            Json(StartBrowserSyncRequest {
                master_id: "prf_a".to_string(),
                slave_ids: vec!["prf_b".to_string()],
                ..Default::default()
            }),
        )
        .await
        .unwrap_err();
        assert!(matches!(stopped_leader, ApiError::Conflict(_)));

        let stopped = stop_browser_sync(State(state)).await;
        assert!(!stopped.0.active);
    }
}
