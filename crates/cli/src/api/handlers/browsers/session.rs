use super::types::StopBrowserResponse;
use crate::AppState;
use crate::core::browser::archive::{
    get_browsers_base_path, unzip_browser_folder, zip_browser_folder,
};
use crate::core::browser::manager::{BrowserManager, BrowserManagerOptions, browser_registry};
use crate::core::browser::profile_config::{
    deterministic_seed_for_profile, is_valid_id, push_antidetect_args_for_driver,
    sanitize_startup_flags, validate_proxy_uri,
};
use crate::core::error::ApiError;
use crate::infrastructure::db::FingerprintConfig;
use axum::body::Bytes;
use axum::extract::{Json, Path, Query, State};
use browser::connected_browsers;
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{IntoParams, ToSchema};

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

fn validate_startup_url(raw: &str) -> Result<Option<String>, ApiError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.starts_with('-') {
        return Err(ApiError::BadRequest(format!(
            "Invalid startup URL '{}': cannot start with '-'",
            trimmed
        )));
    }
    let lower = trimmed.to_ascii_lowercase();
    let has_valid_scheme = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .or_else(|| lower.strip_prefix("about:"))
        .is_some_and(|rest| !rest.is_empty());
    if !has_valid_scheme {
        return Err(ApiError::BadRequest(format!(
            "Invalid startup URL '{}': expected http://, https://, or about: scheme",
            trimmed
        )));
    }
    Ok(Some(trimmed.to_string()))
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
    ) = match profile_opt {
        Some(p) => (
            p.workspace_id,
            p.user_agent,
            p.timezone,
            p.proxy,
            p.proxy_id,
            p.extensions,
            p.fingerprint_config,
            p.startup_flags,
            p.startup_urls,
            p.runtime_version,
        ),
        None => (
            String::new(),
            None,
            None,
            None,
            None,
            None,
            FingerprintConfig::default(),
            Vec::new(),
            Vec::new(),
            None,
        ),
    };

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

    if app_settings.network.proxy_fail_closed && db_proxy_id.is_some() && !has_proxy {
        return Err(ApiError::Conflict(
            "Assigned proxy pool has no available proxy and network.proxyFailClosed is enabled."
                .to_string(),
        ));
    }

    // Reserve capacity slot & enforce CPU/RAM crash guards before spawning Chromium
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

    if let Some(ref tz) = db_timezone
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

    let effective_runtime_version = db_runtime_version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| app_settings.engine.runtime_version.clone());

    push_antidetect_args_for_driver(
        &mut custom_args,
        &db_fp,
        has_proxy,
        use_grid,
        effective_runtime_version.as_deref(),
    );

    let mut grid_slot_guard = None;
    let grid_bounds = if use_grid {
        let (guard, slot_idx) =
            crate::core::browser::admission::reserve_grid_slot(&browser_id, &app_settings.grid)
                .await;
        grid_slot_guard = Some(guard);
        Some(crate::core::browser::admission::apply_grid_launch_args(
            &mut custom_args,
            &app_settings.grid,
            slot_idx,
        ))
    } else {
        None
    };

    if let Some(ref vp) = req.viewport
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

    for url in validated_startup_urls.unwrap_or(db_urls) {
        let clean = url.trim();
        if !clean.is_empty() && !custom_args.iter().any(|a| a == clean) {
            custom_args.push(clean.to_string());
        }
    }

    if let Some(ref start_url) = validated_start_url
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
    });

    let ws_url = manager
        .launch()
        .await
        .map_err(|e| ApiError::Internal(format!("Failed to launch browser: {}", e)))?;
    if let Some(ref mut guard) = grid_slot_guard {
        guard.disarm();
    }
    drop(launch_slot);

    if let Some((gx, gy, gw, gh)) = grid_bounds
        && app_settings.grid.behavior.enforce_cdp_bounds
        && !ws_url.starts_with("zero-port")
    {
        if let Ok(conn) = browser::CdpConnection::connect(&ws_url).await {
            if let Err(err) = conn.set_browser_window_bounds(gx, gy, gw, gh).await {
                tracing::debug!(
                    "[Grid] CDP set_browser_window_bounds failed for {}: {}",
                    browser_id,
                    err
                );
            }
        }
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
    stop_browser_session(&state, &browser_id, query.force.unwrap_or(false))
        .await
        .map(Json)
}

pub(crate) async fn stop_browser_session(
    state: &crate::AppState,
    browser_id: &str,
    is_force: bool,
) -> Result<StopBrowserResponse, ApiError> {
    if !is_valid_id(browser_id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }
    let browser_id = browser_id.to_string();

    let pid = { browser_registry().read().await.get(&browser_id).copied() };

    let browsers_base_path = get_browsers_base_path(&state.config.data_dir).await;
    let target_dir = std::path::Path::new(&state.config.data_dir)
        .join(&browsers_base_path)
        .join(&browser_id);

    let (auto_clear_cache, graceful_timeout_ms) = state
        .db
        .read(|db| {
            let lifecycle = db.settings().get_settings().unwrap_or_default().lifecycle;
            Ok((
                lifecycle.auto_clear_cache_on_stop,
                u64::from(lifecycle.graceful_shutdown_timeout_secs.clamp(1, 30)) * 1000,
            ))
        })
        .await
        .unwrap_or((true, 5000));

    if is_force {
        crate::core::browser::manager::kill_browser_processes(&browser_id, pid).await;
        crate::core::browser::manager::sanitize_browser_profile(&target_dir, true).await;
    } else {
        browser::graceful_stop_browser_with_timeout(&browser_id, pid, graceful_timeout_ms).await;
        crate::core::browser::manager::sanitize_browser_profile(&target_dir, !auto_clear_cache)
            .await;
    }

    {
        browser_registry().write().await.remove(&browser_id);
        crate::core::browser::manager::browser_sessions()
            .write()
            .await
            .remove(&browser_id);
        connected_browsers().write().await.remove(&browser_id);
        crate::core::browser::admission::release_grid_slot(&browser_id).await;
    }

    let bid_for_stop_log = browser_id.clone();
    let stop_detail = if is_force {
        "Force stopped"
    } else {
        "Closed cleanly"
    };
    let _ = state
        .db
        .write(move |db| {
            let _ = db.browsers().append_browser_activity(
                &bid_for_stop_log,
                "session_stop",
                Some("Session stopped"),
                None,
                Some(stop_detail),
                None,
            );
            Ok(())
        })
        .await;

    let _ = state
        .tx
        .send(json!({ "type": "browser_stopped", "id": browser_id }).to_string());

    if !is_force && let Err(e) = zip_browser_folder(&browser_id, &state.config.data_dir).await {
        tracing::warn!("Browser folder zip skipped or error: {}", e);
    }

    let msg = if is_force {
        "Browser session forcefully terminated"
    } else {
        "Browser session closed and profile sanitized"
    };

    Ok(StopBrowserResponse {
        status: "success".to_string(),
        message: msg.to_string(),
    })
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

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
