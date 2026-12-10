use crate::AppState;
use crate::api::handlers::browsers::{
    BrowserResponse, StartBrowserSessionRequest, build_browser_response, emit_browser_event,
    launch_browser_session, stop_browser_session,
};
use crate::core::browser::archive::get_browsers_base_path;
use crate::core::browser::profile_config::is_valid_id;
use crate::core::error::ApiError;
use axum::extract::{Json, Path, Query, State};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use utoipa::{IntoParams, ToSchema};

async fn resolve_profile_sandbox_dir(state: &AppState, browser_id: &str) -> PathBuf {
    let base_rel = get_browsers_base_path(&state.config.data_dir).await;
    let ssot_dir = browser::BrowserProfile::default_profiles_dir().join(browser_id);
    if ssot_dir.exists() {
        return ssot_dir;
    }
    PathBuf::from(&state.config.data_dir)
        .join(base_rel)
        .join(browser_id)
}

fn resolve_cookie_runtime_version(
    profile_runtime_version: Option<String>,
    settings_runtime_version: Option<String>,
) -> Option<String> {
    profile_runtime_version.or(settings_runtime_version)
}

async fn prepare_cookie_profile_archive(id: &str, data_dir: &str) -> Result<bool, ApiError> {
    let base_rel = get_browsers_base_path(data_dir).await;
    let archive_dir = PathBuf::from(data_dir).join(&base_rel);
    let archive_profile_dir = archive_dir.join(id);
    let zip_path = archive_dir.join(format!("{}.zip", id));
    if zip_path.exists() && !archive_profile_dir.exists() {
        crate::core::browser::archive::unzip_browser_folder(id, data_dir)
            .await
            .map_err(|e| ApiError::Internal(format!("Failed to unzip browser profile: {}", e)))?;
        return Ok(true);
    }
    Ok(false)
}

