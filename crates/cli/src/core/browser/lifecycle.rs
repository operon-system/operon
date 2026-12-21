use crate::AppState;
use crate::core::browser::archive::{get_browsers_base_path, zip_browser_folder};
use crate::core::browser::grid_bounds::release_grid_slot;
use crate::core::browser::profile_config::is_valid_id;
use crate::core::error::ApiError;
use browser::{browser_registry, connected_browsers};
use serde_json::json;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StopSessionOutcome {
    pub force_stopped: bool,
    pub message: String,
}

pub fn emit_browser_sync_sse_tx(
    tx: &tokio::sync::broadcast::Sender<String>,
    snap: &browser::InputSyncStateSnapshot,
) {
    let _ = tx.send(
        json!({
            "type": "browser_sync_updated",
            "active": snap.active,
            "masterId": snap.master_id,
            "slaveIds": snap.slave_ids,
            "tabMode": snap.tab_mode,
            "multiTabWarning": snap.multi_tab_warning,
        })
        .to_string(),
    );
}

pub fn emit_browser_event(
    state: &AppState,
    action: &str,
    id: &str,
    workspace_id: &str,
    extra: Option<serde_json::Value>,
) {
    let mut payload = json!({
        "type": "browser_changed",
        "action": action,
        "id": id,
        "workspaceId": workspace_id,
    });
    if let (Some(obj), Some(serde_json::Value::Object(ext))) = (payload.as_object_mut(), extra) {
        for (k, v) in ext {
            obj.insert(k, v);
        }
    }
    let _ = state.tx.send(payload.to_string());
}

pub fn emit_browser_sync_sse(state: &AppState, snap: &browser::InputSyncStateSnapshot) {
    emit_browser_sync_sse_tx(&state.tx, snap);
}

pub async fn yield_input_sync_for_profiles(state: &AppState, browser_ids: &[String]) {
    if let Some(stopped) = browser::InputSyncManager::global()
        .stop_if_involves(browser_ids)
        .await
    {
        emit_browser_sync_sse(state, &stopped);
    }
}

pub async fn finalize_stopped_browser_profile(
    state: &AppState,
    browser_id: &str,
    stop_detail: &str,
    is_force: bool,
    skip_zip: bool,
) {
    finalize_stopped_browser_profile_inner(
        state,
        browser_id,
        stop_detail,
        is_force,
        skip_zip,
        false,
    )
    .await;
}

/// Exit-monitor variant that skips cleanup if a restart registered a new PID before locking.
pub async fn finalize_exited_browser_profile(
    state: &AppState,
    browser_id: &str,
    stop_detail: &str,
) {
    finalize_stopped_browser_profile_inner(state, browser_id, stop_detail, false, false, true)
        .await;
}

async fn finalize_stopped_browser_profile_inner(
    state: &AppState,
    browser_id: &str,
    stop_detail: &str,
    is_force: bool,
    skip_zip: bool,
    skip_if_registered: bool,
) {
    let _launcher_guard =
        crate::core::browser::worker_coordinator::get_browser_launcher_lock(browser_id)
            .await
            .lock_owned()
            .await;
    if skip_if_registered && browser_registry().read().await.contains_key(browser_id) {
        return;
    }

    let browsers_base_path = get_browsers_base_path(&state.config.data_dir).await;
    let target_dir = std::path::Path::new(&state.config.data_dir)
        .join(&browsers_base_path)
        .join(browser_id);

    let auto_clear_cache = state
        .db
        .read(|db| {
            Ok(db
                .settings()
                .get_settings()
                .unwrap_or_default()
                .lifecycle
                .auto_clear_cache_on_stop)
        })
        .await
        .unwrap_or(true);

    crate::core::browser::manager::sanitize_browser_profile(
        &target_dir,
        is_force || !auto_clear_cache,
    )
    .await;

    {
        browser_registry().write().await.remove(browser_id);
        crate::core::browser::manager::browser_sessions()
            .write()
            .await
            .remove(browser_id);
        connected_browsers().write().await.remove(browser_id);
        release_grid_slot(browser_id).await;
    }

    yield_input_sync_for_profiles(state, &[browser_id.to_string()]).await;

    let bid_for_stop_log = browser_id.to_string();
    let detail_owned = stop_detail.to_string();
    let _ = state
        .db
        .write(move |db| {
            let _ = db.browsers().append_browser_activity(
                &bid_for_stop_log,
                "session_stop",
                Some("Session stopped"),
                None,
                Some(detail_owned.as_str()),
                None,
            );
            Ok(())
        })
        .await;

    let _ = state
        .tx
        .send(json!({ "type": "browser_stopped", "id": browser_id }).to_string());

    if !is_force
        && !skip_zip
        && let Err(e) = zip_browser_folder(browser_id, &state.config.data_dir).await
    {
        tracing::warn!("Browser folder zip skipped or error: {}", e);
    }
}

