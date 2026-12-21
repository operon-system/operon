use super::cdp_ephemeral::{
    launch_ephemeral_cdp_op, prepare_cookie_profile_archive, resolve_profile_sandbox_dir,
    resolve_profile_storage_async,
};
use crate::AppState;
use crate::api::handlers::browsers::{BrowserResponse, build_browser_response_async};
use crate::core::browser::archive::zip_browser_folder;
use crate::core::browser::lifecycle::emit_browser_event;
use crate::core::browser::portable_bundle::{ExportedBundleBytes, pack_portable_bundle};
use crate::core::browser::profile_config::{
    is_valid_id, resolve_workspace_id_in_db, validate_name, validate_optional_workspace_id,
    validate_proxy_uri,
};
use crate::core::error::ApiError;
use crate::infrastructure::db::Browser;
use axum::extract::{Json, Path, Query, State};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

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

struct EncodedPortableBundle {
    filename: String,
    sha256: String,
    size_bytes: usize,
    cookie_count: usize,
    storage_included: bool,
    zip_base64: String,
}

async fn pack_portable_bundle_async(
    profile: Browser,
    data_dir: String,
    cookies: Vec<browser::PortableCookie>,
    include_proxy: bool,
) -> Result<EncodedPortableBundle, ApiError> {
    tokio::task::spawn_blocking(move || {
        let profile_dir =
            crate::core::browser::portable_bundle::resolve_profile_dir_sync(&profile.id, &data_dir);
        let packed: ExportedBundleBytes = pack_portable_bundle(
            &profile,
            &data_dir,
            profile_dir.as_deref(),
            &cookies,
            include_proxy,
        )?;
        let size_bytes = packed.zip_bytes.len();
        let zip_base64 = base64::engine::general_purpose::STANDARD.encode(&packed.zip_bytes);
        Ok(EncodedPortableBundle {
            filename: packed.filename,
            sha256: packed.sha256,
            size_bytes,
            cookie_count: packed.cookie_count,
            storage_included: packed.storage_included,
            zip_base64,
        })
    })
    .await
    .map_err(|e| ApiError::Internal(format!("Bundle pack task failed: {e}")))?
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

    let live_ws = {
        let sessions = crate::core::browser::manager::browser_sessions()
            .read()
            .await;
        sessions
            .get(&id)
            .map(|s| s.ws_url.clone())
            .filter(|ws| ws.starts_with("ws://") || ws.starts_with("wss://"))
    };

    let data_dir = state.config.data_dir.clone();
    let include_proxy = query.include_proxy.unwrap_or(false);
    let runtime_ver = profile.runtime_version.clone();

    let packed = if let Some(ws_url) = live_ws {
        let cookies = match browser::export_cookies_via_cdp(&ws_url).await {
            Ok(list) => list,
            Err(err) => {
                tracing::warn!(browser_id = %id, error = %err, "Portable cookie extraction skipped; packing profile directory only");
                Vec::new()
            }
        };
        pack_portable_bundle_async(profile, data_dir, cookies, include_proxy).await?
    } else {
        // Hold per-profile launcher lock once across unzip -> CDP cookie extract -> ZIP pack -> single re-zip.
        let lock = crate::core::browser::worker_coordinator::get_browser_launcher_lock(&id).await;
        let _guard = lock.lock().await;
        let storage = resolve_profile_storage_async(&id, &data_dir).await;
        let rezip_after = prepare_cookie_profile_archive(&id, &data_dir).await?;
        let cookies = if storage.has_cookies_db {
            let sandbox_dir = resolve_profile_sandbox_dir(&state, &id).await;
            match launch_ephemeral_cdp_op(&state, runtime_ver, &sandbox_dir, |ws_url| async move {
                browser::export_cookies_via_cdp(&ws_url)
                    .await
                    .map_err(|e| ApiError::Internal(format!("CDP cookie export failed: {e}")))
            })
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
        let pack_res =
            pack_portable_bundle_async(profile, data_dir.clone(), cookies, include_proxy).await;
        if rezip_after && let Err(err) = zip_browser_folder(&id, &data_dir).await {
            tracing::warn!(browser_id = %id, error = %err, "Failed to re-zip profile after export");
        }
        pack_res?
    };

    Ok(Json(ExportBundleResponse {
        filename: packed.filename,
        sha256: packed.sha256,
        size_bytes: packed.size_bytes,
        cookie_count: packed.cookie_count,
        storage_included: packed.storage_included,
        zip_base64: packed.zip_base64,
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
    let requested_ws = validate_optional_workspace_id(req.workspace_id.as_deref())?;
    let name_override = req
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(validate_name)
        .transpose()?;

    let new_id = format!("prf_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    let target_dir = resolve_profile_storage_async(&new_id, &state.config.data_dir)
        .await
        .dir;

    let raw_zip_b64 = req.zip_base64;
    let target_dir_clone = target_dir.clone();
    let unpacked = tokio::task::spawn_blocking(move || {
        let zip_bytes = base64::engine::general_purpose::STANDARD
            .decode(raw_zip_b64.trim())
            .map_err(|e| ApiError::BadRequest(format!("Invalid base64 zip payload: {e}")))?;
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
        Some(raw) => validate_proxy_uri(Some(&raw))?
            .map(|valid| {
                crate::core::secrets::SecretStore::for_data_dir(&state.config.data_dir)
                    .seal_proxy_uri(&valid)
            })
            .transpose()
            .map_err(|e| ApiError::Internal(format!("Failed sealing imported proxy: {e}")))?,
        None => None,
    };

    let mut validated_startup_urls =
        Vec::with_capacity(unpacked.manifest.profile.startup_urls.len());
    for raw_url in &unpacked.manifest.profile.startup_urls {
        if let Some(clean) = crate::core::browser::launch::validate_startup_url(raw_url)? {
            validated_startup_urls.push(clean);
        }
    }

    let final_name = name_override.unwrap_or(unpacked.manifest.profile.name.clone());
    let runtime_version = unpacked.manifest.profile.runtime_version.clone();
    let id_for_db = new_id.clone();

    let (created_row, settings, ws_id) = state
        .db
        .write(move |db| {
            let ws_id = resolve_workspace_id_in_db(db, requested_ws.as_deref())?;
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
                    startup_urls: Some(&validated_startup_urls),
                    runtime_version: runtime_version.as_deref(),
                })
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            let row = db
                .browsers()
                .get_browser(&id_for_db)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| {
                    ApiError::DatabaseError("Imported browser row missing".to_string())
                })?;
            let settings = db.settings().get_settings().unwrap_or_default();
            Ok((row, settings, ws_id))
        })
        .await?;

    let mut imported_cookies = 0usize;
    if !unpacked.cookies.is_empty() || unpacked.storage_restored {
        let lock =
            crate::core::browser::worker_coordinator::get_browser_launcher_lock(&new_id).await;
        let _guard = lock.lock().await;
        if !unpacked.cookies.is_empty() {
            let cookies_to_inject = unpacked.cookies;
            let sandbox_dir = resolve_profile_sandbox_dir(&state, &new_id).await;
            match launch_ephemeral_cdp_op(
                &state,
                created_row.runtime_version.clone(),
                &sandbox_dir,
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
            let _ = zip_browser_folder(&new_id, &state.config.data_dir).await;
        }
    }

    emit_browser_event(&state, "create", &new_id, &ws_id, None);
    let response = build_browser_response_async(
        created_row,
        settings,
        false,
        None,
        None,
        state.config.data_dir.clone(),
    )
    .await;

    Ok(Json(ImportBundleResponse {
        success: true,
        browser: response,
        imported_cookies,
        warnings,
    }))
}