async fn with_cdp_cookie_ws<F, Fut, T>(
    state: &AppState,
    id: &str,
    profile_runtime_version: Option<String>,
    op: F,
) -> Result<T, ApiError>
where
    F: FnOnce(String) -> Fut,
    Fut: std::future::Future<Output = Result<T, ApiError>>,
{
    let live_ws = {
        let sessions = crate::core::browser::manager::browser_sessions()
            .read()
            .await;
        sessions
            .get(id)
            .map(|s| s.ws_url.clone())
            .filter(|ws| ws.starts_with("ws://") || ws.starts_with("wss://"))
    };

    if let Some(ws) = live_ws {
        return op(ws).await;
    }

    let _lock = crate::core::browser::worker_coordinator::get_browser_launcher_lock(id).await;
    let _guard = _lock.lock().await;
    let rezip_after = prepare_cookie_profile_archive(id, &state.config.data_dir).await?;

    let sandbox_dir = resolve_profile_sandbox_dir(state, id).await;
    let _ = tokio::fs::create_dir_all(&sandbox_dir).await;
    crate::core::browser::manager::sanitize_browser_profile(&sandbox_dir, false).await;

    let settings_runtime_version = state
        .db
        .read(|db| {
            Ok(db
                .settings()
                .get_settings()
                .ok()
                .and_then(|s| s.engine.runtime_version))
        })
        .await
        .ok()
        .flatten();
    let runtime_version =
        resolve_cookie_runtime_version(profile_runtime_version, settings_runtime_version);
    let exe = browser::resolve_runtime_executable_path(runtime_version.as_deref())
        .await
        .map_err(|e| {
            ApiError::Internal(format!(
                "Browser driver is not available: {}. Run 'opn browser install' to install it.",
                e
            ))
        })?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    let port = listener
        .local_addr()
        .map_err(|e| ApiError::Internal(e.to_string()))?
        .port();
    drop(listener);

    let mut launcher = browser::BrowserLauncher::new(browser::BrowserLauncherOptions {
        executable_path: exe,
        user_data_dir: sandbox_dir.to_string_lossy().to_string(),
        debugging_port: port,
        extension_paths: Vec::new(),
        custom_args: vec![
            "--headless=new".to_string(),
            "--no-default-browser-check".to_string(),
        ],
        ..Default::default()
    });

    let ws_url = launcher
        .launch()
        .await
        .map_err(|e| ApiError::Internal(format!("Ephemeral headless CDP launch failed: {}", e)))?;

    let result = op(ws_url).await;
    let _ = launcher.close_gracefully(3000).await;
    crate::core::browser::manager::sanitize_browser_profile(&sandbox_dir, false).await;
    if rezip_after
        && let Err(err) =
            crate::core::browser::archive::zip_browser_folder(id, &state.config.data_dir).await
    {
        tracing::warn!(
            browser_id = %id,
            error = %err,
            "Failed to re-zip browser profile after CDP cookie operation"
        );
    }
    result
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BrowserPresetItem {
    pub id: String,
    pub label: String,
    pub os_platform: String,
    pub os_version: String,
    pub browser_brand: String,
    pub hardware_concurrency: u32,
    pub device_memory_gb: u32,
    pub screen_width: u32,
    pub screen_height: u32,
    pub device_pixel_ratio: f32,
    pub user_agent: String,
    pub sec_ch_ua: String,
    pub sec_ch_ua_platform: String,
    pub sec_ch_ua_mobile: bool,
}

#[utoipa::path(
    tag = "Browsers",
    get,
    path = "/api/v1/browsers/presets",
    operation_id = "list_browser_presets",
    summary = "List coherent antidetect hardware/OS presets",
    responses((status = 200, description = "Preset catalog", body = Vec<BrowserPresetItem>))
)]
pub async fn list_browser_presets() -> Json<Vec<BrowserPresetItem>> {
    let list = browser::BrowserPreset::catalog()
        .into_iter()
        .map(|s| BrowserPresetItem {
            id: s.id.to_string(),
            label: s.label.to_string(),
            os_platform: s.os_platform.to_string(),
            os_version: s.os_version.to_string(),
            browser_brand: s.browser_brand.to_string(),
            hardware_concurrency: s.hardware_concurrency,
            device_memory_gb: s.device_memory_gb,
            screen_width: s.screen_width,
            screen_height: s.screen_height,
            device_pixel_ratio: s.device_pixel_ratio,
            user_agent: s.user_agent.to_string(),
            sec_ch_ua: s.sec_ch_ua.to_string(),
            sec_ch_ua_platform: s.sec_ch_ua_platform.to_string(),
            sec_ch_ua_mobile: s.sec_ch_ua_mobile,
        })
        .collect();
    Json(list)
}

#[derive(Deserialize, IntoParams, Default)]
#[serde(rename_all = "camelCase")]
pub struct ListTrashQuery {
    pub workspace_id: Option<String>,
    pub scope: Option<String>,
}

