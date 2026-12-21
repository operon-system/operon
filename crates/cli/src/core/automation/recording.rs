use super::models::{
    ActionBlockDto, RecordedEventDto, RecordingSessionResponse, StartRecordingRequest,
    StopRecordingRequest,
};
use super::self_heal::convert_recorded_events_to_block;
use super::store::upsert_action_block_record;
use crate::AppState;
use crate::core::browser::launch::{
    LaunchSessionParams, find_live_session, launch_browser_session,
};
use crate::core::error::ApiError;
use browser::cdp::CdpSession;
use browser::cdp::recorder::RecordedActionEvent;
use std::collections::HashMap;
use std::sync::OnceLock;
use tokio::sync::RwLock;

#[derive(Debug, Clone)]
struct ActiveRecording {
    session_id: String,
    workspace_id: String,
    debugging_port: Option<u16>,
    user_data_dir: Option<String>,
    events: Vec<RecordedActionEvent>,
}

fn recording_registry() -> &'static RwLock<HashMap<String, ActiveRecording>> {
    static RECORDINGS: OnceLock<RwLock<HashMap<String, ActiveRecording>>> = OnceLock::new();
    RECORDINGS.get_or_init(|| RwLock::new(HashMap::new()))
}

async fn connect_cdp_from_session(
    debugging_port: Option<u16>,
    user_data_dir: Option<&str>,
) -> Result<CdpSession, String> {
    CdpSession::connect_auto(debugging_port, user_data_dir.map(std::path::Path::new)).await
}

fn check_recording_workspace(
    rec: &ActiveRecording,
    workspace_id: &str,
    browser_id: &str,
) -> Result<(), ApiError> {
    if rec.workspace_id != workspace_id {
        return Err(ApiError::Conflict(format!(
            "WORKSPACE_MISMATCH: Recording on '{browser_id}' belongs to another workspace."
        )));
    }
    Ok(())
}

pub(super) async fn connect_profile_cdp(
    state: &AppState,
    browser_id: &str,
    workspace_id: &str,
    auto_launch: bool,
    headless: Option<bool>,
    start_url: Option<String>,
) -> Result<(CdpSession, Option<u16>, Option<String>), ApiError> {
    let bid = browser_id.to_string();
    let profile = state
        .db
        .read(move |db| Ok(db.browsers().get_browser(&bid)?))
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Browser profile '{browser_id}' not found")))?;

    if profile.workspace_id != workspace_id {
        return Err(ApiError::Conflict(format!(
            "WORKSPACE_MISMATCH: Browser profile '{}' belongs to workspace '{}', not '{}'.",
            browser_id, profile.workspace_id, workspace_id
        )));
    }

    let session_info = if let Some(live) = find_live_session(browser_id).await {
        live
    } else if auto_launch {
        launch_browser_session(
            state,
            browser_id,
            LaunchSessionParams {
                headless,
                start_url,
                ..Default::default()
            },
        )
        .await?
    } else {
        return Err(ApiError::Conflict(format!(
            "Browser profile '{browser_id}' is not running."
        )));
    };

    let cdp = connect_cdp_from_session(
        session_info.debugging_port,
        session_info.user_data_dir.as_deref(),
    )
    .await
    .map_err(|e| {
        ApiError::ExecutionFailed(format!("CDP connect failed for '{browser_id}': {e}"))
    })?;

    Ok((cdp, session_info.debugging_port, session_info.user_data_dir))
}

