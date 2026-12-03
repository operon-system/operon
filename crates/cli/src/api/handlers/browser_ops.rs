use crate::AppState;
use crate::api::handlers::browsers::{
    BrowserResponse, StartBrowserSessionRequest, StartBrowserSessionResponse,
    build_browser_response, emit_browser_event, is_browser_running, launch_browser_session,
};
use crate::core::browser::archive::get_browsers_base_path;
use crate::core::browser::profile_config::is_valid_id;
use crate::core::error::ApiError;
use crate::infrastructure::cloud::browser_sync::{
    download_snapshot_archive, force_unlock_remote_browser, release_remote_browser_lock,
    resolve_cloud_storage_key, upload_snapshot_archive,
};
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

async fn with_cdp_cookie_ws<F, Fut, T>(state: &AppState, id: &str, op: F) -> Result<T, ApiError>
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
    let sandbox_dir = resolve_profile_sandbox_dir(state, id).await;
    let _ = tokio::fs::create_dir_all(&sandbox_dir).await;
    crate::core::browser::manager::sanitize_browser_profile(&sandbox_dir, false).await;

    let exe = browser::resolve_executable_path("chromium")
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
    });

    let ws_url = launcher
        .launch()
        .await
        .map_err(|e| ApiError::Internal(format!("Ephemeral headless CDP launch failed: {}", e)))?;

    let result = op(ws_url).await;
    let _ = launcher.close().await;
    crate::core::browser::manager::sanitize_browser_profile(&sandbox_dir, false).await;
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
            .map(|p| build_browser_response(p, &settings, false, None, None))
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
        restored, &settings, false, None, None,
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
    state
        .db
        .read(move |db| {
            if db
                .browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .is_none()
            {
                return Err(ApiError::NotFound(format!(
                    "Browser '{}' not found",
                    id_clone
                )));
            }
            Ok(())
        })
        .await?;

    let cookies = with_cdp_cookie_ws(&state, &id, |ws_url| async move {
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
    state
        .db
        .read(move |db| {
            if db
                .browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .is_none()
            {
                return Err(ApiError::NotFound(format!(
                    "Browser '{}' not found",
                    id_clone
                )));
            }
            Ok(())
        })
        .await?;

    let imported = with_cdp_cookie_ws(&state, &id, move |ws_url| async move {
        browser::import_cookies_via_cdp(&ws_url, &parsed)
            .await
            .map_err(|e| ApiError::Internal(format!("CDP cookie import failed: {}", e)))
    })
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
    /// Target check suite: 'iphey' | 'sannysoft' | 'browserscan'
    pub target: Option<String>,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/inspect",
    operation_id = "inspect_browser_stealth",
    summary = "Launch profile directly to a stealth/fingerprint verification page",
    params(("id" = String, Path, description = "Browser profile ID")),
    request_body = InspectBrowserRequest,
    responses((status = 200, description = "Stealth inspection launched", body = StartBrowserSessionResponse))
)]
pub async fn inspect_browser_stealth(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<InspectBrowserRequest>,
) -> Result<Json<StartBrowserSessionResponse>, ApiError> {
    let url = match req
        .target
        .as_deref()
        .unwrap_or("iphey")
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "sannysoft" => "https://bot.sannysoft.com/",
        "browserscan" => "https://www.browserscan.net/",
        _ => "https://iphey.com/",
    };

    let sess = launch_browser_session(
        &state,
        &id,
        StartBrowserSessionRequest {
            headless: Some(false),
            start_url: Some(url.to_string()),
            ..Default::default()
        },
    )
    .await?;
    Ok(Json(sess))
}

