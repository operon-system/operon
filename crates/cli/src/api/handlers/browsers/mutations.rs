use super::types::{
    cleanup_profile_disk, emit_browser_event, is_browser_running, seal_opt_proxy_uri,
};
use crate::AppState;
use crate::core::browser::manager::browser_registry;
use crate::core::browser::profile_config::{
    apply_preset_config, generate_fingerprint_defaults, is_valid_id, merge_fingerprint_config,
    normalize_extensions, normalize_tags, sanitize_startup_flags, validate_name,
    validate_proxy_uri,
};
use crate::core::browser::randomizer::{
    RandomizeInput, generate_random_seed, normalize_brand, normalize_disable_spoofing,
    randomize_profile,
};
use crate::core::error::ApiError;
use crate::infrastructure::db::PatchBrowserRecord;
use browser::connected_browsers;
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum BatchTagsMode {
    #[default]
    Replace,
    Append,
    Remove,
}

pub(super) fn trim_opt_str(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

pub(super) fn trim_patch_opt_str(raw: Option<Option<String>>) -> Option<Option<String>> {
    raw.map(|inner| trim_opt_str(inner.as_deref()))
}

pub(super) fn normalize_startup_urls(
    urls: Option<Vec<String>>,
) -> Result<Option<Vec<String>>, ApiError> {
    let Some(list) = urls else {
        return Ok(None);
    };
    let mut out = Vec::with_capacity(list.len());
    for raw in list {
        if let Some(clean) = crate::core::browser::launch::validate_startup_url(&raw)? {
            out.push(clean);
        }
    }
    Ok(Some(out))
}

pub(super) fn validate_optional_proxy_id(raw: Option<&str>) -> Result<Option<String>, ApiError> {
    let proxy_id = trim_opt_str(raw);
    if let Some(ref pid) = proxy_id
        && !is_valid_id(pid)
    {
        return Err(ApiError::BadRequest("Invalid proxyId".to_string()));
    }
    Ok(proxy_id)
}

pub(super) fn validate_proxy_in_workspace(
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

pub(super) fn seal_validated_proxy(
    data_dir: &str,
    raw: Option<&str>,
) -> Result<(Option<String>, Option<String>), ApiError> {
    let validated = validate_proxy_uri(raw)?;
    let sealed = seal_opt_proxy_uri(data_dir, validated.clone())?;
    Ok((validated, sealed))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn resolve_profile_fingerprint_and_locale(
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

pub(super) struct PreparedBrowserPatch {
    pub(super) name: Option<String>,
    pub(super) group_name: Option<Option<String>>,
    pub(super) tags: Option<Vec<String>>,
    pub(super) user_agent: Option<Option<String>>,
    pub(super) timezone: Option<Option<String>>,
    pub(super) proxy: Option<Option<String>>,
    pub(super) proxy_id: Option<Option<String>>,
    pub(super) extensions: Option<Vec<String>>,
    pub(super) preset_fp: Option<crate::infrastructure::db::FingerprintConfig>,
    pub(super) startup_flags: Option<Vec<String>>,
    pub(super) startup_urls: Option<Vec<String>>,
    pub(super) runtime_version: Option<Option<String>>,
}

impl PreparedBrowserPatch {
    pub(super) fn from_request(
        data_dir: &str,
        req: super::types::PatchBrowserRequest,
    ) -> Result<Self, ApiError> {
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
        let startup_urls = normalize_startup_urls(req.startup_urls)?;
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

pub(super) fn apply_prepared_patch_in_db(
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

pub(super) async fn perform_delete_browser(
    state: &AppState,
    id: &str,
    force: bool,
    permanent: bool,
) -> Result<String, ApiError> {
    if !is_valid_id(id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    let _launcher_guard = crate::core::browser::worker_coordinator::get_browser_launcher_lock(id)
        .await
        .lock_owned()
        .await;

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
        crate::core::browser::lifecycle::yield_input_sync_for_profiles(state, &[id.to_string()])
            .await;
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
