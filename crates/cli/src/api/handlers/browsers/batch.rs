pub use super::mutations::BatchTagsMode;
use super::mutations::{
    PreparedBrowserPatch, apply_prepared_patch_in_db, normalize_startup_urls,
    resolve_profile_fingerprint_and_locale, seal_validated_proxy, trim_opt_str,
    validate_optional_proxy_id, validate_proxy_in_workspace,
};
use super::types::{
    BatchCreateBrowsersRequest, BatchCreateBrowsersResponse, BrowserResponse, PatchBrowserRequest,
    build_browser_response_with_context, emit_browser_event,
};
use crate::AppState;
use crate::core::browser::archive::get_browsers_base_path;
use crate::core::browser::lifecycle::{
    cleanup_profile_disk_with_base, yield_input_sync_for_profiles,
};
use crate::core::browser::manager::browser_registry;
use crate::core::browser::profile_config::{
    is_valid_id, normalize_extensions, normalize_tags, resolve_workspace_id_in_db, validate_name,
    validate_optional_workspace_id,
};
use crate::core::browser::randomizer::normalize_os_platform;
use crate::core::error::ApiError;
use crate::infrastructure::db::CreateBrowserRecord;
use axum::extract::{Json, State};
use browser::connected_browsers;
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

async fn check_live_pids(candidate_pids: Vec<sysinfo::Pid>) -> std::collections::HashSet<u32> {
    if candidate_pids.is_empty() {
        return std::collections::HashSet::new();
    }
    tokio::task::spawn_blocking(move || {
        let Ok(mut sys) = sysinfo::System::new() else {
            return std::collections::HashSet::new();
        };
        sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&candidate_pids), false);
        candidate_pids
            .into_iter()
            .filter(|pid| sys.process(*pid).is_some())
            .map(|pid| pid.as_u32())
            .collect()
    })
    .await
    .unwrap_or_default()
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

    let mut seen = std::collections::HashSet::new();
    let mut valid_ids = Vec::with_capacity(req.ids.len());
    for raw_id in req.ids {
        if !seen.insert(raw_id.clone()) {
            continue;
        }
        if !is_valid_id(&raw_id) {
            errors.push(BatchDeleteFailure {
                id: raw_id,
                reason: ApiError::BadRequest("Invalid browser ID".to_string()).to_string(),
            });
            continue;
        }
        valid_ids.push(raw_id);
    }

    if valid_ids.is_empty() {
        return Json(BatchDeleteBrowsersResponse {
            deleted,
            skipped,
            errors,
        });
    }

    let lookup_ids = valid_ids.clone();
    let profiles = match state
        .db
        .read(move |db| {
            let repo = db.browsers();
            let mut found = Vec::with_capacity(lookup_ids.len());
            let mut missing = Vec::new();
            for id in lookup_ids {
                match repo.get_browser_including_trashed(&id) {
                    Ok(Some(p)) => found.push(p),
                    Ok(None) => missing.push(id),
                    Err(e) => return Err(ApiError::DatabaseError(e.to_string())),
                }
            }
            Ok((found, missing))
        })
        .await
    {
        Ok((found, missing)) => {
            for id in missing {
                skipped.push(BatchDeleteFailure {
                    reason: format!("Browser '{}' not found", id),
                    id,
                });
            }
            found
        }
        Err(e) => {
            for id in valid_ids {
                errors.push(BatchDeleteFailure {
                    id,
                    reason: e.to_string(),
                });
            }
            return Json(BatchDeleteBrowsersResponse {
                deleted,
                skipped,
                errors,
            });
        }
    };

    let mut sorted_ids = valid_ids.clone();
    sorted_ids.sort();
    sorted_ids.dedup();
    let mut _launcher_guards = Vec::with_capacity(sorted_ids.len());
    for id in &sorted_ids {
        _launcher_guards.push(
            crate::core::browser::worker_coordinator::get_browser_launcher_lock(id)
                .await
                .lock_owned()
                .await,
        );
    }

    let connected_snapshot = connected_browsers().read().await.clone();
    let registry_snapshot = browser_registry().read().await.clone();
    let candidate_pids: Vec<sysinfo::Pid> = profiles
        .iter()
        .filter(|p| !connected_snapshot.contains(&p.id))
        .filter_map(|p| registry_snapshot.get(&p.id).copied())
        .map(sysinfo::Pid::from_u32)
        .collect();
    let live_pid_set = check_live_pids(candidate_pids).await;

    let mut ready_profiles = Vec::with_capacity(profiles.len());
    let mut to_force_stop: Vec<(String, Option<u32>)> = Vec::new();
    for profile in profiles {
        let pid_opt = registry_snapshot.get(&profile.id).copied();
        let is_running = connected_snapshot.contains(&profile.id)
            || pid_opt.is_some_and(|pid| live_pid_set.contains(&pid));
        if is_running {
            if !force {
                skipped.push(BatchDeleteFailure {
                    reason: format!(
                        "Browser '{}' is currently running. Stop it first or pass force=true",
                        profile.id
                    ),
                    id: profile.id,
                });
                continue;
            }
            to_force_stop.push((profile.id.clone(), pid_opt));
        }
        ready_profiles.push(profile);
    }

    if !to_force_stop.is_empty() {
        let mut stop_join = tokio::task::JoinSet::new();
        let force_ids: Vec<String> = to_force_stop.iter().map(|(id, _)| id.clone()).collect();
        for (id, pid) in to_force_stop {
            stop_join.spawn(async move {
                crate::core::browser::manager::kill_browser_processes(&id, pid).await;
                id
            });
        }
        let mut stopped_ids = Vec::with_capacity(force_ids.len());
        while let Some(res) = stop_join.join_next().await {
            if let Ok(id) = res {
                stopped_ids.push(id);
            }
        }
        {
            let mut reg = browser_registry().write().await;
            for id in &stopped_ids {
                reg.remove(id);
            }
        }
        {
            let mut sessions = crate::core::browser::manager::browser_sessions()
                .write()
                .await;
            for id in &stopped_ids {
                sessions.remove(id);
            }
        }
        {
            let mut connected = connected_browsers().write().await;
            for id in &stopped_ids {
                connected.remove(id);
            }
        }
        for id in &stopped_ids {
            crate::core::browser::admission::release_grid_slot(id).await;
            let _ = state
                .tx
                .send(json!({ "type": "browser_stopped", "id": id }).to_string());
        }
        yield_input_sync_for_profiles(&state, &stopped_ids).await;
    }

    if ready_profiles.is_empty() {
        return Json(BatchDeleteBrowsersResponse {
            deleted,
            skipped,
            errors,
        });
    }

    let targets: Vec<(String, String, bool)> = ready_profiles
        .iter()
        .map(|p| {
            (
                p.id.clone(),
                p.workspace_id.clone(),
                permanent || p.deleted_at.is_some(),
            )
        })
        .collect();
    let targets_for_write = targets.clone();

    let cleared_workspaces = match state
        .db
        .write(move |db| {
            let tx = db
                .raw_conn()
                .unchecked_transaction()
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            let repo = db.browsers();
            let mut cleared_ws = Vec::new();
            let mut settings = db.settings().get_settings().ok();

            for (id, ws_id, eff_permanent) in &targets_for_write {
                if *eff_permanent {
                    repo.delete_browser_checked(id)
                        .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
                } else {
                    repo.soft_delete_browser(id)
                        .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
                }

                if let Some(ref mut s) = settings
                    && s.get_default_profile_for(ws_id) == Some(id.as_str())
                {
                    s.set_default_profile_for(ws_id, None);
                    cleared_ws.push(ws_id.clone());
                }
            }

            if !cleared_ws.is_empty()
                && let Some(ref s) = settings
            {
                let _ = db.settings().save_settings(s);
            }
            tx.commit()
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            Ok(cleared_ws)
        })
        .await
    {
        Ok(ws) => ws,
        Err(e) => {
            for (id, _, _) in targets {
                errors.push(BatchDeleteFailure {
                    id,
                    reason: e.to_string(),
                });
            }
            return Json(BatchDeleteBrowsersResponse {
                deleted,
                skipped,
                errors,
            });
        }
    };

    for ws_id in cleared_workspaces {
        let _ = state.tx.send(
            json!({
                "type": "settings_updated",
                "workspaceId": ws_id,
                "default_profile_id": serde_json::Value::Null
            })
            .to_string(),
        );
    }

    let permanent_ids: Vec<String> = targets
        .iter()
        .filter(|(_, _, eff_perm)| *eff_perm)
        .map(|(id, _, _)| id.clone())
        .collect();
    if !permanent_ids.is_empty() {
        let base_rel = std::sync::Arc::new(get_browsers_base_path(&state.config.data_dir).await);
        let ssot_root = std::sync::Arc::new(
            crate::core::browser::lifecycle::is_canonical_data_dir(&state.config.data_dir)
                .then(browser::BrowserProfile::default_profiles_dir),
        );
        let data_dir = std::sync::Arc::new(state.config.data_dir.clone());
        let mut cleanup_join = tokio::task::JoinSet::new();
        for id in permanent_ids {
            let base_c = std::sync::Arc::clone(&base_rel);
            let ssot_c = std::sync::Arc::clone(&ssot_root);
            let data_c = std::sync::Arc::clone(&data_dir);
            cleanup_join.spawn(async move {
                if let Some(ref root) = *ssot_c {
                    cleanup_profile_disk_with_base(&id, &data_c, &base_c, root).await;
                } else {
                    let empty_root = std::path::PathBuf::from(&*data_c).join(&*base_c);
                    cleanup_profile_disk_with_base(&id, &data_c, &base_c, &empty_root).await;
                }
            });
        }
        while cleanup_join.join_next().await.is_some() {}
    }

    for (id, ws_id, eff_permanent) in targets {
        emit_browser_event(
            &state,
            if eff_permanent { "delete" } else { "trash" },
            &id,
            &ws_id,
            None,
        );
        deleted.push(id);
    }

    Json(BatchDeleteBrowsersResponse {
        deleted,
        skipped,
        errors,
    })
}