pub async fn start_recording(
    state: &AppState,
    req: StartRecordingRequest,
) -> Result<RecordingSessionResponse, ApiError> {
    let (cdp, port, dir) = connect_profile_cdp(
        state,
        &req.browser_id,
        &req.workspace_id,
        true,
        Some(false),
        req.start_url.clone(),
    )
    .await?;

    if let Some(url) = req
        .start_url
        .as_deref()
        .map(str::trim)
        .filter(|u| !u.is_empty())
    {
        cdp.navigate(url)
            .await
            .map_err(|e| ApiError::ExecutionFailed(format!("Navigate failed: {e}")))?;
    }

    cdp.recorder_engine()
        .install_recorder()
        .await
        .map_err(|e| ApiError::ExecutionFailed(format!("Recorder install failed: {e}")))?;

    let session_id = format!("rec_{}", uuid::Uuid::new_v4().simple());
    recording_registry().write().await.insert(
        req.browser_id.clone(),
        ActiveRecording {
            session_id: session_id.clone(),
            workspace_id: req.workspace_id.clone(),
            debugging_port: port,
            user_data_dir: dir,
            events: Vec::new(),
        },
    );

    Ok(RecordingSessionResponse {
        session_id,
        workspace_id: req.workspace_id,
        browser_id: req.browser_id,
        active: true,
        events: Vec::new(),
    })
}

pub async fn poll_recording(
    workspace_id: &str,
    browser_id: &str,
) -> Result<RecordingSessionResponse, ApiError> {
    const MAX_RECORDED_EVENTS: usize = 500;

    let (session_id, debugging_port, user_data_dir) = {
        let guard = recording_registry().read().await;
        let rec = guard.get(browser_id).ok_or_else(|| {
            ApiError::NotFound(format!("No active recording on browser '{browser_id}'"))
        })?;
        check_recording_workspace(rec, workspace_id, browser_id)?;
        (
            rec.session_id.clone(),
            rec.debugging_port,
            rec.user_data_dir.clone(),
        )
    };

    // Perform CDP network I/O without holding the global recordings write lock.
    let mut drained = if let Ok(cdp) =
        connect_cdp_from_session(debugging_port, user_data_dir.as_deref()).await
        && let Ok(events) = cdp.recorder_engine().poll_recorded_events().await
    {
        events
    } else {
        Vec::new()
    };

    let mut guard = recording_registry().write().await;
    let rec = guard.get_mut(browser_id).ok_or_else(|| {
        ApiError::NotFound(format!("No active recording on browser '{browser_id}'"))
    })?;
    if rec.session_id != session_id {
        return Err(ApiError::Conflict(format!(
            "Recording session changed on browser '{browser_id}'."
        )));
    }
    if !drained.is_empty() {
        let remaining = MAX_RECORDED_EVENTS.saturating_sub(rec.events.len());
        if remaining > 0 {
            drained.truncate(remaining);
            rec.events.append(&mut drained);
        }
    }

    Ok(RecordingSessionResponse {
        session_id: rec.session_id.clone(),
        workspace_id: rec.workspace_id.clone(),
        browser_id: browser_id.to_string(),
        active: true,
        events: rec
            .events
            .iter()
            .cloned()
            .map(RecordedEventDto::from)
            .collect(),
    })
}

pub async fn stop_recording_and_save(
    state: &AppState,
    req: StopRecordingRequest,
) -> Result<ActionBlockDto, ApiError> {
    if req.unique_id.trim().is_empty() || req.name.trim().is_empty() {
        return Err(ApiError::BadRequest(
            "uniqueId and name are required to save a recorded block".to_string(),
        ));
    }

    let mut rec = {
        let mut guard = recording_registry().write().await;
        let existing = guard.get(&req.browser_id).ok_or_else(|| {
            ApiError::NotFound(format!(
                "No active recording on browser '{}'",
                req.browser_id
            ))
        })?;
        check_recording_workspace(existing, &req.workspace_id, &req.browser_id)?;
        guard.remove(&req.browser_id).ok_or_else(|| {
            ApiError::NotFound(format!(
                "No active recording on browser '{}'",
                req.browser_id
            ))
        })?
    };

    if let Ok(cdp) =
        connect_cdp_from_session(rec.debugging_port, rec.user_data_dir.as_deref()).await
        && let Ok(mut final_events) = cdp.recorder_engine().stop_recorder().await
    {
        rec.events.append(&mut final_events);
    }

    let block_req = convert_recorded_events_to_block(
        &req.workspace_id,
        &req.unique_id,
        &req.name,
        &req.description,
        &rec.events,
    );
    upsert_action_block_record(state, block_req).await
}
