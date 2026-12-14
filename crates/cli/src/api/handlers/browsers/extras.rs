use super::types::{
    BrowserResponse, build_browser_response_async, build_browser_response_with_context,
    emit_browser_event, is_browser_running,
};
use crate::AppState;
use crate::core::browser::archive::get_browsers_base_path;
use crate::core::browser::importer::CsvImportError;
use crate::core::browser::manager::browser_registry;
use crate::core::browser::profile_config::{
    deterministic_seed_for_profile, generate_fingerprint_defaults, is_valid_id,
    normalize_extensions, resolve_workspace_id_in_db, validate_optional_workspace_id,
    validate_proxy_uri,
};
use crate::core::error::ApiError;
use crate::core::models::settings::BrowsersSettings;
use crate::infrastructure::db::{CreateBrowserRecord, PatchBrowserRecord};
use axum::extract::{Json, Path, State};
use browser::connected_browsers;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProbeProxyRequest {
    pub proxy: String,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProbeProxyResponse {
    pub proxy_url: String,
    pub protocol: String,
    pub alive: bool,
    pub rtt_ms: u64,
    pub egress_ip: Option<String>,
    pub country: Option<String>,
    pub colo: Option<String>,
    pub error: Option<String>,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/proxy/probe",
    operation_id = "probe_browser_proxy",
    summary = "Test proxy connectivity and egress latency",
    description = "Runs a pre-flight HTTP/SOCKS5 proxy probe via a network trace without launching Chromium.",
    request_body = ProbeProxyRequest,
    responses(
        (status = 200, description = "Proxy diagnostic result", body = ProbeProxyResponse),
        (status = 400, description = "Invalid proxy URI", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn probe_browser_proxy(
    State(state): State<AppState>,
    Json(req): Json<ProbeProxyRequest>,
) -> Result<Json<ProbeProxyResponse>, ApiError> {
    let proxy = validate_proxy_uri(Some(&req.proxy))?
        .ok_or_else(|| ApiError::BadRequest("Proxy URL is required".to_string()))?;
    let default_timeout = state
        .db
        .read(|db| {
            Ok(db
                .settings()
                .get_settings()
                .map(|s| u64::from(s.network.proxy_probe_timeout_secs))
                .unwrap_or(10))
        })
        .await
        .unwrap_or(10);
    let timeout = req.timeout_secs.unwrap_or(default_timeout).clamp(1, 60);
    let res = browser::ProxyProbe::probe(&proxy, timeout).await;
    Ok(Json(ProbeProxyResponse {
        proxy_url: res.proxy_url,
        protocol: res.protocol,
        alive: res.alive,
        rtt_ms: res.rtt_ms,
        egress_ip: res.egress_ip,
        country: res.country,
        colo: res.colo,
        error: res.error,
    }))
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UpdateExtensionsRequest {
    pub extensions: Vec<String>,
}

#[utoipa::path(
    tag = "Browsers",
    put,
    path = "/api/v1/browsers/{id}/extensions",
    operation_id = "update_browser_extensions",
    summary = "Set configured extensions for a browser profile",
    description = "Replaces the profile's configured extension list.",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier")
    ),
    request_body = UpdateExtensionsRequest,
    responses(
        (status = 200, description = "Updated browser profile", body = BrowserResponse),
        (status = 400, description = "Invalid browser ID", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Browser profile not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn update_browser_extensions(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateExtensionsRequest>,
) -> Result<Json<BrowserResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }
    let clean = normalize_extensions(&req.extensions);

    let id_clone = id.clone();
    let (updated, settings) = state
        .db
        .write(move |db| {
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
            db.browsers()
                .patch_browser(
                    &id_clone,
                    &PatchBrowserRecord {
                        extensions: Some(&clean),
                        ..Default::default()
                    },
                )
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            let record = db
                .browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Browser '{}' not found", id_clone)))?;
            let settings = db.settings().get_settings().unwrap_or_default();
            Ok((record, settings))
        })
        .await?;

    emit_browser_event(&state, "update", &updated.id, &updated.workspace_id, None);
    let is_running = is_browser_running(&id).await;
    Ok(Json(
        build_browser_response_async(
            updated,
            settings,
            is_running,
            None,
            None,
            state.config.data_dir.clone(),
        )
        .await,
    ))
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(example = json!({"csvString": "id,name,userAgent,timezone,proxy\nprofile1,Main Profile,,UTC,socks5://127.0.0.1:1080"}))]
pub struct ImportCsvPayload {
    #[serde(alias = "csv_string")]
    pub csv_string: String,
    #[serde(default)]
    pub workspace_id: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ImportCsvResponse {
    pub status: String,
    pub message: String,
    pub imported: usize,
    pub skipped: usize,
    pub errors: Vec<CsvImportError>,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/import-csv",
    operation_id = "import_browsers_csv",
    summary = "Batch import browser profiles from CSV",
    description = "Parses RFC-4180 CSV rows, validates entries, and inserts valid browser profiles scoped to workspace.",
    request_body = ImportCsvPayload,
    responses(
        (status = 200, description = "CSV profiles parsed and imported", body = ImportCsvResponse)
    )
)]
pub async fn import_csv(
    State(state): State<crate::AppState>,
    Json(payload): Json<ImportCsvPayload>,
) -> Result<Json<ImportCsvResponse>, ApiError> {
    let requested_ws = validate_optional_workspace_id(payload.workspace_id.as_deref())?;
    let csv_string = payload.csv_string;
    let store = crate::core::secrets::SecretStore::for_data_dir(&state.config.data_dir);
    let (report, tid) = state
        .db
        .write(move |db| {
            let tid = resolve_workspace_id_in_db(db, requested_ws.as_deref())?;
            let report = crate::core::browser::importer::import_csv_into_db_with_store(
                db,
                &csv_string,
                Some(&tid),
                Some(&store),
            );
            Ok((report, tid))
        })
        .await?;

    if report.imported > 0 {
        emit_browser_event(&state, "batch_create", "*", &tid, None);
    }

    Ok(Json(ImportCsvResponse {
        status: "success".to_string(),
        message: format!(
            "Imported {} profiles ({} skipped)",
            report.imported, report.skipped
        ),
        imported: report.imported,
        skipped: report.skipped,
        errors: report.errors,
    }))
}

#[derive(Deserialize, ToSchema)]
#[schema(example = json!({"extension_path": "C:/extensions/my-custom-plugin"}))]
pub struct SideloadExtensionPayload {
    #[serde(alias = "extensionPath")]
    pub extension_path: String,
}

#[derive(Serialize, ToSchema)]
pub struct SideloadExtensionResponse {
    pub status: String,
    pub message: String,
    pub success: bool,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/extensions",
    operation_id = "sideload_browser_extension",
    summary = "Sideload unpacked extension into browser profile",
    description = "Validates manifest.json and registers an unpacked extension path on the specified browser profile.",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier")
    ),
    request_body = SideloadExtensionPayload,
    responses(
        (status = 200, description = "Extension sideloaded successfully", body = SideloadExtensionResponse),
        (status = 400, description = "Invalid extension path or manifest", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Browser profile not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn sideload_extension(
    State(state): State<crate::AppState>,
    Path(id): Path<String>,
    Json(payload): Json<SideloadExtensionPayload>,
) -> Result<Json<SideloadExtensionResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    let raw_ext_path = payload.extension_path.clone();
    let (ext_name, canonical_path) = tokio::task::spawn_blocking(move || {
        let ext_path = std::path::Path::new(&raw_ext_path);
        if !ext_path.exists() {
            return Err(ApiError::BadRequest(format!(
                "Extension directory does not exist: {}",
                raw_ext_path
            )));
        }

        let manifest_path = ext_path.join("manifest.json");
        if !manifest_path.exists() {
            return Err(ApiError::BadRequest(format!(
                "manifest.json not found in extension directory: {}",
                raw_ext_path
            )));
        }

        let ext_name = std::fs::read_to_string(&manifest_path)
            .ok()
            .and_then(|c| serde_json::from_str::<serde_json::Value>(&c).ok())
            .and_then(|v| {
                v.get("name")
                    .and_then(|n| n.as_str())
                    .map(|s| s.to_string())
            })
            .unwrap_or_else(|| {
                ext_path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "custom-extension".to_string())
            });

        let canonical_path = ext_path
            .canonicalize()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or(raw_ext_path);

        Ok((ext_name, canonical_path))
    })
    .await
    .map_err(|e| ApiError::Internal(format!("Extension inspection task failed: {e}")))??;

    let id_clone = id.clone();
    let workspace_id = state
        .db
        .write(move |db| {
            let browser = db
                .browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| {
                    ApiError::NotFound(format!("Browser profile '{}' not found", id_clone))
                })?;

            let mut extensions = browser.extensions.unwrap_or_default();
            if !extensions.contains(&canonical_path) {
                extensions.push(canonical_path);
            }

            db.browsers()
                .patch_browser(
                    &id_clone,
                    &PatchBrowserRecord {
                        extensions: Some(extensions.as_slice()),
                        ..Default::default()
                    },
                )
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            Ok(browser.workspace_id)
        })
        .await?;

    emit_browser_event(&state, "update", &id, &workspace_id, None);

    Ok(Json(SideloadExtensionResponse {
        status: "success".to_string(),
        message: format!("Extension '{}' sideloaded successfully", ext_name),
        success: true,
    }))
}

#[derive(Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct AutoDetectBrowsersRequest {
    pub workspace_id: Option<String>,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/auto-detect",
    operation_id = "auto_detect_browsers",
    summary = "Ensure managed default Chromium browser profile",
    description = "Ensures standard managed Chromium browser profile is registered in SQLite for the target workspace and configured as default.",
    request_body = AutoDetectBrowsersRequest,
    responses(
        (status = 200, description = "List of registered browser profiles in target workspace after detection", body = Vec<BrowserResponse>),
        (status = 400, description = "Invalid workspaceId", body = crate::core::error::ApiErrorResponse),
        (status = 500, description = "Database error during auto-detection", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn auto_detect_browsers(
    State(state): State<AppState>,
    body: Option<Json<AutoDetectBrowsersRequest>>,
) -> Result<Json<Vec<BrowserResponse>>, ApiError> {
    let requested_ws =
        validate_optional_workspace_id(body.and_then(|Json(v)| v.workspace_id).as_deref())?;
    let detected = crate::core::browser::resolver::detect_host_browsers();

    let (updated_browsers, settings, created_ids, target_ws) = state
        .db
        .write(move |db| {
            let ws_for_db = resolve_workspace_id_in_db(db, requested_ws.as_deref())?;
            let default_ws_id = db
                .workspaces()
                .get_default_workspace_id()
                .unwrap_or_else(|_| ws_for_db.clone());
            let existing = db
                .browsers()
                .list_browsers(Some(&ws_for_db), None, None, None)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;

            let mut created_ids = Vec::new();
            for host_browser in detected {
                let already_exists = existing
                    .iter()
                    .any(|b| b.name.eq_ignore_ascii_case(&host_browser.name));
                if !already_exists {
                    let use_default_id = ws_for_db == default_ws_id
                        && db
                            .browsers()
                            .get_browser_including_trashed("default_chromium")
                            .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                            .is_none();
                    let id = if use_default_id {
                        "default_chromium".to_string()
                    } else {
                        let raw = uuid::Uuid::new_v4().simple().to_string();
                        format!("prf_{}", &raw[..8])
                    };

                    let mut fp =
                        generate_fingerprint_defaults(&host_browser.name, None, None, None);
                    fp.seed = Some(deterministic_seed_for_profile(&id));
                    if db
                        .browsers()
                        .create_browser_record(&CreateBrowserRecord {
                            id: &id,
                            workspace_id: &ws_for_db,
                            name: &host_browser.name,
                            group_name: Some("default"),
                            fingerprint_config: Some(&fp),
                            ..Default::default()
                        })
                        .is_ok()
                    {
                        created_ids.push(id);
                    }
                }
            }

            let settings = if let Ok(mut s) = db.settings().get_settings() {
                if s.get_default_profile_for(&ws_for_db).is_none() {
                    let all = db
                        .browsers()
                        .list_browsers(Some(&ws_for_db), None, None, None)
                        .unwrap_or_default();
                    if let Some(first) = all.first() {
                        s.set_default_profile_for(&ws_for_db, Some(first.id.clone()));
                        let _ = db.settings().save_settings(&s);
                    }
                }
                s
            } else {
                BrowsersSettings::default()
            };

            let updated_browsers = db
                .browsers()
                .list_browsers(Some(&ws_for_db), None, None, None)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            Ok((updated_browsers, settings, created_ids, ws_for_db))
        })
        .await?;

    for id in created_ids {
        emit_browser_event(&state, "create", &id, &target_ws, None);
    }

    let running_browsers = connected_browsers().read().await.clone();
    let running_registry = browser_registry().read().await.clone();
    let running_sessions: HashMap<String, browser::BrowserSession> =
        crate::core::browser::manager::browser_sessions()
            .read()
            .await
            .clone();

    let base_rel = get_browsers_base_path(&state.config.data_dir).await;
    let data_dir = state.config.data_dir.clone();
    let response = tokio::task::spawn_blocking(move || {
        let ssot_profiles_dir = browser::BrowserProfile::default_profiles_dir();
        let proxy_store = crate::core::secrets::SecretStore::for_data_dir(&data_dir);
        updated_browsers
            .into_iter()
            .map(|p| {
                let is_running =
                    running_browsers.contains(&p.id) || running_registry.contains_key(&p.id);
                let sess = running_sessions.get(&p.id);
                build_browser_response_with_context(
                    p,
                    &settings,
                    is_running,
                    sess,
                    None,
                    &data_dir,
                    &base_rel,
                    &ssot_profiles_dir,
                    &proxy_store,
                )
            })
            .collect::<Vec<BrowserResponse>>()
    })
    .await
    .map_err(|e| ApiError::Internal(format!("Auto-detect response assembly failed: {e}")))?;

    Ok(Json(response))
}