#[utoipa::path(
    tag = "Browsers",
    get,
    path = "/api/v1/browsers/trash",
    operation_id = "list_trashed_browsers",
    summary = "List soft-deleted browser profiles in Trash",
    params(ListTrashQuery),
    responses((status = 200, description = "Trashed profiles", body = Vec<BrowserResponse>))
)]
pub async fn list_trashed_browsers(
    State(state): State<AppState>,
    Query(query): Query<ListTrashQuery>,
) -> Result<Json<Vec<BrowserResponse>>, ApiError> {
    let ws_owned = if query.scope.as_deref() == Some("all") {
        None
    } else {
        query
            .workspace_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let (items, settings) = state
        .db
        .read(move |db| {
            let rows = db
                .browsers()
                .list_trashed_browsers(ws_owned.as_deref())
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            let settings = db.settings().get_settings().unwrap_or_default();
            Ok((rows, settings))
        })
        .await?;
    Ok(Json(
        items
            .into_iter()
            .map(|p| {
                build_browser_response(p, &settings, false, None, None, &state.config.data_dir)
            })
            .collect(),
    ))
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/restore",
    operation_id = "restore_browser",
    summary = "Restore a soft-deleted browser profile from Trash",
    params(("id" = String, Path, description = "Browser profile ID")),
    responses(
        (status = 200, description = "Restored profile", body = BrowserResponse),
        (status = 404, description = "Not found in Trash", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn restore_browser(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<BrowserResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }
    let id_clone = id.clone();
    let (restored, settings) = state
        .db
        .write(move |db| {
            let affected = db
                .browsers()
                .restore_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            if affected == 0 {
                return Err(ApiError::NotFound(format!(
                    "Browser '{}' not found in Trash",
                    id_clone
                )));
            }
            let rec = db
                .browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Browser '{}' missing", id_clone)))?;
            let settings = db.settings().get_settings().unwrap_or_default();
            Ok((rec, settings))
        })
        .await?;
    emit_browser_event(&state, "restore", &id, &restored.workspace_id, None);
    Ok(Json(build_browser_response(
        restored,
        &settings,
        false,
        None,
        None,
        &state.config.data_dir,
    )))
}

#[derive(Deserialize, IntoParams, Default)]
pub struct ExportCookiesQuery {
    /// Cookie export format ('json' | 'netscape')
    pub format: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExportCookiesResponse {
    pub browser_id: String,
    pub format: String,
    pub count: usize,
    pub content: String,
    pub cookies: Vec<browser::PortableCookie>,
}

#[utoipa::path(
    tag = "Browsers",
    get,
    path = "/api/v1/browsers/{id}/cookies",
    operation_id = "export_browser_cookies",
    summary = "Export profile cookies via CDP or ephemeral headless bootstrap",
    params(
        ("id" = String, Path, description = "Browser profile ID"),
        ExportCookiesQuery
    ),
    responses((status = 200, description = "Exported cookies", body = ExportCookiesResponse))
)]
pub async fn export_browser_cookies(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ExportCookiesQuery>,
) -> Result<Json<ExportCookiesResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }
    let fmt = browser::CookieFormat::parse_str(query.format.as_deref().unwrap_or("json"))
        .map_err(|e| ApiError::BadRequest(e.to_string()))?;
    let id_clone = id.clone();
    let profile_runtime_version = state
        .db
        .read(move |db| {
            let profile = db
                .browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Browser '{}' not found", id_clone)))?;
            Ok(profile.runtime_version)
        })
        .await?;

    let cookies = with_cdp_cookie_ws(&state, &id, profile_runtime_version, |ws_url| async move {
        browser::export_cookies_via_cdp(&ws_url)
            .await
            .map_err(|e| ApiError::Internal(format!("CDP cookie export failed: {}", e)))
    })
    .await?;

    let content =
        browser::format_cookies(&cookies, fmt).map_err(|e| ApiError::Internal(e.to_string()))?;
    Ok(Json(ExportCookiesResponse {
        browser_id: id,
        format: if fmt == browser::CookieFormat::Netscape {
            "netscape".to_string()
        } else {
            "json".to_string()
        },
        count: cookies.len(),
        content,
        cookies,
    }))
}

#[derive(Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportCookiesRequest {
    pub format: Option<String>,
    pub content: Option<String>,
    pub cookies: Option<Vec<browser::PortableCookie>>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportCookiesResponse {
    pub success: bool,
    pub browser_id: String,
    pub imported: usize,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/cookies/import",
    operation_id = "import_browser_cookies",
    summary = "Import JSON or Netscape cookies into a browser profile",
    params(("id" = String, Path, description = "Browser profile ID")),
    request_body = ImportCookiesRequest,
    responses((status = 200, description = "Cookies imported", body = ImportCookiesResponse))
)]
pub async fn import_browser_cookies(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<ImportCookiesRequest>,
) -> Result<Json<ImportCookiesResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }
    let parsed = if let Some(list) = req.cookies {
        list
    } else if let Some(ref raw) = req.content {
        let fmt = browser::CookieFormat::parse_str(req.format.as_deref().unwrap_or("json"))
            .map_err(|e| ApiError::BadRequest(e.to_string()))?;
        browser::parse_cookies(raw, fmt).map_err(|e| ApiError::BadRequest(e.to_string()))?
    } else {
        return Err(ApiError::BadRequest(
            "Either 'cookies' array or 'content' string is required".to_string(),
        ));
    };

    let id_clone = id.clone();
    let profile_runtime_version = state
        .db
        .read(move |db| {
            let profile = db
                .browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Browser '{}' not found", id_clone)))?;
            Ok(profile.runtime_version)
        })
        .await?;

    let imported = with_cdp_cookie_ws(
        &state,
        &id,
        profile_runtime_version,
        move |ws_url| async move {
            browser::import_cookies_via_cdp(&ws_url, &parsed)
                .await
                .map_err(|e| ApiError::Internal(format!("CDP cookie import failed: {}", e)))
        },
    )
    .await?;

    Ok(Json(ImportCookiesResponse {
        success: true,
        browser_id: id,
        imported,
    }))
}

