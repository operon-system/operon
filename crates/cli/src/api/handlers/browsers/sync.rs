use crate::AppState;
use crate::core::browser::lifecycle::{emit_browser_sync_sse, emit_browser_sync_sse_tx};
use crate::core::browser::profile_config::is_valid_id;
use crate::core::error::ApiError;
use axum::extract::{Json, State};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Serialize, Deserialize, ToSchema, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BrowserSyncOptionsDto {
    #[serde(default = "sync_default_true")]
    pub mirror_mouse: bool,
    #[serde(default = "sync_default_true")]
    pub mirror_keyboard: bool,
    #[serde(default = "sync_default_true")]
    pub mirror_scroll: bool,
    #[serde(default)]
    pub mirror_navigation: bool,
}

fn sync_default_true() -> bool {
    true
}

impl From<browser::InputSyncOptions> for BrowserSyncOptionsDto {
    fn from(v: browser::InputSyncOptions) -> Self {
        Self {
            mirror_mouse: v.mirror_mouse,
            mirror_keyboard: v.mirror_keyboard,
            mirror_scroll: v.mirror_scroll,
            mirror_navigation: v.mirror_navigation,
        }
    }
}

impl From<BrowserSyncOptionsDto> for browser::InputSyncOptions {
    fn from(v: BrowserSyncOptionsDto) -> Self {
        Self {
            mirror_mouse: v.mirror_mouse,
            mirror_keyboard: v.mirror_keyboard,
            mirror_scroll: v.mirror_scroll,
            mirror_navigation: v.mirror_navigation,
        }
    }
}