const MAX_BATCH_PATCH_IDS: usize = 500;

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
            let tx = db
                .raw_conn()
                .unchecked_transaction()
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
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
            tx.commit()
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            Ok((updated_records, skipped_list, error_list, settings))
        })
        .await?;

    let registry_snapshot = browser_registry().read().await.clone();
    let connected_snapshot = connected_browsers().read().await.clone();
    let sessions_snapshot = crate::core::browser::manager::browser_sessions()
        .read()
        .await
        .clone();

    let candidate_pids: Vec<sysinfo::Pid> = records
        .iter()
        .filter_map(|rec| registry_snapshot.get(&rec.id).copied())
        .map(sysinfo::Pid::from_u32)
        .collect();
    let live_pid_set = check_live_pids(candidate_pids).await;

    let base_rel = get_browsers_base_path(&state.config.data_dir).await;
    let data_dir = state.config.data_dir.clone();
    for rec in &records {
        emit_browser_event(&state, "update", &rec.id, &rec.workspace_id, None);
    }
    let updated = tokio::task::spawn_blocking(move || {
        let ssot_profiles_dir = browser::BrowserProfile::default_profiles_dir();
        let proxy_store = crate::core::secrets::SecretStore::for_data_dir(&data_dir);
        let mut out = Vec::with_capacity(records.len());
        for rec in records {
            let is_running = registry_snapshot
                .get(&rec.id)
                .is_some_and(|pid| live_pid_set.contains(pid))
                || connected_snapshot.contains(&rec.id);
            let sess = sessions_snapshot.get(&rec.id);
            out.push(build_browser_response_with_context(
                rec,
                &settings,
                is_running,
                sess,
                None,
                &data_dir,
                &base_rel,
                &ssot_profiles_dir,
                &proxy_store,
            ));
        }
        out
    })
    .await
    .map_err(|e| ApiError::Internal(format!("Batch patch response assembly failed: {e}")))?;

    skipped.shrink_to_fit();
    Ok(Json(BatchPatchBrowsersResponse {
        updated,
        skipped,
        errors,
    }))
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
    let startup_urls = normalize_startup_urls(req.startup_urls)?.unwrap_or_default();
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
            let tx = db
                .raw_conn()
                .unchecked_transaction()
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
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

            tx.commit()
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?;
            let settings = db.settings().get_settings().unwrap_or_default();
            Ok((inserted, settings, ws_id))
        })
        .await?;

    let base_rel = get_browsers_base_path(&state.config.data_dir).await;
    let data_dir = state.config.data_dir.clone();
    let created: Vec<BrowserResponse> = tokio::task::spawn_blocking(move || {
        let ssot_profiles_dir = browser::BrowserProfile::default_profiles_dir();
        let proxy_store = crate::core::secrets::SecretStore::for_data_dir(&data_dir);
        records
            .into_iter()
            .map(|b| {
                build_browser_response_with_context(
                    b,
                    &settings,
                    false,
                    None,
                    None,
                    &data_dir,
                    &base_rel,
                    &ssot_profiles_dir,
                    &proxy_store,
                )
            })
            .collect()
    })
    .await
    .map_err(|e| ApiError::Internal(format!("Batch create response assembly failed: {e}")))?;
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