#[derive(Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct InspectBrowserRequest {
    /// Execution mode: 'offline_cdp' (default). Kept optional for forward compatibility.
    pub mode: Option<String>,
}

#[derive(Serialize, Deserialize, ToSchema, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StealthAuditCheckDto {
    pub id: String,
    pub category: String,
    pub label: String,
    /// Check outcome: 'pass' | 'warn' | 'fail'
    pub status: String,
    pub actual: String,
    pub expected: Option<String>,
    pub detail: Option<String>,
}

#[derive(Serialize, ToSchema, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct StealthAuditResponse {
    pub browser_id: String,
    pub profile_name: String,
    /// 'attached_live' | 'ephemeral_headless'
    pub mode: String,
    pub score: u8,
    pub passed: usize,
    pub warnings: usize,
    pub failed: usize,
    pub botd_detected: bool,
    pub botd_kind: Option<String>,
    pub checks: Vec<StealthAuditCheckDto>,
    pub summary: serde_json::Value,
}

fn build_expected_stealth_payload(
    fingerprint_config: &crate::infrastructure::db::FingerprintConfig,
    timezone: Option<&str>,
    has_proxy: bool,
) -> serde_json::Value {
    let mut obj = serde_json::to_value(fingerprint_config).unwrap_or_else(|_| serde_json::json!({}));
    if has_proxy
        && let Some(map) = obj.as_object_mut()
        && let Some(tz) = timezone.map(str::trim).filter(|s| !s.is_empty())
    {
        map.insert(
            "timezone".to_string(),
            serde_json::Value::String(tz.to_string()),
        );
    }
    obj
}

