use crate::AppState;

pub(super) fn spawn_background_monitors(state: &AppState) {
    let driver_sse_tx = state.tx.clone();
    tokio::spawn(async move {
        let mut rx = browser::subscribe_driver_downloads();
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    let _ = driver_sse_tx.send(
                        serde_json::json!({
                            "type": "driver_download_progress",
                            "version": ev.version,
                            "stage": ev.stage,
                            "percent": ev.percent,
                            "downloadedBytes": ev.downloaded_bytes,
                            "totalBytes": ev.total_bytes,
                            "errorCode": ev.error_code,
                            "error": ev.error,
                        })
                        .to_string(),
                    );
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    let exit_monitor_state = state.clone();
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(1));
        let mut idle_tick = 0u64;
        loop {
            ticker.tick().await;
            let exited = crate::core::browser::manager::reap_exited_browsers().await;
            if !exited.is_empty() {
                for id in &exited {
                    crate::core::browser::lifecycle::finalize_exited_browser_profile(
                        &exit_monitor_state,
                        id,
                        "Closed manually",
                    )
                    .await;
                }
                if let Ok(grid) = exit_monitor_state
                    .db
                    .read(|db| Ok(db.settings().get_settings().unwrap_or_default().grid))
                    .await
                    && grid.enabled
                    && grid.mode.eq_ignore_ascii_case("auto")
                {
                    let _ =
                        crate::core::browser::admission::teleport_live_grid_windows(&grid).await;
                }
            }
            idle_tick = idle_tick.wrapping_add(1);
            if idle_tick.is_multiple_of(15) {
                reap_idle_browser_sessions(&exit_monitor_state).await;
            }
        }
    });
}

pub(super) fn find_idle_browser_ids(
    sessions: &[(String, u64)],
    active_job_browsers: &std::collections::HashSet<String>,
    now_secs: u64,
    idle_timeout_secs: u64,
) -> Vec<String> {
    if idle_timeout_secs == 0 {
        return Vec::new();
    }
    sessions
        .iter()
        .filter(|(id, last_seen)| {
            !active_job_browsers.contains(id)
                && now_secs.saturating_sub(*last_seen) >= idle_timeout_secs
        })
        .map(|(id, _)| id.clone())
        .collect()
}

async fn reap_idle_browser_sessions(state: &AppState) {
    let Ok((timeout_secs, active_job_browsers)) = state
        .db
        .read(|db| {
            let timeout = db
                .settings()
                .get_settings()
                .map(|s| u64::from(s.lifecycle.idle_session_timeout_secs))
                .unwrap_or(0);
            let active = if timeout > 0 {
                db.jobs().list_active_browser_ids().unwrap_or_default()
            } else {
                std::collections::HashSet::new()
            };
            Ok((timeout, active))
        })
        .await
    else {
        return;
    };

    if timeout_secs == 0 {
        return;
    }

    let snapshot: Vec<(String, u64)> = {
        let sessions = browser::browser_sessions().read().await;
        sessions
            .iter()
            .map(|(id, s)| (id.clone(), s.last_activity_secs))
            .collect()
    };

    let now_secs = browser::epoch_now_secs();
    for idle_id in find_idle_browser_ids(&snapshot, &active_job_browsers, now_secs, timeout_secs) {
        tracing::info!(
            "Auto-stopping idle browser '{}' after {}s inactivity",
            idle_id,
            timeout_secs
        );
        if let Err(err) =
            crate::core::browser::lifecycle::stop_browser_session(state, &idle_id, false).await
        {
            tracing::warn!("Failed auto-stopping idle browser '{}': {}", idle_id, err);
        }
    }
}
