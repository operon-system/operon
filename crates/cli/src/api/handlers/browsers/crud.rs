use super::mutations::{
    BatchTagsMode, PreparedBrowserPatch, apply_prepared_patch_in_db, normalize_startup_urls,
    perform_delete_browser, resolve_profile_fingerprint_and_locale, seal_validated_proxy,
    trim_opt_str, validate_optional_proxy_id, validate_proxy_in_workspace,
};
use super::types::{
    BrowserResponse, CreateBrowserRequest, CreateBrowserResponse, DeleteBrowserResponse,
    PatchBrowserRequest, UpdateBrowserRequest, UpdateBrowserResponse,
    apply_persisted_last_activity, build_browser_response_async,
    build_browser_response_with_context, dir_size_bytes, emit_browser_event, enrich_live_activity,
    is_browser_running,
};
use crate::AppState;
use crate::core::browser::archive::get_browsers_base_path;
use crate::core::browser::manager::browser_registry;
use crate::core::browser::profile_config::{
    apply_preset_config, is_valid_id, normalize_extensions, normalize_tags,
    resolve_workspace_id_in_db, sanitize_startup_flags, validate_name,
    validate_optional_workspace_id,
};
use crate::core::error::ApiError;
use crate::infrastructure::db::{BrowserListQuery, CreateBrowserRecord, PatchBrowserRecord};
use axum::extract::{Json, Path, Query, State};
use browser::connected_browsers;
use serde::Deserialize;
use utoipa::IntoParams;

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

    let running_browsers = connected_browsers().read().await.clone();
    let running_registry = browser_registry().read().await.clone();
    let running_sessions = crate::core::browser::manager::browser_sessions()
        .read()
        .await
        .clone();

    let is_running_filter = query
        .status
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("running"));
    let is_stopped_filter = query
        .status
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("stopped"));

    let mut running_id_set = running_browsers.clone();
    running_id_set.extend(running_registry.keys().cloned());
    let active_running_ids: Vec<String> = running_id_set.into_iter().collect();

    if is_running_filter && active_running_ids.is_empty() {
        return Ok(Json(Vec::new()));
    }

    // Push down status predicates into SQLite when the running set fits safely within SQLite's
    // parameter cap so LIMIT/OFFSET pagination executes inside the query.
    const MAX_SQL_STATUS_ID_PUSHDOWN: usize = 500;
    let pushdown_include =
        is_running_filter && active_running_ids.len() <= MAX_SQL_STATUS_ID_PUSHDOWN;
    let pushdown_exclude =
        is_stopped_filter && active_running_ids.len() <= MAX_SQL_STATUS_ID_PUSHDOWN;
    let post_filter_status = query.status.is_some() && !pushdown_include && !pushdown_exclude;

    let limit = if post_filter_status {
        None
    } else {
        query.limit
    };
    let offset = if post_filter_status {
        None
    } else {
        query.offset
    };
    let search = query.search.clone();
    let has_proxy = query.has_proxy;
    let group = query.group.clone();
    let platform = query.platform.clone();
    let source = query.source.clone();

    let ws_for_db = workspace_filter.clone();
    let running_ids_for_db = active_running_ids;
    let (browsers, settings, latest_activities, mut session_checks_map) = state
        .db
        .read(move |db| {
            let include_ids = pushdown_include.then_some(running_ids_for_db.as_slice());
            let exclude_ids = pushdown_exclude.then_some(running_ids_for_db.as_slice());
            let rows = db
                .browsers()
                .list_browsers_query(&BrowserListQuery {
                    workspace_id: ws_for_db.as_deref(),
                    search: search.as_deref(),
                    has_proxy,
                    group: group.as_deref(),
                    platform: platform.as_deref(),
                    source: source.as_deref(),
                    include_ids,
                    exclude_ids,
                    limit,
                    offset,
                })
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            let settings = db.settings().get_settings().unwrap_or_default();
            let latest_activities = if rows.is_empty() {
                std::collections::HashMap::new()
            } else {
                db.browsers()
                    .get_latest_browser_activities_for_workspace(ws_for_db.as_deref())
                    .unwrap_or_default()
            };
            let session_checks_map = if rows.is_empty() {
                std::collections::HashMap::new()
            } else {
                db.browser_sessions()
                    .list_for_workspace_map(ws_for_db.as_deref())
                    .unwrap_or_default()
            };
            Ok((rows, settings, latest_activities, session_checks_map))
        })
        .await?;

    let base_rel = get_browsers_base_path(&state.config.data_dir).await;
    let data_dir = state.config.data_dir.clone();
    let status_filter = query.status.clone();
    let query_offset = query.offset;
    let query_limit = query.limit;

    let mut response = tokio::task::spawn_blocking(move || {
        let ssot_profiles_dir = browser::BrowserProfile::default_profiles_dir();
        let proxy_store = crate::core::secrets::SecretStore::for_data_dir(&data_dir);
        let mut items: Vec<BrowserResponse> = browsers
            .into_iter()
            .filter_map(|p| {
                let is_running =
                    running_browsers.contains(&p.id) || running_registry.contains_key(&p.id);
                if post_filter_status && let Some(ref st) = status_filter {
                    if st.eq_ignore_ascii_case("running") && !is_running {
                        return None;
                    }
                    if st.eq_ignore_ascii_case("stopped") && is_running {
                        return None;
                    }
                }
                let sess = running_sessions.get(&p.id);
                let last_log = latest_activities.get(&p.id);
                let session_checks = session_checks_map.remove(&p.id).unwrap_or_default();
                let mut item = build_browser_response_with_context(
                    p,
                    &settings,
                    is_running,
                    sess,
                    None,
                    &data_dir,
                    &base_rel,
                    &ssot_profiles_dir,
                    &proxy_store,
                );
                item.session_checks = session_checks;
                apply_persisted_last_activity(&mut item, last_log);
                Some(item)
            })
            .collect();

        if post_filter_status {
            let start = query_offset.unwrap_or(0).min(items.len());
            items = items.into_iter().skip(start).collect();
            if let Some(lim) = query_limit {
                items.truncate(lim);
            }
        }
        items
    })
    .await
    .map_err(|e| ApiError::Internal(format!("Browser list assembly failed: {e}")))?;

    const MAX_CONCURRENT_CDP_PROBES: usize = 16;
    let cdp_sem = std::sync::Arc::new(tokio::sync::Semaphore::new(MAX_CONCURRENT_CDP_PROBES));
    let state_ref = &state;
    futures::future::join_all(
        response
            .iter_mut()
            .filter(|r| r.is_running && r.debugging_port.unwrap_or(0) > 0)
            .map(|r| {
                let sem = std::sync::Arc::clone(&cdp_sem);
                async move {
                    let Ok(_permit) = sem.acquire_owned().await else {
                        return;
                    };
                    enrich_live_activity(state_ref, r).await;
                }
            }),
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
    let startup_urls = normalize_startup_urls(req.startup_urls)?.unwrap_or_default();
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

    let browser = match created_browser {
        Some(b) => Some(
            build_browser_response_async(
                b,
                settings,
                false,
                None,
                None,
                state.config.data_dir.clone(),
            )
            .await,
        ),
        None => None,
    };

    Ok(Json(CreateBrowserResponse {
        success: true,
        id: final_id,
        message: "Browser created".to_string(),
        browser,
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
    let urls_opt = normalize_startup_urls(req.startup_urls)?;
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
    let browser = match updated {
        Some(b) => Some(
            build_browser_response_async(
                b,
                settings,
                is_running,
                None,
                None,
                state.config.data_dir.clone(),
            )
            .await,
        ),
        None => None,
    };

    Ok(Json(UpdateBrowserResponse {
        success: true,
        message: "Browser updated".to_string(),
        browser,
    }))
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

    Ok(Json(
        build_browser_response_async(
            updated,
            settings,
            is_running,
            sess,
            None,
            state.config.data_dir.clone(),
        )
        .await,
    ))
}

#[derive(Deserialize, IntoParams, Default)]
pub struct DeleteBrowserQuery {
    /// If true, forcefully stops running session before deleting the profile
    pub force: Option<bool>,
    /// If true, permanently removes profile and disk sandbox instead of moving to Trash
    pub permanent: Option<bool>,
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
    let (browser_opt, settings, latest_log, session_checks) = state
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
            let session_checks = db
                .browser_sessions()
                .list_for_browser(&id_clone)
                .unwrap_or_default();
            Ok((b, settings, latest_log, session_checks))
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
    let data_dir = state.config.data_dir.clone();
    let mut resp = tokio::task::spawn_blocking(move || {
        let ssot_profiles_dir = browser::BrowserProfile::default_profiles_dir();
        let legacy_dir = std::path::PathBuf::from(&data_dir)
            .join(&base_rel)
            .join(&p.id);
        let ssot_dir = ssot_profiles_dir.join(&p.id);
        let disk_size = dir_size_bytes(&legacy_dir).saturating_add(dir_size_bytes(&ssot_dir));
        let proxy_store = crate::core::secrets::SecretStore::for_data_dir(&data_dir);
        let mut item = build_browser_response_with_context(
            p,
            &settings,
            is_running,
            sess.as_ref(),
            Some(disk_size),
            &data_dir,
            &base_rel,
            &ssot_profiles_dir,
            &proxy_store,
        );
        apply_persisted_last_activity(&mut item, latest_log.as_ref());
        item.session_checks = session_checks;
        item
    })
    .await
    .map_err(|e| ApiError::Internal(format!("Browser detail inspection failed: {e}")))?;

    enrich_live_activity(&state, &mut resp).await;

    Ok(Json(resp))
}