async fn discover_page_ws_with_retry(debugging_port: u16) -> Result<String, String> {
    let mut last_err = "No active page target discovered".to_string();
    for attempt in 0..12 {
        match browser::CdpConnection::discover_page_target(debugging_port).await {
            Ok(target) => {
                if let Some(ws) = target.ws_debugger_url {
                    return Ok(ws);
                }
            }
            Err(err) => {
                last_err = err;
            }
        }
        if attempt < 11 {
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        }
    }
    Err(last_err)
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/inspect",
    operation_id = "inspect_browser_stealth",
    summary = "Run 100% offline CDP stealth and fingerprint consistency audit on a profile",
    params(("id" = String, Path, description = "Browser profile ID")),
    request_body = InspectBrowserRequest,
    responses((status = 200, description = "Offline CDP stealth audit completed", body = StealthAuditResponse))
)]
pub async fn inspect_browser_stealth(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(_req): Json<InspectBrowserRequest>,
) -> Result<Json<StealthAuditResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    let id_for_read = id.clone();
    let profile = state
        .db
        .read(move |db| {
            db.browsers()
                .get_browser(&id_for_read)
                .map_err(ApiError::from)
        })
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Browser profile '{}' not found", id)))?;

    let has_proxy = profile
        .proxy
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
        || profile
            .proxy_id
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
    let expected = build_expected_stealth_payload(
        &profile.fingerprint_config,
        profile.timezone.as_deref(),
        has_proxy,
    );

    let live_port = {
        let sessions = crate::core::browser::manager::browser_sessions()
            .read()
            .await;
        sessions
            .get(&id)
            .map(|s| s.debugging_port)
            .filter(|port| *port > 0)
    };
    let was_running = live_port.is_some();

    let port = if let Some(running_port) = live_port {
        running_port
    } else {
        let sess = launch_browser_session(
            &state,
            &id,
            StartBrowserSessionRequest {
                headless: Some(true),
                start_url: Some("about:blank".to_string()),
                startup_urls: Some(Vec::new()),
                ..Default::default()
            },
        )
        .await?;
        sess.debugging_port.ok_or_else(|| {
            ApiError::ExecutionFailed("Launched session has no debugging port".to_string())
        })?
    };

    let audit_result = async {
        let ws_url = discover_page_ws_with_retry(port)
            .await
            .map_err(|e| ApiError::ExecutionFailed(format!("CDP target discovery failed: {}", e)))?;
        let conn = browser::CdpConnection::connect(&ws_url)
            .await
            .map_err(|e| ApiError::ExecutionFailed(format!("CDP connect failed: {}", e)))?;
        let audit = browser::run_offline_stealth_audit(&conn, &expected)
            .await
            .map_err(ApiError::ExecutionFailed)?;
        conn.close();
        drop(conn);
        Ok::<browser::RawStealthAuditOutput, ApiError>(audit)
    }
    .await;

    if !was_running {
        let _ = stop_browser_session(&state, &id, false).await;
    }

    let audit = audit_result?;
    let detail_text = format!(
        "Score {}% ({} pass, {} warn, {} fail)",
        audit.score, audit.passed, audit.warnings, audit.failed
    );
    let bid_for_log = id.clone();
    let _ = state
        .db
        .write(move |db| {
            let _ = db.browsers().append_browser_activity(
                &bid_for_log,
                "stealth_check",
                Some("Offline CDP Stealth Audit"),
                Some("cdp://offline-stealth-audit"),
                Some(&detail_text),
                None,
            );
            Ok(())
        })
        .await;

    Ok(Json(StealthAuditResponse {
        browser_id: id,
        profile_name: profile.name,
        mode: if was_running {
            "attached_live".to_string()
        } else {
            "ephemeral_headless".to_string()
        },
        score: audit.score,
        passed: audit.passed,
        warnings: audit.warnings,
        failed: audit.failed,
        botd_detected: audit.botd_detected,
        botd_kind: audit.botd_kind,
        checks: audit
            .checks
            .into_iter()
            .map(|c| StealthAuditCheckDto {
                id: c.id,
                category: c.category,
                label: c.label,
                status: c.status,
                actual: c.actual,
                expected: c.expected,
                detail: c.detail,
            })
            .collect(),
        summary: audit.summary,
    }))
}

use base64::Engine as _;

