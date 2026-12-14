use crate::AppState;
use crate::api::handlers::browsers::{StartBrowserSessionRequest, launch_browser_session};
use crate::core::browser::lifecycle::{stop_browser_session, yield_input_sync_for_profiles};
use crate::core::browser::profile_config::is_valid_id;
use crate::core::error::ApiError;
use axum::extract::{Json, Path, State};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct InspectBrowserRequest {
    /// Execution mode: 'offline_cdp' (default). Kept optional for forward compatibility.
    pub mode: Option<String>,
}

#[derive(Serialize, Deserialize, ToSchema, Clone, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct StealthAuditCheckDto {
    pub id: String,
    pub category: String,
    pub label: String,
    /// Check outcome: 'pass' | 'warn' | 'fail'
    pub status: String,
    pub actual: String,
    pub expected: Option<String>,
    pub detail: Option<String>,
}

#[derive(Serialize, ToSchema, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct StealthAuditResponse {
    pub browser_id: String,
    pub profile_name: String,
    /// 'attached_live' | 'ephemeral_headless'
    pub mode: String,
    pub score: u8,
    pub passed: usize,
    pub warnings: usize,
    pub failed: usize,
    pub botd_detected: bool,
    pub botd_kind: Option<String>,
    pub checks: Vec<StealthAuditCheckDto>,
    pub summary: serde_json::Value,
}

pub(crate) fn build_expected_stealth_payload(
    fingerprint_config: &crate::infrastructure::db::FingerprintConfig,
    timezone: Option<&str>,
    has_proxy: bool,
) -> serde_json::Value {
    let mut obj =
        serde_json::to_value(fingerprint_config).unwrap_or_else(|_| serde_json::json!({}));
    if has_proxy
        && let Some(map) = obj.as_object_mut()
        && let Some(tz) = timezone.map(str::trim).filter(|s| !s.is_empty())
    {
        map.insert(
            "timezone".to_string(),
            serde_json::Value::String(tz.to_string()),
        );
    }
    obj
}

async fn discover_page_ws_with_retry(debugging_port: u16) -> Result<String, String> {
    let mut last_err = "No active page target discovered".to_string();
    for attempt in 0..12 {
        match browser::CdpConnection::discover_page_target(debugging_port).await {
            Ok(target) => {
                if let Some(ws) = target.ws_debugger_url {
                    return Ok(ws);
                }
            }
            Err(err) => {
                last_err = err;
            }
        }
        if attempt < 11 {
            tokio::time::sleep(std::time::Duration::from_millis(150)).await;
        }
    }
    Err(last_err)
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/inspect",
    operation_id = "inspect_browser_stealth",
    summary = "Run 100% offline CDP stealth and fingerprint consistency audit on a profile",
    params(("id" = String, Path, description = "Browser profile ID")),
    request_body = InspectBrowserRequest,
    responses((status = 200, description = "Offline CDP stealth audit completed", body = StealthAuditResponse))
)]
pub async fn inspect_browser_stealth(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(_req): Json<InspectBrowserRequest>,
) -> Result<Json<StealthAuditResponse>, ApiError> {
    if !is_valid_id(&id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    yield_input_sync_for_profiles(&state, std::slice::from_ref(&id)).await;

    let id_for_read = id.clone();
    let profile = state
        .db
        .read(move |db| {
            db.browsers()
                .get_browser(&id_for_read)
                .map_err(ApiError::from)
        })
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("Browser profile '{}' not found", id)))?;

    let has_proxy = profile
        .proxy
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty())
        || profile
            .proxy_id
            .as_deref()
            .is_some_and(|s| !s.trim().is_empty());
    let expected = build_expected_stealth_payload(
        &profile.fingerprint_config,
        profile.timezone.as_deref(),
        has_proxy,
    );

    let live_port = {
        let sessions = crate::core::browser::manager::browser_sessions()
            .read()
            .await;
        sessions
            .get(&id)
            .map(|s| s.debugging_port)
            .filter(|port| *port > 0)
    };
    let was_running = live_port.is_some();

    let port = if let Some(running_port) = live_port {
        running_port
    } else {
        let sess = launch_browser_session(
            &state,
            &id,
            StartBrowserSessionRequest {
                headless: Some(true),
                start_url: Some("about:blank".to_string()),
                startup_urls: Some(Vec::new()),
                ..Default::default()
            },
        )
        .await?;
        sess.debugging_port.ok_or_else(|| {
            ApiError::ExecutionFailed("Launched session has no debugging port".to_string())
        })?
    };

    let audit_result = async {
        let ws_url = discover_page_ws_with_retry(port).await.map_err(|e| {
            ApiError::ExecutionFailed(format!("CDP target discovery failed: {}", e))
        })?;
        let conn = browser::CdpConnection::connect(&ws_url)
            .await
            .map_err(|e| ApiError::ExecutionFailed(format!("CDP connect failed: {}", e)))?;
        let audit = browser::run_offline_stealth_audit(&conn, &expected)
            .await
            .map_err(ApiError::ExecutionFailed)?;
        conn.close();
        drop(conn);
        Ok::<browser::RawStealthAuditOutput, ApiError>(audit)
    }
    .await;

    if !was_running {
        let _ = stop_browser_session(&state, &id, false).await;
    }

    let audit = audit_result?;
    let detail_text = format!(
        "Score {}% ({} pass, {} warn, {} fail)",
        audit.score, audit.passed, audit.warnings, audit.failed
    );
    let bid_for_log = id.clone();
    let _ = state
        .db
        .write(move |db| {
            let _ = db.browsers().append_browser_activity(
                &bid_for_log,
                "stealth_check",
                Some("Offline CDP Stealth Audit"),
                Some("cdp://offline-stealth-audit"),
                Some(&detail_text),
                None,
            );
            Ok(())
        })
        .await;

    Ok(Json(StealthAuditResponse {
        browser_id: id,
        profile_name: profile.name,
        mode: if was_running {
            "attached_live".to_string()
        } else {
            "ephemeral_headless".to_string()
        },
        score: audit.score,
        passed: audit.passed,
        warnings: audit.warnings,
        failed: audit.failed,
        botd_detected: audit.botd_detected,
        botd_kind: audit.botd_kind,
        checks: audit
            .checks
            .into_iter()
            .map(|c| StealthAuditCheckDto {
                id: c.id,
                category: c.category,
                label: c.label,
                status: c.status,
                actual: c.actual,
                expected: c.expected,
                detail: c.detail,
            })
            .collect(),
        summary: audit.summary,
    }))
}
