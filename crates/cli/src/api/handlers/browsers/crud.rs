use super::types::{
    BatchCreateBrowsersRequest, BatchCreateBrowsersResponse, BrowserResponse, CreateBrowserRequest,
    CreateBrowserResponse, DeleteBrowserResponse, PatchBrowserRequest, UpdateBrowserRequest,
    UpdateBrowserResponse, apply_persisted_last_activity, build_browser_response,
    cleanup_profile_disk, dir_size_bytes, emit_browser_event, enrich_live_activity,
    is_browser_running,
};
use crate::AppState;
use crate::core::browser::archive::get_browsers_base_path;
use crate::core::browser::manager::browser_registry;
use crate::core::browser::profile_config::{
    apply_preset_config, generate_fingerprint_defaults, is_valid_id, merge_fingerprint_config,
    normalize_extensions, normalize_tags, resolve_workspace_id_in_db, sanitize_startup_flags,
    validate_name, validate_optional_workspace_id, validate_proxy_uri,
};
use crate::core::browser::randomizer::{
    RandomizeInput, generate_random_seed, normalize_brand, normalize_disable_spoofing,
    normalize_os_platform, randomize_profile,
};
use crate::core::error::ApiError;
use crate::infrastructure::db::{
    BrowserActivityLog, BrowserListQuery, CreateBrowserRecord,
    MAX_BROWSER_ACTIVITY_LOGS_PER_PROFILE, PatchBrowserRecord,
};
use axum::extract::{Json, Path, Query, State};
use browser::connected_browsers;
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{IntoParams, ToSchema};

fn trim_opt_str(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn trim_patch_opt_str(raw: Option<Option<String>>) -> Option<Option<String>> {
    raw.map(|inner| trim_opt_str(inner.as_deref()))
}

fn normalize_startup_urls(urls: Option<Vec<String>>) -> Option<Vec<String>> {
    urls.map(|list| {
        list.into_iter()
            .filter_map(|s| trim_opt_str(Some(&s)))
            .collect()
    })
}

fn validate_optional_proxy_id(raw: Option<&str>) -> Result<Option<String>, ApiError> {
    let proxy_id = trim_opt_str(raw);
    if let Some(ref pid) = proxy_id
        && !is_valid_id(pid)
    {
        return Err(ApiError::BadRequest("Invalid proxyId".to_string()));
    }
    Ok(proxy_id)
}

fn validate_proxy_in_workspace(
    db: &crate::infrastructure::db::OperonDb,
    proxy_id: Option<&str>,
    workspace_id: &str,
) -> Result<(), ApiError> {
    let Some(pid) = proxy_id.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(());
    };
    let Some(proxy) = db
        .proxies()
        .get_proxy(pid)
        .map_err(|e| ApiError::DatabaseError(e.to_string()))?
    else {
        return Err(ApiError::BadRequest(format!(
            "Proxy '{}' not found in pool",
            pid
        )));
    };
    if proxy.workspace_id != workspace_id {
        return Err(ApiError::BadRequest(format!(
            "Proxy '{}' belongs to another workspace",
            pid
        )));
    }
    Ok(())
}

fn seal_validated_proxy(
    data_dir: &str,
    raw: Option<&str>,
) -> Result<(Option<String>, Option<String>), ApiError> {
    let validated = validate_proxy_uri(raw)?;
    let sealed = super::types::seal_opt_proxy_uri(data_dir, validated.clone())?;
    Ok((validated, sealed))
}