#[derive(Debug, Deserialize, ToSchema, Default, Clone)]
#[serde(rename_all = "camelCase")]
pub struct StartBrowserSyncRequest {
    pub master_id: String,
    pub slave_ids: Vec<String>,
    pub leader_target_id: Option<String>,
    #[serde(default)]
    pub group_id: Option<String>,
    pub options: Option<BrowserSyncOptionsDto>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BrowserSyncStatusResponse {
    pub active: bool,
    pub master_id: Option<String>,
    pub slave_ids: Vec<String>,
    pub options: BrowserSyncOptionsDto,
    pub started_at: Option<String>,
    pub tab_mode: String,
    pub multi_tab_warning: Option<String>,
}

impl From<browser::InputSyncStateSnapshot> for BrowserSyncStatusResponse {
    fn from(snap: browser::InputSyncStateSnapshot) -> Self {
        Self {
            active: snap.active,
            master_id: snap.master_id,
            slave_ids: snap.slave_ids,
            options: snap.options.into(),
            started_at: snap.started_at,
            tab_mode: snap.tab_mode,
            multi_tab_warning: snap.multi_tab_warning,
        }
    }
}

#[utoipa::path(
    tag = "Browsers",
    get,
    path = "/api/v1/browsers/sync",
    operation_id = "get_browser_sync_status",
    summary = "Get active local multi-session input sync status",
    responses((status = 200, description = "Current input sync state", body = BrowserSyncStatusResponse))
)]
pub async fn get_browser_sync_status() -> Json<BrowserSyncStatusResponse> {
    let snap = browser::InputSyncManager::global().status().await;
    Json(snap.into())
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/sync/start",
    operation_id = "start_browser_sync",
    summary = "Start mirroring pointer, scroll, keyboard, and navigation events from one leader session to followers",
    request_body = StartBrowserSyncRequest,
    responses(
        (status = 200, description = "Input sync started", body = BrowserSyncStatusResponse),
        (status = 400, description = "Invalid master or slave IDs", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Leader or follower sessions are not running with CDP", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn start_browser_sync(
    State(state): State<AppState>,
    Json(req): Json<StartBrowserSyncRequest>,
) -> Result<Json<BrowserSyncStatusResponse>, ApiError> {
    if !is_valid_id(&req.master_id) {
        return Err(ApiError::BadRequest(
            "Invalid master browser ID".to_string(),
        ));
    }
    let slave_ids: Vec<String> = req
        .slave_ids
        .iter()
        .filter(|id| id.as_str() != req.master_id.as_str())
        .cloned()
        .collect();
    if slave_ids.is_empty() {
        return Err(ApiError::BadRequest(
            "Select at least one follower session different from masterId".to_string(),
        ));
    }
    for sid in &slave_ids {
        if !is_valid_id(sid) {
            return Err(ApiError::BadRequest(format!(
                "Invalid follower browser ID '{sid}'"
            )));
        }
    }

    let (leader_target, follower_targets) = {
        let guard = crate::core::browser::manager::browser_sessions()
            .read()
            .await;
        let master_sess = guard.get(&req.master_id).ok_or_else(|| {
            ApiError::Conflict("Leader browser session is not running".to_string())
        })?;
        if master_sess.debugging_port == 0 || master_sess.ws_url.starts_with("zero-port") {
            return Err(ApiError::Conflict(
                "Leader session does not have an active CDP port".to_string(),
            ));
        }
        let leader = browser::InputSyncTarget {
            browser_id: req.master_id.clone(),
            port: master_sess.debugging_port,
            target_id: req.leader_target_id.clone(),
        };
        let mut followers = Vec::new();
        for sid in &slave_ids {
            if let Some(sess) = guard.get(sid)
                && sess.debugging_port > 0
                && !sess.ws_url.starts_with("zero-port")
            {
                followers.push(browser::InputSyncTarget {
                    browser_id: sid.clone(),
                    port: sess.debugging_port,
                    target_id: None,
                });
            }
        }
        if followers.is_empty() {
            return Err(ApiError::Conflict(
                "None of the selected follower sessions are running with CDP".to_string(),
            ));
        }
        (leader, followers)
    };

    let options: browser::InputSyncOptions = req.options.unwrap_or_default().into();
    let started_at = chrono::Utc::now().to_rfc3339();
    let sse_tx = state.tx.clone();
    let on_unexpected_stop: browser::SyncStopCallback = std::sync::Arc::new(move |snap| {
        emit_browser_sync_sse_tx(&sse_tx, &snap);
    });
    let group_id = req
        .group_id
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("default");
    let snap = browser::InputSyncManager::global()
        .start_group(
            group_id,
            leader_target,
            follower_targets,
            options,
            started_at,
            Some(on_unexpected_stop),
        )
        .await
        .map_err(ApiError::Internal)?;

    emit_browser_sync_sse(&state, &snap);

    Ok(Json(snap.into()))
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/sync/stop",
    operation_id = "stop_browser_sync",
    summary = "Stop active local multi-session input sync",
    responses((status = 200, description = "Input sync stopped", body = BrowserSyncStatusResponse))
)]
pub async fn stop_browser_sync(State(state): State<AppState>) -> Json<BrowserSyncStatusResponse> {
    let snap = browser::InputSyncManager::global().stop().await;
    emit_browser_sync_sse(&state, &snap);
    Json(snap.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::handlers::browsers::session::tests::create_test_state;

    #[tokio::test]
    async fn browser_sync_validates_master_and_follower_requirements() {
        let state = create_test_state();
        let initial = get_browser_sync_status().await;
        assert!(!initial.0.active);
        assert_eq!(initial.0.tab_mode, "single_tab");
        assert!(!initial.0.options.mirror_navigation);

        let same_target = start_browser_sync(
            State(state.clone()),
            Json(StartBrowserSyncRequest {
                master_id: "prf_a".to_string(),
                slave_ids: vec!["prf_a".to_string()],
                ..Default::default()
            }),
        )
        .await
        .unwrap_err();
        assert!(matches!(same_target, ApiError::BadRequest(_)));

        let stopped_leader = start_browser_sync(
            State(state.clone()),
            Json(StartBrowserSyncRequest {
                master_id: "prf_a".to_string(),
                slave_ids: vec!["prf_b".to_string()],
                ..Default::default()
            }),
        )
        .await
        .unwrap_err();
        assert!(matches!(stopped_leader, ApiError::Conflict(_)));

        let stopped = stop_browser_sync(State(state)).await;
        assert!(!stopped.0.active);
    }
}