#[derive(Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct SyncBrowserRequest {
    /// Sync direction: 'push' (default) or 'pull'
    pub direction: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SyncBrowserResponse {
    pub success: bool,
    pub browser_id: String,
    pub direction: String,
    pub storage_hash: Option<String>,
    pub message: String,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/sync",
    operation_id = "sync_browser_snapshot",
    summary = "Push or pull compressed .tar.zst profile snapshot with Supabase Storage",
    params(("id" = String, Path, description = "Browser profile ID")),
    request_body = SyncBrowserRequest,
    responses((status = 200, description = "Snapshot synced", body = SyncBrowserResponse))
)]
pub async fn sync_browser(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<SyncBrowserRequest>,
) -> Result<Json<SyncBrowserResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }
    if is_browser_running(&id).await {
        return Err(ApiError::Conflict(
            "Stop browser session before manual snapshot sync".to_string(),
        ));
    }

    let creds = crate::infrastructure::cloud_reporter::CloudReporter::load_credentials(
        &state.config.data_dir,
    )
    .await
    .ok_or_else(|| {
        ApiError::BadRequest(
            "Desktop not paired with Cloud. Run 'opn auth login' first.".to_string(),
        )
    })?;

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

    let direction = req
        .direction
        .as_deref()
        .unwrap_or("push")
        .trim()
        .to_ascii_lowercase();
    let workspace_id = creds
        .workspace_id
        .as_deref()
        .filter(|_| !profile.workspace_id.starts_with("local-"))
        .unwrap_or(&profile.workspace_id);
    let storage_rel = resolve_cloud_storage_key(workspace_id, &id);
    let sandbox_dir = resolve_profile_sandbox_dir(&state, &id).await;
    let ssot_root = browser::BrowserProfile::default_profiles_dir();
    let archive_path = ssot_root.join(format!("{}.tar.zst", id));

    if direction == "pull" {
        download_snapshot_archive(&creds, &storage_rel, &archive_path).await?;
        let report = browser::ProfilePacker::unpack(&archive_path, &sandbox_dir, None)
            .map_err(|e| ApiError::Internal(format!("Snapshot unpack failed: {}", e)))?;
        let id_clone = id.clone();
        let hash_clone = report.sha256_hash.clone();
        let _ = state
            .db
            .write(move |db| {
                let _ = db
                    .browsers()
                    .update_sync_state(&id_clone, Some(&hash_clone));
                Ok(())
            })
            .await;
        emit_browser_event(&state, "sync", &id, &profile.workspace_id, None);
        return Ok(Json(SyncBrowserResponse {
            success: true,
            browser_id: id,
            direction,
            storage_hash: Some(report.sha256_hash),
            message: "Profile snapshot pulled from Cloud".to_string(),
        }));
    }

    crate::core::browser::manager::sanitize_browser_profile(&sandbox_dir, false).await;
    let _ = tokio::fs::create_dir_all(&sandbox_dir).await;
    let report = browser::ProfilePacker::pack(&sandbox_dir, &archive_path, Some(3))
        .map_err(|e| ApiError::Internal(format!("Snapshot pack failed: {}", e)))?;
    upload_snapshot_archive(&creds, &storage_rel, &archive_path).await?;

    if !profile.workspace_id.starts_with("local-") {
        let _ = release_remote_browser_lock(
            &creds,
            &id,
            Some(&storage_rel),
            Some(report.compressed_bytes),
            Some(&report.sha256_hash),
        )
        .await;
    }
    let id_clone = id.clone();
    let hash_clone = report.sha256_hash.clone();
    let _ = state
        .db
        .write(move |db| {
            let _ = db
                .browsers()
                .update_sync_state(&id_clone, Some(&hash_clone));
            Ok(())
        })
        .await;
    emit_browser_event(&state, "sync", &id, &profile.workspace_id, None);

    Ok(Json(SyncBrowserResponse {
        success: true,
        browser_id: id,
        direction: "push".to_string(),
        storage_hash: Some(report.sha256_hash),
        message: "Profile snapshot pushed to Cloud".to_string(),
    }))
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/unlock",
    operation_id = "unlock_browser",
    summary = "Force-release stale Cloud device run lock for a profile",
    params(("id" = String, Path, description = "Browser profile ID")),
    responses((status = 200, description = "Lock released", body = crate::api::handlers::system::SystemResponse))
)]
pub async fn unlock_browser(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<crate::api::handlers::system::SystemResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }
    let creds = crate::infrastructure::cloud_reporter::CloudReporter::load_credentials(
        &state.config.data_dir,
    )
    .await
    .ok_or_else(|| {
        ApiError::BadRequest(
            "Desktop not paired with Cloud. Run 'opn auth login' first.".to_string(),
        )
    })?;
    let unlocked = force_unlock_remote_browser(&creds, &id).await?;
    Ok(Json(crate::api::handlers::system::SystemResponse {
        success: unlocked,
        message: if unlocked {
            "Cloud lock released".to_string()
        } else {
            "Profile not locked or insufficient permissions".to_string()
        },
    }))
}