pub async fn is_browser_running(id: &str) -> bool {
    if connected_browsers().read().await.contains(id) {
        return true;
    }
    let pid_opt = { browser_registry().read().await.get(id).copied() };
    let Some(pid) = pid_opt else {
        return false;
    };
    crate::core::browser::pid_tracker::lookup_live_process_name_async(pid)
        .await
        .is_some()
}

pub async fn cleanup_profile_disk_with_base(
    id: &str,
    data_dir: &str,
    base_rel: &str,
    ssot_root: &std::path::Path,
) {
    let legacy_dir = std::path::PathBuf::from(data_dir).join(base_rel).join(id);
    let legacy_zip = std::path::PathBuf::from(data_dir)
        .join(base_rel)
        .join(format!("{}.zip", id));
    let ssot_dir = ssot_root.join(id);
    let ssot_snap = ssot_root.join(format!("{}.tar.zst", id));

    for dir in [legacy_dir, ssot_dir] {
        if dir.exists() {
            let _ = tokio::fs::remove_dir_all(&dir).await;
        }
    }
    for file in [legacy_zip, ssot_snap] {
        if file.exists() {
            let _ = tokio::fs::remove_file(&file).await;
        }
    }
}

pub fn is_canonical_data_dir(data_dir: &str) -> bool {
    let candidate = std::path::PathBuf::from(data_dir)
        .join("browser")
        .join("profiles");
    let canonical = browser::BrowserProfile::default_profiles_dir();
    let norm = |p: &std::path::Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    norm(&candidate) == norm(&canonical)
}

pub async fn cleanup_profile_disk(id: &str, data_dir: &str) {
    let base_rel = get_browsers_base_path(data_dir).await;
    if is_canonical_data_dir(data_dir) {
        let ssot_root = browser::BrowserProfile::default_profiles_dir();
        cleanup_profile_disk_with_base(id, data_dir, &base_rel, &ssot_root).await;
    } else {
        let fallback_root = std::path::PathBuf::from(data_dir).join(&base_rel);
        cleanup_profile_disk_with_base(id, data_dir, &base_rel, &fallback_root).await;
    }
}

pub async fn stop_browser_session(
    state: &AppState,
    browser_id: &str,
    is_force: bool,
) -> Result<StopSessionOutcome, ApiError> {
    if !is_valid_id(browser_id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }
    let browser_id = browser_id.to_string();

    let pid = { browser_registry().read().await.get(&browser_id).copied() };

    let graceful_timeout_ms = state
        .db
        .read(|db| {
            let lifecycle = db.settings().get_settings().unwrap_or_default().lifecycle;
            Ok(u64::from(lifecycle.graceful_shutdown_timeout_secs.clamp(1, 30)) * 1000)
        })
        .await
        .unwrap_or(5000);

    if is_force {
        crate::core::browser::manager::kill_browser_processes(&browser_id, pid).await;
    } else {
        browser::graceful_stop_browser_with_timeout(&browser_id, pid, graceful_timeout_ms).await;
    }

    let stop_detail = if is_force {
        "Force stopped"
    } else {
        "Closed cleanly"
    };
    finalize_stopped_browser_profile(state, &browser_id, stop_detail, is_force, false).await;

    let message = if is_force {
        "Browser session forcefully terminated"
    } else {
        "Browser session closed and profile sanitized"
    };

    Ok(StopSessionOutcome {
        force_stopped: is_force,
        message: message.to_string(),
    })
}