#[derive(Deserialize, IntoParams, Default)]
#[serde(rename_all = "camelCase")]
pub struct ExportBundleQuery {
    /// Include unsealed proxy credentials in bundle manifest (default false)
    pub include_proxy: Option<bool>,
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExportBundleResponse {
    pub filename: String,
    pub sha256: String,
    pub size_bytes: usize,
    pub cookie_count: usize,
    pub storage_included: bool,
    pub zip_base64: String,
}

#[derive(Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct ImportBundleRequest {
    pub zip_base64: String,
    pub workspace_id: Option<String>,
    pub name: Option<String>,
    pub include_proxy: Option<bool>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportBundleResponse {
    pub success: bool,
    pub browser: BrowserResponse,
    pub imported_cookies: usize,
    pub warnings: Vec<String>,
}

#[utoipa::path(
    tag = "Browsers",
    get,
    path = "/api/v1/browsers/{id}/export-zip",
    operation_id = "export_browser_bundle",
    summary = "Export portable profile bundle (.zip) with manifest, storage, and CDP plaintext cookies",
    params(
        ("id" = String, Path, description = "Browser profile ID"),
        ExportBundleQuery
    ),
    responses((status = 200, description = "Portable profile ZIP encoded in response", body = ExportBundleResponse))
)]
pub async fn export_browser_bundle(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<ExportBundleQuery>,
) -> Result<Json<ExportBundleResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }
    let id_clone = id.clone();
    let profile = state
        .db
        .read(move |db| {
            db.browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Browser '{}' not found", id_clone)))
        })
        .await?;

    let is_running = {
        let reg = crate::core::browser::manager::browser_registry()
            .read()
            .await;
        let conn = browser::connected_browsers().read().await;
        reg.contains_key(&id) || conn.contains(&id)
    };
    let (_, _, has_cookies_db) =
        crate::core::browser::archive::inspect_profile_storage(&id, &state.config.data_dir);

    let cookies = if is_running || has_cookies_db {
        match with_cdp_cookie_ws(
            &state,
            &id,
            profile.runtime_version.clone(),
            |ws_url| async move {
                browser::export_cookies_via_cdp(&ws_url)
                    .await
                    .map_err(|e| ApiError::Internal(format!("CDP cookie export failed: {e}")))
            },
        )
        .await
        {
            Ok(list) => list,
            Err(err) => {
                tracing::warn!(browser_id = %id, error = %err, "Portable cookie extraction skipped; packing profile directory only");
                Vec::new()
            }
        }
    } else {
        Vec::new()
    };

    let rezip_after = if !is_running {
        prepare_cookie_profile_archive(&id, &state.config.data_dir).await?
    } else {
        false
    };
    let profile_dir =
        crate::core::browser::portable_bundle::resolve_profile_dir_sync(&id, &state.config.data_dir);

    let data_dir = state.config.data_dir.clone();
    let include_proxy = query.include_proxy.unwrap_or(false);
    let packed = tokio::task::spawn_blocking(move || {
        crate::core::browser::portable_bundle::pack_portable_bundle(
            &profile,
            &data_dir,
            profile_dir.as_deref(),
            &cookies,
            include_proxy,
        )
    })
    .await
    .map_err(|e| ApiError::Internal(format!("Bundle pack task failed: {e}")))??;

    if rezip_after
        && let Err(err) =
            crate::core::browser::archive::zip_browser_folder(&id, &state.config.data_dir).await
    {
        tracing::warn!(browser_id = %id, error = %err, "Failed to re-zip profile after export");
    }

    let size_bytes = packed.zip_bytes.len();
    let zip_base64 = base64::engine::general_purpose::STANDARD.encode(&packed.zip_bytes);

    Ok(Json(ExportBundleResponse {
        filename: packed.filename,
        sha256: packed.sha256,
        size_bytes,
        cookie_count: packed.cookie_count,
        storage_included: packed.storage_included,
        zip_base64,
    }))
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/import-zip",
    operation_id = "import_browser_bundle",
    summary = "Import a portable profile ZIP and re-encrypt cookies via local Chromium CDP",
    request_body = ImportBundleRequest,
    responses((status = 200, description = "Imported portable browser profile", body = ImportBundleResponse))
)]
pub async fn import_browser_bundle(
    State(state): State<AppState>,
    Json(req): Json<ImportBundleRequest>,
) -> Result<Json<ImportBundleResponse>, ApiError> {
    let zip_bytes = base64::engine::general_purpose::STANDARD
        .decode(req.zip_base64.trim())
        .map_err(|e| ApiError::BadRequest(format!("Invalid base64 zip payload: {e}")))?;
    let requested_ws =
        crate::core::browser::profile_config::validate_optional_workspace_id(req.workspace_id.as_deref())?;
    let name_override = req
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(crate::core::browser::profile_config::validate_name)
        .transpose()?;

    let new_id = format!("prf_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    let base_rel = get_browsers_base_path(&state.config.data_dir).await;
    let target_dir = PathBuf::from(&state.config.data_dir)
        .join(&base_rel)
        .join(&new_id);

    let target_dir_clone = target_dir.clone();
    let unpacked = tokio::task::spawn_blocking(move || {
        crate::core::browser::portable_bundle::unpack_portable_bundle(&zip_bytes, &target_dir_clone)
    })
    .await
    .map_err(|e| ApiError::Internal(format!("Bundle unpack task failed: {e}")))??;

    let mut warnings = unpacked.warnings;
    let include_proxy = req.include_proxy.unwrap_or(true);
    let raw_proxy = if include_proxy {
        unpacked.manifest.profile.proxy.clone()
    } else {
        None
    };
    let sealed_proxy = match raw_proxy {
        Some(raw) => crate::core::browser::profile_config::validate_proxy_uri(Some(&raw))?
            .map(|valid| {
                crate::core::secrets::SecretStore::for_data_dir(&state.config.data_dir)
                    .seal_proxy_uri(&valid)
            })
            .transpose()
            .map_err(|e| ApiError::Internal(format!("Failed sealing imported proxy: {e}")))?,
        None => None,
    };

    let final_name = name_override.unwrap_or(unpacked.manifest.profile.name.clone());
    let runtime_version = unpacked.manifest.profile.runtime_version.clone();
    let id_for_db = new_id.clone();

    let (created_row, settings, ws_id) = state
        .db
        .write(move |db| {
            let ws_id = crate::core::browser::profile_config::resolve_workspace_id_in_db(
                db,
                requested_ws.as_deref(),
            )?;
            db.browsers()
                .create_browser_record(&crate::infrastructure::db::CreateBrowserRecord {
                    id: &id_for_db,
                    workspace_id: &ws_id,
                    name: &final_name,
                    group_name: unpacked.manifest.profile.group_name.as_deref(),
                    tags: Some(&unpacked.manifest.profile.tags),
                    user_agent: unpacked.manifest.profile.user_agent.as_deref(),
                    timezone: unpacked.manifest.profile.timezone.as_deref(),
                    proxy: sealed_proxy.as_deref(),
                    proxy_id: None,
                    extensions: Some(&unpacked.manifest.profile.extensions),
                    fingerprint_config: Some(&unpacked.manifest.profile.fingerprint_config),
                    startup_flags: Some(&unpacked.manifest.profile.startup_flags),
                    startup_urls: Some(&unpacked.manifest.profile.startup_urls),
                    runtime_version: runtime_version.as_deref(),
                })
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            let row = db
                .browsers()
                .get_browser(&id_for_db)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::DatabaseError("Imported browser row missing".to_string()))?;
            let settings = db.settings().get_settings().unwrap_or_default();
            Ok((row, settings, ws_id))
        })
        .await?;

    let mut imported_cookies = 0usize;
    if !unpacked.cookies.is_empty() {
        let cookies_to_inject = unpacked.cookies;
        match with_cdp_cookie_ws(
            &state,
            &new_id,
            created_row.runtime_version.clone(),
            move |ws_url| async move {
                browser::import_cookies_via_cdp(&ws_url, &cookies_to_inject)
                    .await
                    .map_err(|e| ApiError::Internal(format!("CDP cookie import failed: {e}")))
            },
        )
        .await
        {
            Ok(count) => imported_cookies = count,
            Err(err) => warnings.push(format!(
                "Profile imported, but cookie re-encryption deferred: {err}"
            )),
        }
    }

    if unpacked.storage_restored || imported_cookies > 0 {
        let _ = crate::core::browser::archive::zip_browser_folder(&new_id, &state.config.data_dir)
            .await;
    }

    emit_browser_event(&state, "create", &new_id, &ws_id, None);
    let response = build_browser_response(
        created_row,
        &settings,
        false,
        None,
        None,
        &state.config.data_dir,
    );

    Ok(Json(ImportBundleResponse {
        success: true,
        browser: response,
        imported_cookies,
        warnings,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_cookie_runtime_version_prefers_profile() {
        assert_eq!(
            resolve_cookie_runtime_version(
                Some("142.0.7444.175".to_string()),
                Some("148.0.7778.215".to_string())
            )
            .as_deref(),
            Some("142.0.7444.175")
        );
        assert_eq!(
            resolve_cookie_runtime_version(None, Some("148.0.7778.215".to_string())).as_deref(),
            Some("148.0.7778.215")
        );
    }

    #[tokio::test]
    async fn prepare_cookie_profile_archive_roundtrips_zipped_profile() {
        let dir = std::env::temp_dir().join(format!(
            "operon_cookie_zip_test_{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let data_dir = dir.to_string_lossy().to_string();
        let profile_id = "prf_zip_cookie_test";
        let profile_dir = dir.join("browsers").join(profile_id);
        let cookies_dir = profile_dir.join("Default");
        std::fs::create_dir_all(&cookies_dir).unwrap();
        std::fs::write(cookies_dir.join("Cookies"), b"sqlite-cookie-data").unwrap();

        crate::core::browser::archive::zip_browser_folder(profile_id, &data_dir)
            .await
            .unwrap();
        assert!(!profile_dir.exists());
        assert!(
            dir.join("browsers")
                .join(format!("{}.zip", profile_id))
                .exists()
        );

        let rezip_after = prepare_cookie_profile_archive(profile_id, &data_dir)
            .await
            .unwrap();
        assert!(rezip_after);
        assert_eq!(
            std::fs::read(cookies_dir.join("Cookies")).unwrap(),
            b"sqlite-cookie-data"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn builds_expected_stealth_payload_with_timezone() {
        let mut fp = crate::infrastructure::db::FingerprintConfig::default();
        fp.os_platform = Some("linux".to_string());
        fp.hardware_concurrency = Some(8);
        let payload = build_expected_stealth_payload(&fp, Some("Asia/Ho_Chi_Minh"), true);
        assert_eq!(
            payload.get("osPlatform").and_then(|v| v.as_str()),
            Some("linux")
        );
        assert_eq!(
            payload.get("hardwareConcurrency").and_then(|v| v.as_u64()),
            Some(8)
        );
        assert_eq!(
            payload.get("timezone").and_then(|v| v.as_str()),
            Some("Asia/Ho_Chi_Minh")
        );

        let direct_payload = build_expected_stealth_payload(&fp, Some("Asia/Ho_Chi_Minh"), false);
        assert!(direct_payload.get("timezone").is_none());

        let no_tz = build_expected_stealth_payload(&fp, Some("   "), true);
        assert!(no_tz.get("timezone").is_none());
    }

    #[tokio::test]
    async fn export_and_import_browser_bundle_roundtrips_db_and_storage() {
        let dir = std::env::temp_dir().join(format!(
            "operon_bundle_api_{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let data_dir = dir.to_string_lossy().to_string();
        let mut config = crate::config::AppConfig::load();
        config.data_dir = data_dir.clone();
        let db = crate::infrastructure::db::OperonDbPool::new_in_memory().unwrap();
        let ws_id = db
            .read(|conn| Ok(conn.workspaces().get_active_workspace_id().unwrap()))
            .await
            .unwrap();
        let profile_id = "prf_api_bundle_src";
        let fp = crate::infrastructure::db::FingerprintConfig {
            seed: Some(4_445_556),
            os_platform: Some("windows".to_string()),
            brand: Some("Chrome".to_string()),
            ..Default::default()
        };
        db.write({
            let ws_id = ws_id.clone();
            move |conn| {
                conn.browsers()
                    .create_browser_record(&crate::infrastructure::db::CreateBrowserRecord {
                        id: profile_id,
                        workspace_id: &ws_id,
                        name: "Hồ sơ 0a36-1",
                        group_name: Some("fb"),
                        tags: Some(&["logged-in".to_string()]),
                        fingerprint_config: Some(&fp),
                        ..Default::default()
                    })
                    .unwrap();
                Ok(())
            }
        })
        .await
        .unwrap();

        let local_storage = dir
            .join("browsers")
            .join(profile_id)
            .join("Default")
            .join("Local Storage");
        std::fs::create_dir_all(&local_storage).unwrap();
        std::fs::write(local_storage.join("LOCK"), b"").unwrap();
        std::fs::write(local_storage.join("000001.log"), b"fb-token").unwrap();

        let (tx, _) = tokio::sync::broadcast::channel(16);
        let state = AppState {
            db,
            config: std::sync::Arc::new(config),
            tx,
            daemon_token: None,
        };

        let exported = export_browser_bundle(
            State(state.clone()),
            Path(profile_id.to_string()),
            Query(ExportBundleQuery {
                include_proxy: Some(false),
            }),
        )
        .await
        .unwrap();
        assert!(exported.0.storage_included);
        assert!(exported.0.filename.ends_with(".zip"));

        let imported = import_browser_bundle(
            State(state),
            Json(ImportBundleRequest {
                zip_base64: exported.0.zip_base64,
                workspace_id: Some(ws_id),
                name: Some("Imported Copy".to_string()),
                include_proxy: Some(false),
            }),
        )
        .await
        .unwrap();
        assert!(imported.0.success);
        assert_eq!(imported.0.browser.name, "Imported Copy");
        assert_ne!(imported.0.browser.id, profile_id);
        assert_eq!(imported.0.browser.fingerprint_config.seed, Some(4_445_556));
        assert_eq!(imported.0.browser.storage_mode.as_deref(), Some("zip"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