fn copy_dir_recursive_skip_locks(
    src: &std::path::Path,
    dst: &std::path::Path,
) -> std::io::Result<()> {
    const LOCK_FILES: &[&str] = &[
        "SingletonLock",
        "SingletonSocket",
        "SingletonCookie",
        "lockfile",
    ];
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let file_name = entry.file_name();
        let name_str = file_name.to_string_lossy();
        if LOCK_FILES.iter().any(|&lock| lock == name_str) {
            continue;
        }
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            continue;
        }
        let src_path = entry.path();
        let dst_path = dst.join(&file_name);
        if file_type.is_dir() {
            copy_dir_recursive_skip_locks(&src_path, &dst_path)?;
        } else if file_type.is_file() {
            std::fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

#[derive(Deserialize, IntoParams, Default)]
#[serde(rename_all = "camelCase")]
pub struct GetBrowsersQuery {
    /// Maximum number of browser profiles to return
    #[param(example = 50)]
    pub limit: Option<usize>,
    /// Number of items to skip for pagination (default 0)
    #[param(example = 0)]
    pub offset: Option<usize>,
    /// Optional search query to filter browsers by name, ID, group, or proxy
    pub search: Option<String>,
    /// Filter by owning workspace ID (pass scope=all to list across all workspaces)
    pub workspace_id: Option<String>,
    /// Optional scope ('workspace' | 'all')
    pub scope: Option<String>,
    /// Filter by browser process status ('running' | 'stopped')
    pub status: Option<String>,
    /// Filter by proxy presence ('true' | 'false')
    pub has_proxy: Option<bool>,
    /// Filter by OS platform ('windows' | 'macos' | 'linux')
    pub platform: Option<String>,
    /// Filter by group_name
    pub group: Option<String>,
    /// Filter by local profile origin
    pub source: Option<String>,
}

#[utoipa::path(
    tag = "Browsers",
    get,
    path = "/api/v1/browsers",
    operation_id = "get_browsers",
    summary = "List browser profiles",
    description = "Retrieves persisted browser profiles filtered by optional workspace, search, status, proxy, group, or OS platform.",
    params(GetBrowsersQuery),
    responses(
        (status = 200, description = "List of browser profiles", body = Vec<BrowserResponse>),
        (status = 500, description = "Database read error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn get_browsers(
    State(state): State<AppState>,
    Query(query): Query<GetBrowsersQuery>,
) -> Result<Json<Vec<BrowserResponse>>, ApiError> {
    let workspace_filter = if query.scope.as_deref() == Some("all") {
        None
    } else {
        query
            .workspace_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };

    let has_status_filter = query.status.is_some();
    let limit = if has_status_filter { None } else { query.limit };
    let offset = if has_status_filter {
        None
    } else {
        query.offset
    };
    let search = query.search.clone();
    let has_proxy = query.has_proxy;
    let group = query.group.clone();
    let platform = query.platform.clone();
    let source = query.source.clone();

    let (browsers, settings, latest_activities) = state
        .db
        .read(move |db| {
            let rows = db
                .browsers()
                .list_browsers_query(&BrowserListQuery {
                    workspace_id: workspace_filter.as_deref(),
                    search: search.as_deref(),
                    has_proxy,
                    group: group.as_deref(),
                    platform: platform.as_deref(),
                    source: source.as_deref(),
                    limit,
                    offset,
                })
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            let settings = db.settings().get_settings().unwrap_or_default();
            let latest_activities = db
                .browsers()
                .get_latest_browser_activities()
                .unwrap_or_default();
            Ok((rows, settings, latest_activities))
        })
        .await?;

    let running_browsers = connected_browsers().read().await.clone();
    let running_registry = browser_registry().read().await.clone();
    let running_sessions = crate::core::browser::manager::browser_sessions()
        .read()
        .await
        .clone();

    let mut response: Vec<BrowserResponse> = browsers
        .into_iter()
        .filter_map(|p| {
            let is_running =
                running_browsers.contains(&p.id) || running_registry.contains_key(&p.id);
            if let Some(ref st) = query.status {
                if st.eq_ignore_ascii_case("running") && !is_running {
                    return None;
                }
                if st.eq_ignore_ascii_case("stopped") && is_running {
                    return None;
                }
            }
            let sess = running_sessions.get(&p.id);
            let last_log = latest_activities.get(&p.id);
            let mut item = build_browser_response(
                p,
                &settings,
                is_running,
                sess,
                None,
                &state.config.data_dir,
            );
            apply_persisted_last_activity(&mut item, last_log);
            Some(item)
        })
        .collect();

    if has_status_filter {
        let start = query.offset.unwrap_or(0).min(response.len());
        response = response.into_iter().skip(start).collect();
        if let Some(lim) = query.limit {
            response.truncate(lim);
        }
    }

    futures::future::join_all(
        response
            .iter_mut()
            .filter(|r| r.is_running && r.debugging_port.unwrap_or(0) > 0)
            .map(|r| enrich_live_activity(&state, r)),
    )
    .await;

    Ok(Json(response))
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers",
    operation_id = "create_browser",
    summary = "Create a new browser profile",
    description = "Persists a new isolated workspace-scoped browser profile with deterministic antidetect fingerprint settings in SQLite.",
    request_body = CreateBrowserRequest,
    responses(
        (status = 200, description = "Browser profile created successfully", body = CreateBrowserResponse),
        (status = 400, description = "Invalid browser ID, empty name, or invalid proxy URI", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Browser ID already exists", body = crate::core::error::ApiErrorResponse),
        (status = 500, description = "Failed to create browser profile in database", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn create_browser(
    State(state): State<AppState>,
    Json(req): Json<CreateBrowserRequest>,
) -> Result<Json<CreateBrowserResponse>, ApiError> {
    let final_id = match req.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(custom) => custom.to_string(),
        None => format!("prf_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]),
    };
    if !is_valid_id(&final_id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    let raw_name = req.name.trim();
    let name = if raw_name.is_empty() {
        let suffix = &final_id[final_id.len().saturating_sub(4)..];
        format!("Profile {suffix}")
    } else {
        validate_name(raw_name)?
    };
    let requested_ws = validate_optional_workspace_id(req.workspace_id.as_deref())?;
    let (proxy, stored_proxy) = seal_validated_proxy(&state.config.data_dir, req.proxy.as_deref())?;
    let user_agent = trim_opt_str(req.user_agent.as_deref());
    let timezone = trim_opt_str(req.timezone.as_deref());
    let group_name =
        trim_opt_str(req.group_name.as_deref()).unwrap_or_else(|| "default".to_string());
    let tags = normalize_tags(req.tags.as_deref().unwrap_or(&[]));
    let extensions = normalize_extensions(req.extensions.as_deref().unwrap_or(&[]));
    let startup_flags = sanitize_startup_flags(req.startup_flags.as_deref().unwrap_or(&[]))?;
    let startup_urls = normalize_startup_urls(req.startup_urls).unwrap_or_default();
    let runtime_version = trim_opt_str(req.runtime_version.as_deref());
    let proxy_id = validate_optional_proxy_id(req.proxy_id.as_deref())?;
    let has_proxy = proxy.is_some() || proxy_id.is_some();
    let (user_agent, timezone, fp) = resolve_profile_fingerprint_and_locale(
        &name,
        req.preset.as_deref(),
        None,
        user_agent,
        timezone,
        proxy.as_deref(),
        has_proxy,
        req.fingerprint_config,
        req.randomize.unwrap_or(true),
    )?;

    let id_clone = final_id.clone();
    let (created_browser, settings, workspace_id) = state
        .db
        .write(move |db| {
            let ws_clone = resolve_workspace_id_in_db(db, requested_ws.as_deref())?;
            if db
                .browsers()
                .get_browser_including_trashed(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .is_some()
            {
                return Err(ApiError::Conflict(format!(
                    "Browser profile '{}' already exists",
                    id_clone
                )));
            }
            validate_proxy_in_workspace(db, proxy_id.as_deref(), &ws_clone)?;

            db.browsers()
                .create_browser_record(&CreateBrowserRecord {
                    id: &id_clone,
                    workspace_id: &ws_clone,
                    name: &name,
                    group_name: Some(&group_name),
                    tags: Some(&tags),
                    user_agent: user_agent.as_deref(),
                    timezone: timezone.as_deref(),
                    proxy: stored_proxy.as_deref(),
                    proxy_id: proxy_id.as_deref(),
                    extensions: Some(&extensions),
                    fingerprint_config: Some(&fp),
                    startup_flags: Some(&startup_flags),
                    startup_urls: Some(&startup_urls),
                    runtime_version: runtime_version.as_deref(),
                })
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;

            let record = db
                .browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            let settings = db.settings().get_settings().unwrap_or_default();
            Ok((record, settings, ws_clone))
        })
        .await?;

    emit_browser_event(&state, "create", &final_id, &workspace_id, None);

    Ok(Json(CreateBrowserResponse {
        success: true,
        id: final_id,
        message: "Browser created".to_string(),
        browser: created_browser.map(|b| {
            build_browser_response(b, &settings, false, None, None, &state.config.data_dir)
        }),
    }))
}

#[allow(clippy::too_many_arguments)]
fn resolve_profile_fingerprint_and_locale(
    name: &str,
    preset: Option<&str>,
    os_platform: Option<String>,
    user_agent: Option<String>,
    timezone: Option<String>,
    proxy: Option<&str>,
    has_proxy: bool,
    fp_override: Option<crate::infrastructure::db::FingerprintConfig>,
    should_randomize: bool,
) -> Result<
    (
        Option<String>,
        Option<String>,
        crate::infrastructure::db::FingerprintConfig,
    ),
    ApiError,
> {
    // Direct profiles (no proxy) inherit host IP timezone automatically to avoid IP/timezone bot detection.
    let explicit_tz = if has_proxy { timezone } else { None };
    if preset.is_some() {
        let (preset_ua, preset_fp) = apply_preset_config(preset, user_agent, fp_override)?;
        let mut overrides = preset_fp.unwrap_or_default();
        if overrides.seed.filter(|&s| s > 0).is_none() {
            overrides.seed = Some(generate_random_seed());
        }
        let generated = randomize_profile(RandomizeInput {
            os_platform: overrides.os_platform.clone(),
            user_agent: preset_ua.clone(),
            timezone: explicit_tz,
            webrtc_mode: overrides.webrtc_mode.clone(),
            overrides: Some(overrides),
        })?;
        return Ok((
            preset_ua,
            if has_proxy {
                Some(generated.timezone)
            } else {
                None
            },
            generated.fingerprint,
        ));
    }

    if should_randomize {
        let webrtc_mode = fp_override.as_ref().and_then(|fp| fp.webrtc_mode.clone());
        let generated = randomize_profile(RandomizeInput {
            os_platform,
            user_agent: user_agent.clone(),
            timezone: explicit_tz,
            webrtc_mode,
            overrides: fp_override,
        })?;
        return Ok((
            user_agent,
            if has_proxy {
                Some(generated.timezone)
            } else {
                None
            },
            generated.fingerprint,
        ));
    }

    let mut clean_fp = fp_override.unwrap_or_default();
    if let Some(brand) = normalize_brand(clean_fp.brand.as_deref())? {
        clean_fp.brand = Some(brand);
    }
    clean_fp.disable_spoofing = normalize_disable_spoofing(clean_fp.disable_spoofing)?;
    let fp = generate_fingerprint_defaults(name, Some(clean_fp), proxy, explicit_tz.as_deref());
    Ok((user_agent, explicit_tz, fp))
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/batch",
    operation_id = "batch_create_browsers",
    summary = "Batch create randomized browser profiles",
    description = "Generates 1 to 50 isolated profiles on the backend with consistent OS, hardware, User-Agent, and locale matrices.",
    request_body = BatchCreateBrowsersRequest,
    responses(
        (status = 200, description = "Batch browser profiles created", body = BatchCreateBrowsersResponse),
        (status = 400, description = "Invalid count, OS platform, preset, or proxyId", body = crate::core::error::ApiErrorResponse),
        (status = 500, description = "Database write error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn batch_create_browsers(
    State(state): State<AppState>,
    Json(req): Json<BatchCreateBrowsersRequest>,
) -> Result<Json<BatchCreateBrowsersResponse>, ApiError> {
    if req.count == 0 || req.count > 50 {
        return Err(ApiError::BadRequest(
            "Batch count must be between 1 and 50".to_string(),
        ));
    }

    let requested_os = normalize_os_platform(req.os_platform.as_deref())?;
    let requested_ws = validate_optional_workspace_id(req.workspace_id.as_deref())?;
    let proxy_id = validate_optional_proxy_id(req.proxy_id.as_deref())?;
    let group_name =
        trim_opt_str(req.group_name.as_deref()).unwrap_or_else(|| "default".to_string());
    let name_prefix =
        trim_opt_str(req.name_prefix.as_deref()).unwrap_or_else(|| "Profile".to_string());
    let tags = normalize_tags(req.tags.as_deref().unwrap_or(&[]));
    let extensions = normalize_extensions(req.extensions.as_deref().unwrap_or(&[]));
    let startup_urls = normalize_startup_urls(req.startup_urls).unwrap_or_default();
    let runtime_version = trim_opt_str(req.runtime_version.as_deref());
    let requested_lang = trim_opt_str(req.lang.as_deref()).filter(|s| s != "__auto__");
    let requested_tz = trim_opt_str(req.timezone.as_deref()).filter(|s| s != "__auto__");

    let mut sealed_proxies = Vec::new();
    if proxy_id.is_none()
        && let Some(raw_proxies) = req.proxies.as_deref()
    {
        for entry in raw_proxies {
            if let (_, Some(sealed)) = seal_validated_proxy(&state.config.data_dir, Some(entry))? {
                sealed_proxies.push(sealed);
            }
        }
    }

    let stamp = &uuid::Uuid::new_v4().simple().to_string()[..4];

    let mut planned = Vec::with_capacity(req.count as usize);
    for idx in 0..req.count {
        let id = format!("prf_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        let name = format!("{name_prefix} {stamp}-{}", idx + 1);
        let validated_name = validate_name(&name)?;

        let assigned_proxy = if proxy_id.is_none() && !sealed_proxies.is_empty() {
            Some(sealed_proxies[(idx as usize) % sealed_proxies.len()].clone())
        } else {
            None
        };
        let has_proxy = proxy_id.is_some() || assigned_proxy.is_some();
        let fp_overrides = crate::infrastructure::db::FingerprintConfig {
            lang: requested_lang.clone(),
            webrtc_mode: req.webrtc_mode.clone(),
            ..Default::default()
        };
        let (user_agent, timezone, fp) = resolve_profile_fingerprint_and_locale(
            &validated_name,
            req.preset.as_deref(),
            requested_os.clone(),
            None,
            requested_tz.clone(),
            None,
            has_proxy,
            Some(fp_overrides),
            true,
        )?;

        planned.push((id, validated_name, user_agent, timezone, assigned_proxy, fp));
    }

    let (records, settings, workspace_id) = state
        .db
        .write(move |db| {
            let ws_id = resolve_workspace_id_in_db(db, requested_ws.as_deref())?;
            validate_proxy_in_workspace(db, proxy_id.as_deref(), &ws_id)?;
            let empty_vec: Vec<String> = Vec::new();
            let mut inserted = Vec::with_capacity(planned.len());

            for (id, name, ua, tz, assigned_proxy, fp) in &planned {
                db.browsers()
                    .create_browser_record(&CreateBrowserRecord {
                        id,
                        workspace_id: &ws_id,
                        name,
                        group_name: Some(&group_name),
                        tags: Some(&tags),
                        user_agent: ua.as_deref(),
                        timezone: tz.as_deref(),
                        proxy: assigned_proxy.as_deref(),
                        proxy_id: proxy_id.as_deref(),
                        extensions: Some(&extensions),
                        fingerprint_config: Some(fp),
                        startup_flags: Some(&empty_vec),
                        startup_urls: Some(&startup_urls),
                        runtime_version: runtime_version.as_deref(),
                    })
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))?;

                if let Some(rec) = db
                    .browsers()
                    .get_browser(id)
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                {
                    inserted.push(rec);
                }
            }

            let settings = db.settings().get_settings().unwrap_or_default();
            Ok((inserted, settings, ws_id))
        })
        .await?;

    let created: Vec<BrowserResponse> = records
        .into_iter()
        .map(|b| build_browser_response(b, &settings, false, None, None, &state.config.data_dir))
        .collect();
    let count = created.len();

    emit_browser_event(
        &state,
        "batch_created",
        "batch",
        &workspace_id,
        Some(json!({ "count": count })),
    );

    Ok(Json(BatchCreateBrowsersResponse {
        success: true,
        count,
        created,
    }))
}

#[utoipa::path(
    tag = "Browsers",
    put,
    path = "/api/v1/browsers/{id}",
    operation_id = "update_browser",
    summary = "Update a browser profile",
    description = "Updates configuration and metadata of an existing browser profile by ID.",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier")
    ),
    request_body = UpdateBrowserRequest,
    responses(
        (status = 200, description = "Browser profile updated successfully", body = UpdateBrowserResponse),
        (status = 400, description = "Invalid browser ID, blank name, or invalid proxy", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Browser profile not found", body = crate::core::error::ApiErrorResponse),
        (status = 500, description = "Database update error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn update_browser(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<UpdateBrowserRequest>,
) -> Result<Json<UpdateBrowserResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }
    let name = validate_name(req.name.as_deref().unwrap_or(""))?;
    let (_, proxy) = seal_validated_proxy(&state.config.data_dir, req.proxy.as_deref())?;
    let ua = trim_opt_str(req.user_agent.as_deref());
    let tz = trim_opt_str(req.timezone.as_deref());
    let grp = trim_opt_str(req.group_name.as_deref());
    let tags_opt = req.tags.as_deref().map(normalize_tags);
    let exts_opt = req.extensions.as_deref().map(normalize_extensions);
    let flags_opt = match req.startup_flags.as_deref() {
        Some(f) => Some(sanitize_startup_flags(f)?),
        None => None,
    };
    let urls_opt = normalize_startup_urls(req.startup_urls);
    let runtime_version = trim_opt_str(req.runtime_version.as_deref());
    let proxy_id = validate_optional_proxy_id(req.proxy_id.as_deref())?;
    let (ua, fp_opt) = apply_preset_config(req.preset.as_deref(), ua, req.fingerprint_config)?;

    let id_clone = id.clone();
    let (updated, settings) = state
        .db
        .write(move |db| {
            let Some(existing) = db
                .browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
            else {
                return Err(ApiError::NotFound(format!(
                    "Browser '{}' not found",
                    id_clone
                )));
            };
            validate_proxy_in_workspace(db, proxy_id.as_deref(), &existing.workspace_id)?;

            db.browsers()
                .patch_browser(
                    &id_clone,
                    &PatchBrowserRecord {
                        name: Some(&name),
                        group_name: grp.as_deref().map(Some),
                        tags: tags_opt.as_deref(),
                        user_agent: Some(ua.as_deref()),
                        timezone: Some(tz.as_deref()),
                        proxy: Some(proxy.as_deref()),
                        proxy_id: Some(proxy_id.as_deref()),
                        extensions: exts_opt.as_deref(),
                        fingerprint_config: fp_opt.as_ref(),
                        startup_flags: flags_opt.as_deref(),
                        startup_urls: urls_opt.as_deref(),
                        runtime_version: Some(runtime_version.as_deref()),
                    },
                )
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;

            let record = db
                .browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            let settings = db.settings().get_settings().unwrap_or_default();
            Ok((record, settings))
        })
        .await?;

    let workspace_id = updated
        .as_ref()
        .map(|b| b.workspace_id.as_str())
        .unwrap_or_default()
        .to_string();
    emit_browser_event(&state, "update", &id, &workspace_id, None);
    let is_running = is_browser_running(&id).await;

    Ok(Json(UpdateBrowserResponse {
        success: true,
        message: "Browser updated".to_string(),
        browser: updated.map(|b| {
            build_browser_response(b, &settings, is_running, None, None, &state.config.data_dir)
        }),
    }))
}

struct PreparedBrowserPatch {
    name: Option<String>,
    group_name: Option<Option<String>>,
    tags: Option<Vec<String>>,
    user_agent: Option<Option<String>>,
    timezone: Option<Option<String>>,
    proxy: Option<Option<String>>,
    proxy_id: Option<Option<String>>,
    extensions: Option<Vec<String>>,
    preset_fp: Option<crate::infrastructure::db::FingerprintConfig>,
    startup_flags: Option<Vec<String>>,
    startup_urls: Option<Vec<String>>,
    runtime_version: Option<Option<String>>,
}

impl PreparedBrowserPatch {
    fn from_request(data_dir: &str, req: PatchBrowserRequest) -> Result<Self, ApiError> {
        let name = match req.name {
            Some(ref raw) => Some(validate_name(raw)?),
            None => None,
        };
        let proxy = match req.proxy {
            None => None,
            Some(None) => Some(None),
            Some(Some(ref raw)) => Some(seal_validated_proxy(data_dir, Some(raw))?.1),
        };
        let startup_flags = match req.startup_flags {
            Some(ref raw) => Some(sanitize_startup_flags(raw)?),
            None => None,
        };
        let tags = req.tags.as_deref().map(normalize_tags);
        let extensions = req.extensions.as_deref().map(normalize_extensions);
        let ua_owned = trim_patch_opt_str(req.user_agent);
        let timezone = trim_patch_opt_str(req.timezone);
        let group_name = trim_patch_opt_str(req.group_name);
        let proxy_id = trim_patch_opt_str(req.proxy_id);
        let runtime_version = trim_patch_opt_str(req.runtime_version);
        let startup_urls = normalize_startup_urls(req.startup_urls);
        let (preset_ua, preset_fp) = apply_preset_config(
            req.preset.as_deref(),
            ua_owned.clone().flatten(),
            req.fingerprint_config,
        )?;
        let user_agent = if req.preset.is_some() {
            Some(preset_ua)
        } else {
            ua_owned
        };
        Ok(Self {
            name,
            group_name,
            tags,
            user_agent,
            timezone,
            proxy,
            proxy_id,
            extensions,
            preset_fp,
            startup_flags,
            startup_urls,
            runtime_version,
        })
    }
}

fn merge_batch_tags(
    existing: &[String],
    incoming: Option<&[String]>,
    mode: BatchTagsMode,
) -> Option<Vec<String>> {
    let items = incoming?;
    let merged = match mode {
        BatchTagsMode::Replace => items.to_vec(),
        BatchTagsMode::Append => {
            let mut combined = existing.to_vec();
            for tag in items {
                if !combined.iter().any(|t| t == tag) {
                    combined.push(tag.clone());
                }
            }
            combined
        }
        BatchTagsMode::Remove => existing
            .iter()
            .filter(|tag| !items.iter().any(|r| r == *tag))
            .cloned()
            .collect(),
    };
    Some(merged)
}

fn apply_prepared_patch_in_db(
    db: &crate::infrastructure::db::OperonDb,
    id: &str,
    prepared: &PreparedBrowserPatch,
    tags_mode: BatchTagsMode,
) -> Result<Option<crate::infrastructure::db::Browser>, ApiError> {
    let Some(existing) = db
        .browsers()
        .get_browser(id)
        .map_err(|e| ApiError::DatabaseError(e.to_string()))?
    else {
        return Ok(None);
    };

    if let Some(Some(ref pid)) = prepared.proxy_id {
        validate_proxy_in_workspace(db, Some(pid), &existing.workspace_id)?;
    }

    let merged_fp = match prepared.preset_fp.as_ref() {
        Some(incoming) => Some(merge_fingerprint_config(
            &existing.fingerprint_config,
            incoming.clone(),
        )?),
        None => None,
    };
    let next_tags = merge_batch_tags(&existing.tags, prepared.tags.as_deref(), tags_mode);

    db.browsers()
        .patch_browser(
            id,
            &PatchBrowserRecord {
                name: prepared.name.as_deref(),
                group_name: prepared.group_name.as_ref().map(|o| o.as_deref()),
                tags: next_tags.as_deref(),
                user_agent: prepared.user_agent.as_ref().map(|o| o.as_deref()),
                timezone: prepared.timezone.as_ref().map(|o| o.as_deref()),
                proxy: prepared.proxy.as_ref().map(|o| o.as_deref()),
                proxy_id: prepared.proxy_id.as_ref().map(|o| o.as_deref()),
                extensions: prepared.extensions.as_deref(),
                fingerprint_config: merged_fp.as_ref(),
                startup_flags: prepared.startup_flags.as_deref(),
                startup_urls: prepared.startup_urls.as_deref(),
                runtime_version: prepared.runtime_version.as_ref().map(|o| o.as_deref()),
            },
        )
        .map_err(|e| ApiError::DatabaseError(e.to_string()))?;

    let updated = db
        .browsers()
        .get_browser(id)
        .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
    Ok(updated)
}

#[utoipa::path(
    tag = "Browsers",
    patch,
    path = "/api/v1/browsers/{id}",
    operation_id = "patch_browser",
    summary = "Partially update a browser profile",
    description = "Updates only provided fields while preserving omitted configuration.",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier")
    ),
    request_body = PatchBrowserRequest,
    responses(
        (status = 200, description = "Browser profile patched successfully", body = BrowserResponse),
        (status = 400, description = "Invalid browser ID, name, proxy, or startup flags", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Browser profile not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn patch_browser(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<PatchBrowserRequest>,
) -> Result<Json<BrowserResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    let prepared = PreparedBrowserPatch::from_request(&state.config.data_dir, req)?;
    let id_clone = id.clone();
    let (updated, settings) = state
        .db
        .write(move |db| {
            let record =
                apply_prepared_patch_in_db(db, &id_clone, &prepared, BatchTagsMode::Replace)?
                    .ok_or_else(|| {
                        ApiError::NotFound(format!("Browser '{}' not found", id_clone))
                    })?;
            let settings = db.settings().get_settings().unwrap_or_default();
            Ok((record, settings))
        })
        .await?;

    emit_browser_event(&state, "update", &updated.id, &updated.workspace_id, None);
    let is_running = is_browser_running(&id).await;
    let sess = crate::core::browser::manager::browser_sessions()
        .read()
        .await
        .get(&id)
        .cloned();

    Ok(Json(build_browser_response(
        updated,
        &settings,
        is_running,
        sess.as_ref(),
        None,
        &state.config.data_dir,
    )))
}

#[derive(Deserialize, IntoParams, Default)]
pub struct DeleteBrowserQuery {
    /// If true, forcefully stops running session before deleting the profile
    pub force: Option<bool>,
    /// If true, permanently removes profile and disk sandbox instead of moving to Trash
    pub permanent: Option<bool>,
}

async fn perform_delete_browser(
    state: &AppState,
    id: &str,
    force: bool,
    permanent: bool,
) -> Result<String, ApiError> {
    if !is_valid_id(id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    let id_for_read = id.to_string();
    let profile = state
        .db
        .read(move |db| {
            db.browsers()
                .get_browser_including_trashed(&id_for_read)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Browser '{}' not found", id_for_read)))
        })
        .await?;

    if is_browser_running(id).await {
        if !force {
            return Err(ApiError::Conflict(format!(
                "Browser '{}' is currently running. Stop it first or pass force=true",
                id
            )));
        }
        let pid = { browser_registry().read().await.get(id).copied() };
        crate::core::browser::manager::kill_browser_processes(id, pid).await;
        browser_registry().write().await.remove(id);
        crate::core::browser::manager::browser_sessions()
            .write()
            .await
            .remove(id);
        connected_browsers().write().await.remove(id);
        crate::core::browser::admission::release_grid_slot(id).await;
        let _ = state
            .tx
            .send(json!({ "type": "browser_stopped", "id": id }).to_string());
    }

    let effectively_permanent = permanent || profile.deleted_at.is_some();
    let id_for_write = id.to_string();
    let ws_for_write = profile.workspace_id.clone();
    let settings_updated = state
        .db
        .write(move |db| {
            if effectively_permanent {
                db.browsers()
                    .delete_browser_checked(&id_for_write)
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            } else {
                db.browsers()
                    .soft_delete_browser(&id_for_write)
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            }

            let mut cleared_default = false;
            if let Ok(mut settings) = db.settings().get_settings()
                && settings.get_default_profile_for(&ws_for_write) == Some(id_for_write.as_str())
            {
                settings.set_default_profile_for(&ws_for_write, None);
                let _ = db.settings().save_settings(&settings);
                cleared_default = true;
            }
            Ok(cleared_default)
        })
        .await?;

    if settings_updated {
        let _ = state.tx.send(
            json!({
                "type": "settings_updated",
                "workspaceId": profile.workspace_id,
                "default_profile_id": serde_json::Value::Null
            })
            .to_string(),
        );
    }

    if effectively_permanent {
        cleanup_profile_disk(id, &state.config.data_dir).await;
    }
    emit_browser_event(
        state,
        if effectively_permanent {
            "delete"
        } else {
            "trash"
        },
        id,
        &profile.workspace_id,
        None,
    );
    Ok(profile.workspace_id)
}

#[utoipa::path(
    tag = "Browsers",
    delete,
    path = "/api/v1/browsers/{id}",
    operation_id = "delete_browser",
    summary = "Delete a browser profile (soft-delete to Trash by default)",
    description = "Moves a browser profile to Trash by default; pass permanent=true to permanently erase SQLite rows and disk sandboxes.",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier"),
        DeleteBrowserQuery
    ),
    responses(
        (status = 200, description = "Browser profile deleted or moved to Trash", body = DeleteBrowserResponse),
        (status = 400, description = "Invalid browser ID", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Browser profile not found", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Browser session is currently active", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn delete_browser(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<DeleteBrowserQuery>,
) -> Result<Json<DeleteBrowserResponse>, ApiError> {
    let permanent = query.permanent.unwrap_or(false);
    perform_delete_browser(&state, &id, query.force.unwrap_or(false), permanent).await?;
    Ok(Json(DeleteBrowserResponse {
        success: true,
        message: if permanent {
            "Browser deleted permanently".to_string()
        } else {
            "Browser moved to Trash".to_string()
        },
    }))
}

#[utoipa::path(
    tag = "Browsers",
    get,
    path = "/api/v1/browsers/{id}",
    operation_id = "get_browser_detail",
    summary = "Get browser profile details",
    description = "Retrieves full configuration details, live session info, and disk size for a specific browser profile.",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier")
    ),
    responses(
        (status = 200, description = "Browser profile details", body = BrowserResponse),
        (status = 400, description = "Invalid browser ID", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Browser profile not found", body = crate::core::error::ApiErrorResponse),
        (status = 500, description = "Database query error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn get_browser_detail(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<BrowserResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    let id_clone = id.clone();
    let (browser_opt, settings, latest_log) = state
        .db
        .read(move |db| {
            let b = db
                .browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            let settings = db.settings().get_settings().unwrap_or_default();
            let latest_log = db
                .browsers()
                .list_browser_activity(&id_clone, 1)
                .ok()
                .and_then(|mut list| list.drain(..).next());
            Ok((b, settings, latest_log))
        })
        .await?;

    let Some(p) = browser_opt else {
        return Err(ApiError::NotFound(format!("Browser '{id}' not found")));
    };

    let is_running = is_browser_running(&p.id).await;
    let sess = crate::core::browser::manager::browser_sessions()
        .read()
        .await
        .get(&p.id)
        .cloned();
    let base_rel = get_browsers_base_path(&state.config.data_dir).await;
    let legacy_dir = std::path::PathBuf::from(&state.config.data_dir)
        .join(&base_rel)
        .join(&p.id);
    let ssot_dir = browser::BrowserProfile::default_profiles_dir().join(&p.id);
    let disk_size = dir_size_bytes(&legacy_dir).saturating_add(dir_size_bytes(&ssot_dir));

    let mut resp = build_browser_response(
        p,
        &settings,
        is_running,
        sess.as_ref(),
        Some(disk_size),
        &state.config.data_dir,
    );
    apply_persisted_last_activity(&mut resp, latest_log.as_ref());
    enrich_live_activity(&state, &mut resp).await;

    Ok(Json(resp))
}

#[derive(Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct CloneBrowserRequest {
    pub new_id: Option<String>,
    pub name: Option<String>,
    pub target_workspace_id: Option<String>,
    pub preserve_seed: Option<bool>,
    pub copy_storage: Option<bool>,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/clone",
    operation_id = "clone_browser",
    summary = "Duplicate or copy browser profile",
    description = "Clones profile metadata (with a fresh fingerprint seed by default) into the same or another workspace.",
    params(
        ("id" = String, Path, description = "Source browser profile identifier")
    ),
    request_body = CloneBrowserRequest,
    responses(
        (status = 200, description = "Cloned browser profile", body = BrowserResponse),
        (status = 400, description = "Invalid browser ID or target workspace", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Source browser profile not found", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Target ID exists or source is running while copyStorage requested", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn clone_browser(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<CloneBrowserRequest>,
) -> Result<Json<BrowserResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    let id_clone = id.clone();
    let source = state
        .db
        .read(move |db| {
            db.browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Browser '{}' not found", id_clone)))
        })
        .await?;

    if req.copy_storage.unwrap_or(false) && is_browser_running(&id).await {
        return Err(ApiError::Conflict(format!(
            "Stop browser '{}' before cloning its session storage",
            id
        )));
    }

    let target_workspace = match validate_optional_workspace_id(req.target_workspace_id.as_deref())?
    {
        Some(t) => t,
        None => source.workspace_id.clone(),
    };
    let clone_id = match req
        .new_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(custom) => custom.to_string(),
        None => format!(
            "{}_copy_{}",
            id,
            &uuid::Uuid::new_v4().simple().to_string()[..6]
        ),
    };
    if !is_valid_id(&clone_id) {
        return Err(ApiError::BadRequest(
            "Invalid target browser ID".to_string(),
        ));
    }
    let clone_name = match req.name {
        Some(ref raw) => validate_name(raw)?,
        None => format!("{} (Copy)", source.name),
    };

    let mut fp = source.fingerprint_config.clone();
    if !req.preserve_seed.unwrap_or(false) {
        fp.seed = Some(
            u32::from_le_bytes(
                uuid::Uuid::new_v4().as_bytes()[..4]
                    .try_into()
                    .unwrap_or([1, 2, 3, 4]),
            )
            .max(1000),
        );
    }

    let copy_storage = req.copy_storage.unwrap_or(false);
    let source_workspace = source.workspace_id.clone();
    let clone_id_write = clone_id.clone();
    let target_ws_write = target_workspace.clone();
    let (cloned, settings, resolved_target_ws) = state
        .db
        .write(move |db| {
            let ws_rec = db
                .workspaces()
                .get_workspace(&target_ws_write)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| {
                    ApiError::NotFound(format!("Workspace '{}' not found", target_ws_write))
                })?;

            if db
                .browsers()
                .get_browser(&clone_id_write)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .is_some()
            {
                return Err(ApiError::Conflict(format!(
                    "Browser '{}' already exists",
                    clone_id_write
                )));
            }

            let exts = source.extensions.unwrap_or_default();
            let cloned_proxy_id = if ws_rec.id == source_workspace {
                source.proxy_id.as_deref()
            } else {
                None
            };
            db.browsers()
                .create_browser_record(&CreateBrowserRecord {
                    id: &clone_id_write,
                    workspace_id: &ws_rec.id,
                    name: &clone_name,
                    group_name: source.group_name.as_deref(),
                    tags: Some(&source.tags),
                    user_agent: source.user_agent.as_deref(),
                    timezone: source.timezone.as_deref(),
                    proxy: source.proxy.as_deref(),
                    proxy_id: cloned_proxy_id,
                    extensions: Some(&exts),
                    fingerprint_config: Some(&fp),
                    startup_flags: Some(&source.startup_flags),
                    startup_urls: Some(&source.startup_urls),
                    runtime_version: source.runtime_version.as_deref(),
                })
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;

            let rec = db
                .browsers()
                .get_browser(&clone_id_write)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::DatabaseError("Cloned row missing".to_string()))?;
            let settings = db.settings().get_settings().unwrap_or_default();
            Ok((rec, settings, ws_rec.id))
        })
        .await?;

    if copy_storage {
        let base_rel = get_browsers_base_path(&state.config.data_dir).await;
        let data_src = std::path::PathBuf::from(&state.config.data_dir)
            .join(&base_rel)
            .join(&id);
        let ssot_src = browser::BrowserProfile::default_profiles_dir().join(&id);
        let src_opt = if data_src.is_dir() {
            Some(data_src)
        } else if ssot_src.is_dir() {
            Some(ssot_src)
        } else {
            None
        };

        if let Some(src_dir) = src_opt {
            let dst_dir = std::path::PathBuf::from(&state.config.data_dir)
                .join(&base_rel)
                .join(&clone_id);
            let dst_for_copy = dst_dir.clone();
            let copy_res = tokio::task::spawn_blocking(move || {
                copy_dir_recursive_skip_locks(&src_dir, &dst_for_copy)
            })
            .await;

            let failed = match copy_res {
                Ok(Ok(())) => None,
                Ok(Err(e)) => Some(format!("Failed to copy profile storage: {e}")),
                Err(e) => Some(format!("Profile storage copy task failed: {e}")),
            };
            if let Some(err_msg) = failed {
                let _ = tokio::fs::remove_dir_all(&dst_dir).await;
                let rollback_id = clone_id.clone();
                let _ = state
                    .db
                    .write(move |db| {
                        let _ = db.browsers().delete_browser_checked(&rollback_id);
                        Ok(())
                    })
                    .await;
                return Err(ApiError::Internal(err_msg));
            }
        }
    }

    emit_browser_event(&state, "create", &clone_id, &resolved_target_ws, None);
    Ok(Json(build_browser_response(
        cloned,
        &settings,
        false,
        None,
        None,
        &state.config.data_dir,
    )))
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MoveBrowserRequest {
    pub target_workspace_id: String,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/move",
    operation_id = "move_browser_workspace",
    summary = "Move browser profile across workspaces",
    description = "Reassigns a stopped browser profile to another workspace.",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier")
    ),
    request_body = MoveBrowserRequest,
    responses(
        (status = 200, description = "Browser moved to target workspace", body = BrowserResponse),
        (status = 400, description = "Invalid browser ID or target workspaceId", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Browser profile not found", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Cannot move a running browser profile", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn move_browser(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(req): Json<MoveBrowserRequest>,
) -> Result<Json<BrowserResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }
    if req.target_workspace_id.trim().is_empty() {
        return Err(ApiError::BadRequest(
            "targetWorkspaceId is required".to_string(),
        ));
    }
    let target_workspace = validate_optional_workspace_id(Some(&req.target_workspace_id))?
        .ok_or_else(|| ApiError::BadRequest("targetWorkspaceId is required".to_string()))?;

    if is_browser_running(&id).await {
        return Err(ApiError::Conflict(format!(
            "Stop browser '{}' before moving it to another workspace",
            id
        )));
    }

    let id_clone = id.clone();
    let target_ws_clone = target_workspace.clone();
    let (moved, old_workspace, resolved_target_ws, settings, unlinked_tasks) = state
        .db
        .write(move |db| {
            let target_ws_rec = db
                .workspaces()
                .get_workspace(&target_ws_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| {
                    ApiError::NotFound(format!("Workspace '{}' not found", target_ws_clone))
                })?;

            let existing = db
                .browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Browser '{}' not found", id_clone)))?;
            let old_workspace = existing.workspace_id.clone();

            db.browsers()
                .move_browser_workspace(&id_clone, &target_ws_rec.id)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;

            let unlinked_tasks = if old_workspace == target_ws_rec.id {
                0
            } else {
                db.tasks()
                    .unlink_browser_outside_workspace(&id_clone, &target_ws_rec.id)
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))?
            };

            let mut settings = db.settings().get_settings().unwrap_or_default();
            if old_workspace != target_ws_rec.id
                && settings.get_default_profile_for(&old_workspace) == Some(id_clone.as_str())
            {
                settings.set_default_profile_for(&old_workspace, None);
                let _ = db.settings().save_settings(&settings);
            }

            let updated = db
                .browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Browser '{}' not found", id_clone)))?;
            Ok((
                updated,
                old_workspace,
                target_ws_rec.id,
                settings,
                unlinked_tasks,
            ))
        })
        .await?;

    if unlinked_tasks > 0 {
        let _ = state.tx.send(
            json!({
                "type": "task_changed",
                "action": "unlink_on_move",
                "browserId": id,
            })
            .to_string(),
        );
    }
    emit_browser_event(
        &state,
        "move",
        &id,
        &resolved_target_ws,
        Some(json!({ "sourceWorkspaceId": old_workspace })),
    );
    Ok(Json(build_browser_response(
        moved,
        &settings,
        false,
        None,
        None,
        &state.config.data_dir,
    )))
}

#[derive(Serialize, Deserialize, ToSchema, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UnbindBrowserResponse {
    pub success: bool,
    pub message: String,
    pub id: String,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/unbind",
    operation_id = "unbind_browser",
    summary = "Reset local session lock state for a browser profile",
    description = "Clears stale local session lock metadata after ensuring the profile is stopped.",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier")
    ),
    responses(
        (status = 200, description = "Profile lease unbound", body = UnbindBrowserResponse),
        (status = 400, description = "Invalid browser ID", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Browser profile not found", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Cannot unbind an actively running browser session", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn unbind_browser(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<UnbindBrowserResponse>, ApiError> {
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

    if is_browser_running(&id).await {
        return Err(ApiError::Conflict(format!(
            "Stop browser '{}' before unbinding its device lease",
            id
        )));
    }

    emit_browser_event(&state, "unbind", &id, &profile.workspace_id, None);

    Ok(Json(UnbindBrowserResponse {
        success: true,
        message: format!("Unbound local lease state for '{}'", id),
        id,
    }))
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SetDefaultBrowserResponse {
    pub success: bool,
    pub message: String,
    pub workspace_id: String,
    pub default_profile_id: String,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/set-default",
    operation_id = "set_default_browser",
    summary = "Set default browser profile for its workspace",
    description = "Updates per-workspace default browser profile in daemon settings.",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier")
    ),
    responses(
        (status = 200, description = "Default browser updated successfully", body = SetDefaultBrowserResponse),
        (status = 400, description = "Invalid browser ID", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Browser profile not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn set_default_browser(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<SetDefaultBrowserResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    let id_clone = id.clone();
    let workspace_id = state
        .db
        .write(move |db| {
            let existing = db
                .browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;

            let workspace_id = match existing {
                Some(b) => b.workspace_id,
                None if id_clone == "default" => db
                    .workspaces()
                    .get_active_workspace_id()
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))?,
                None => {
                    return Err(ApiError::NotFound(format!(
                        "Browser profile '{}' not found",
                        id_clone
                    )));
                }
            };

            let mut settings = db.settings().get_settings().unwrap_or_default();
            settings.set_default_profile_for(&workspace_id, Some(id_clone));
            db.settings()
                .save_settings(&settings)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            Ok(workspace_id)
        })
        .await?;

    let _ = state.tx.send(
        json!({
            "type": "settings_updated",
            "workspaceId": workspace_id,
            "default_profile_id": id
        })
        .to_string(),
    );

    Ok(Json(SetDefaultBrowserResponse {
        success: true,
        message: format!("Profile '{}' set as default browser", id),
        workspace_id,
        default_profile_id: id,
    }))
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BatchDeleteBrowsersRequest {
    pub ids: Vec<String>,
    #[serde(default)]
    pub force: Option<bool>,
    #[serde(default)]
    pub permanent: Option<bool>,
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BatchDeleteFailure {
    pub id: String,
    pub reason: String,
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BatchDeleteBrowsersResponse {
    pub deleted: Vec<String>,
    pub skipped: Vec<BatchDeleteFailure>,
    pub errors: Vec<BatchDeleteFailure>,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/batch/delete",
    operation_id = "batch_delete_browsers",
    summary = "Batch delete multiple browser profiles",
    description = "Deletes multiple profiles with per-ID result reporting (skipping running profiles unless force=true).",
    request_body = BatchDeleteBrowsersRequest,
    responses(
        (status = 200, description = "Batch delete summary", body = BatchDeleteBrowsersResponse)
    )
)]
pub async fn batch_delete_browsers(
    State(state): State<AppState>,
    Json(req): Json<BatchDeleteBrowsersRequest>,
) -> Json<BatchDeleteBrowsersResponse> {
    let force = req.force.unwrap_or(false);
    let permanent = req.permanent.unwrap_or(false);
    let mut deleted = Vec::new();
    let mut skipped = Vec::new();
    let mut errors = Vec::new();

    for id in req.ids {
        match perform_delete_browser(&state, &id, force, permanent).await {
            Ok(_) => deleted.push(id),
            Err(ApiError::Conflict(reason)) => skipped.push(BatchDeleteFailure { id, reason }),
            Err(ApiError::NotFound(reason)) => skipped.push(BatchDeleteFailure { id, reason }),
            Err(e) => errors.push(BatchDeleteFailure {
                id,
                reason: e.to_string(),
            }),
        }
    }

    Json(BatchDeleteBrowsersResponse {
        deleted,
        skipped,
        errors,
    })
}

const MAX_BATCH_PATCH_IDS: usize = 500;

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum BatchTagsMode {
    #[default]
    Replace,
    Append,
    Remove,
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BatchPatchBrowsersRequest {
    pub ids: Vec<String>,
    #[serde(default)]
    pub tags_mode: BatchTagsMode,
    pub patch: PatchBrowserRequest,
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BatchPatchBrowsersResponse {
    pub updated: Vec<BrowserResponse>,
    pub skipped: Vec<BatchDeleteFailure>,
    pub errors: Vec<BatchDeleteFailure>,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/batch/patch",
    operation_id = "batch_patch_browsers",
    summary = "Batch partially update multiple browser profiles",
    description = "Applies a validated partial patch to multiple profiles inside one SQLite write transaction while preserving omitted fields.",
    request_body = BatchPatchBrowsersRequest,
    responses(
        (status = 200, description = "Batch patch summary", body = BatchPatchBrowsersResponse),
        (status = 400, description = "Invalid batch size or patch fields", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn batch_patch_browsers(
    State(state): State<AppState>,
    Json(req): Json<BatchPatchBrowsersRequest>,
) -> Result<Json<BatchPatchBrowsersResponse>, ApiError> {
    if req.ids.is_empty() || req.ids.len() > MAX_BATCH_PATCH_IDS {
        return Err(ApiError::BadRequest(format!(
            "Batch patch requires between 1 and {} profile IDs",
            MAX_BATCH_PATCH_IDS
        )));
    }

    let prepared = PreparedBrowserPatch::from_request(&state.config.data_dir, req.patch)?;
    let tags_mode = req.tags_mode;

    let mut seen = std::collections::HashSet::new();
    let mut unique_ids = Vec::with_capacity(req.ids.len());
    for raw_id in req.ids {
        if seen.insert(raw_id.clone()) {
            unique_ids.push(raw_id);
        }
    }

    let (records, mut skipped, errors, settings) = state
        .db
        .write(move |db| {
            let mut updated_records = Vec::new();
            let mut skipped_list = Vec::new();
            let mut error_list = Vec::new();
            let settings = db.settings().get_settings().unwrap_or_default();

            for id in unique_ids {
                if !is_valid_id(&id) {
                    skipped_list.push(BatchDeleteFailure {
                        id,
                        reason: "Invalid browser ID".to_string(),
                    });
                    continue;
                }
                match apply_prepared_patch_in_db(db, &id, &prepared, tags_mode) {
                    Ok(Some(rec)) => updated_records.push(rec),
                    Ok(None) => skipped_list.push(BatchDeleteFailure {
                        reason: format!("Browser '{}' not found", id),
                        id,
                    }),
                    Err(e) => error_list.push(BatchDeleteFailure {
                        id,
                        reason: e.to_string(),
                    }),
                }
            }
            Ok((updated_records, skipped_list, error_list, settings))
        })
        .await?;

    let registry_snapshot = browser_registry().read().await.clone();
    let connected_snapshot = connected_browsers().read().await.clone();
    let sessions_snapshot = crate::core::browser::manager::browser_sessions()
        .read()
        .await
        .clone();

    let mut sys = sysinfo::System::new();
    sys.refresh_processes(sysinfo::ProcessesToUpdate::All, false);

    let mut updated = Vec::with_capacity(records.len());
    for rec in records {
        emit_browser_event(&state, "update", &rec.id, &rec.workspace_id, None);
        let is_running = registry_snapshot
            .get(&rec.id)
            .is_some_and(|&pid| sys.process(sysinfo::Pid::from_u32(pid)).is_some())
            || connected_snapshot.contains(&rec.id);
        let sess = sessions_snapshot.get(&rec.id);
        updated.push(build_browser_response(
            rec,
            &settings,
            is_running,
            sess,
            None,
            &state.config.data_dir,
        ));
    }

    skipped.shrink_to_fit();
    Ok(Json(BatchPatchBrowsersResponse {
        updated,
        skipped,
        errors,
    }))
}

#[derive(Deserialize, IntoParams, Default)]
#[serde(rename_all = "camelCase")]
pub struct GetBrowserActivityQuery {
    #[param(example = 50)]
    pub limit: Option<usize>,
}

#[derive(Deserialize, IntoParams, Default)]
#[serde(rename_all = "camelCase")]
pub struct ListWorkspaceBrowserActivityQuery {
    pub workspace_id: Option<String>,
    pub browser_id: Option<String>,
    pub event_type: Option<String>,
    #[param(example = 500)]
    pub limit: Option<usize>,
}

#[derive(Deserialize, IntoParams, Default)]
#[serde(rename_all = "camelCase")]
pub struct ClearWorkspaceBrowserActivityQuery {
    pub workspace_id: Option<String>,
    pub browser_id: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct BatchDeleteBrowserActivityRequest {
    pub ids: Vec<i64>,
}

async fn refresh_live_page_activity_for_profile(state: &AppState, browser_id: &str) {
    if !is_browser_running(browser_id).await {
        return;
    }
    let sess = crate::core::browser::manager::browser_sessions()
        .read()
        .await
        .get(browser_id)
        .cloned();
    if let Some(port) = sess.map(|s| s.debugging_port).filter(|&p| p > 0)
        && let Ok(targets) = browser::CdpConnection::list_page_targets(port).await
    {
        let preferred = targets
            .iter()
            .find(|t| {
                t.url
                    .as_deref()
                    .is_some_and(|u| u.starts_with("http://") || u.starts_with("https://"))
            })
            .or_else(|| {
                targets.iter().find(|t| {
                    t.url
                        .as_deref()
                        .is_some_and(|u| !u.starts_with("devtools://"))
                })
            })
            .or_else(|| targets.first());
        if let Some(target) = preferred {
            let bid = browser_id.to_string();
            let url_clone = target.url.clone();
            let title_clone = target.title.clone();
            let tabs = Some(targets.len());
            let _ = state
                .db
                .write(move |db| {
                    let _ = db.browsers().record_live_page_activity(
                        &bid,
                        url_clone.as_deref(),
                        title_clone.as_deref(),
                        tabs,
                    );
                    Ok(())
                })
                .await;
        }
    }
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BrowserActivityListResponse {
    pub items: Vec<BrowserActivityLog>,
    pub total: usize,
}

#[derive(Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClearBrowserActivityResponse {
    pub success: bool,
    pub deleted: usize,
}

#[utoipa::path(
    tag = "Browsers",
    get,
    path = "/api/v1/browsers/{id}/activity",
    operation_id = "list_browser_activity",
    summary = "List collected activity logs for a browser profile",
    description = "Returns collected page visits, session start/stop lifecycle events, and inspection logs for the browser profile (newest first).",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier"),
        GetBrowserActivityQuery
    ),
    responses(
        (status = 200, description = "Collected browser activity logs", body = BrowserActivityListResponse),
        (status = 400, description = "Invalid browser ID", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Browser profile not found", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn list_browser_activity(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Query(query): Query<GetBrowserActivityQuery>,
) -> Result<Json<BrowserActivityListResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    let id_clone = id.clone();
    let profile_opt = state
        .db
        .read(move |db| {
            db.browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;
    let Some(profile) = profile_opt else {
        return Err(ApiError::NotFound(format!("Browser '{id}' not found")));
    };

    refresh_live_page_activity_for_profile(&state, &profile.id).await;

    let limit = query
        .limit
        .unwrap_or(MAX_BROWSER_ACTIVITY_LOGS_PER_PROFILE)
        .clamp(1, MAX_BROWSER_ACTIVITY_LOGS_PER_PROFILE);
    let id_for_list = id.clone();
    let items = state
        .db
        .read(move |db| {
            db.browsers()
                .list_browser_activity(&id_for_list, limit)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;
    let total = items.len();
    Ok(Json(BrowserActivityListResponse { items, total }))
}

#[utoipa::path(
    tag = "Browsers",
    get,
    path = "/api/v1/browsers/activity",
    operation_id = "list_workspace_browser_activity",
    summary = "List collected activity logs across browser profiles in a workspace",
    description = "Returns collected page visits, session start/stop lifecycle events, and stealth check logs across matching profiles (newest first).",
    params(ListWorkspaceBrowserActivityQuery),
    responses(
        (status = 200, description = "Workspace browser activity logs", body = BrowserActivityListResponse),
        (status = 400, description = "Invalid filter ID", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn list_workspace_browser_activity(
    State(state): State<AppState>,
    Query(query): Query<ListWorkspaceBrowserActivityQuery>,
) -> Result<Json<BrowserActivityListResponse>, ApiError> {
    if let Some(ws) = query
        .workspace_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && !is_valid_id(ws)
    {
        return Err(ApiError::BadRequest("Invalid workspace ID".to_string()));
    }
    if let Some(bid) = query
        .browser_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && !is_valid_id(bid)
    {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    // Refresh live CDP page targets for active sessions so opening/refreshing Activity tab stays current.
    let active_ids: Vec<String> = {
        let sessions = crate::core::browser::manager::browser_sessions()
            .read()
            .await;
        sessions.keys().cloned().collect()
    };
    for bid in active_ids {
        if let Some(filter_bid) = query
            .browser_id
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && bid != filter_bid
        {
            continue;
        }
        refresh_live_page_activity_for_profile(&state, &bid).await;
    }

    let limit = query.limit.unwrap_or(500).clamp(1, 2000);
    let ws = query.workspace_id;
    let bid = query.browser_id;
    let et = query.event_type;
    let items = state
        .db
        .read(move |db| {
            db.browsers()
                .list_workspace_browser_activity(
                    ws.as_deref(),
                    bid.as_deref(),
                    et.as_deref(),
                    limit,
                )
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;
    let total = items.len();
    Ok(Json(BrowserActivityListResponse { items, total }))
}

#[utoipa::path(
    tag = "Browsers",
    delete,
    path = "/api/v1/browsers/activity",
    operation_id = "clear_workspace_browser_activity",
    summary = "Clear collected activity logs across a workspace or profile",
    params(ClearWorkspaceBrowserActivityQuery),
    responses(
        (status = 200, description = "Cleared browser activity logs", body = ClearBrowserActivityResponse),
        (status = 400, description = "Invalid workspace or browser ID", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn clear_workspace_browser_activity(
    State(state): State<AppState>,
    Query(query): Query<ClearWorkspaceBrowserActivityQuery>,
) -> Result<Json<ClearBrowserActivityResponse>, ApiError> {
    if let Some(ws) = query
        .workspace_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        && !is_valid_id(ws)
    {
        return Err(ApiError::BadRequest("Invalid workspace ID".to_string()));
    }
    if let Some(bid) = query
        .browser_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if !is_valid_id(bid) {
            return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
        }
        let bid_owned = bid.to_string();
        let deleted = state
            .db
            .write(move |db| {
                db.browsers()
                    .clear_browser_activity(&bid_owned)
                    .map_err(|e| ApiError::DatabaseError(e.to_string()))
            })
            .await?;
        return Ok(Json(ClearBrowserActivityResponse {
            success: true,
            deleted,
        }));
    }

    let ws_owned = query.workspace_id;
    let deleted = state
        .db
        .write(move |db| {
            db.browsers()
                .clear_workspace_browser_activity(ws_owned.as_deref())
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;
    Ok(Json(ClearBrowserActivityResponse {
        success: true,
        deleted,
    }))
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/activity/batch/delete",
    operation_id = "batch_delete_browser_activity",
    summary = "Delete selected browser activity log rows by ID",
    request_body = BatchDeleteBrowserActivityRequest,
    responses(
        (status = 200, description = "Deleted selected activity logs", body = ClearBrowserActivityResponse)
    )
)]
pub async fn batch_delete_browser_activity(
    State(state): State<AppState>,
    Json(req): Json<BatchDeleteBrowserActivityRequest>,
) -> Result<Json<ClearBrowserActivityResponse>, ApiError> {
    let ids = req.ids;
    let deleted = state
        .db
        .write(move |db| {
            db.browsers()
                .delete_browser_activity_logs(&ids)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;
    Ok(Json(ClearBrowserActivityResponse {
        success: true,
        deleted,
    }))
}

#[utoipa::path(
    tag = "Browsers",
    delete,
    path = "/api/v1/browsers/{id}/activity",
    operation_id = "clear_browser_activity",
    summary = "Clear collected activity logs for a browser profile",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier")
    ),
    responses(
        (status = 200, description = "Cleared browser activity logs", body = ClearBrowserActivityResponse),
        (status = 400, description = "Invalid browser ID", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn clear_browser_activity(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<ClearBrowserActivityResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }
    let id_clone = id.clone();
    let deleted = state
        .db
        .write(move |db| {
            db.browsers()
                .clear_browser_activity(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;
    Ok(Json(ClearBrowserActivityResponse {
        success: true,
        deleted,
    }))
}
