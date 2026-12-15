use super::types::StopBrowserResponse;
use super::window::GridWorkArea;
use crate::AppState;
use crate::core::browser::launch::{
    LaunchSessionParams, LaunchSessionResult, WorkAreaBounds, launch_browser_session,
};
pub(crate) use crate::core::browser::lifecycle::stop_browser_session;
use crate::core::error::ApiError;
use axum::body::Bytes;
use axum::extract::{Json, Path, Query, State};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

#[derive(Debug, Deserialize, ToSchema, Default, Clone)]
#[serde(rename_all = "camelCase")]
#[schema(example = json!({
    "headless": false,
    "startUrl": "https://www.google.com",
    "proxy": "socks5://127.0.0.1:1080",
    "args": ["--start-maximized"]
}))]
/// Request options when initiating a browser session
pub struct StartBrowserSessionRequest {
    pub headless: Option<bool>,
    pub start_url: Option<String>,
    pub startup_urls: Option<Vec<String>>,
    pub proxy: Option<String>,
    pub args: Option<Vec<String>>,
    pub viewport: Option<Vec<u32>>,
    pub work_area: Option<GridWorkArea>,
}

impl From<StartBrowserSessionRequest> for LaunchSessionParams {
    fn from(req: StartBrowserSessionRequest) -> Self {
        Self {
            headless: req.headless,
            start_url: req.start_url,
            startup_urls: req.startup_urls,
            proxy: req.proxy,
            args: req.args,
            viewport: req.viewport,
            work_area: req.work_area.map(WorkAreaBounds::from),
        }
    }
}

impl From<LaunchSessionResult> for StartBrowserSessionResponse {
    fn from(res: LaunchSessionResult) -> Self {
        Self {
            status: res.status,
            message: res.message,
            browser_id: res.browser_id,
            pid: res.pid,
            debugging_port: res.debugging_port,
            ws_url: res.ws_url,
            user_data_dir: res.user_data_dir,
            proxy_forward_port: res.proxy_forward_port,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
/// Response descriptor containing active browser session connection parameters
pub struct StartBrowserSessionResponse {
    pub status: String,
    pub message: String,
    pub browser_id: String,
    pub pid: Option<u32>,
    pub debugging_port: Option<u16>,
    pub ws_url: Option<String>,
    pub user_data_dir: Option<String>,
    pub proxy_forward_port: Option<u16>,
}

#[utoipa::path(
    tag = "Browsers",
    post,
    path = "/api/v1/browsers/{id}/session",
    operation_id = "start_browser",
    summary = "Launch isolated browser profile instance",
    description = "Spawns a Chromium process with deterministic antidetect fingerprint args, proxy auth forwarding, local lock verification, and extensions.",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier")
    ),
    request_body = StartBrowserSessionRequest,
    responses(
        (status = 200, description = "Browser session started", body = StartBrowserSessionResponse),
        (status = 400, description = "Invalid browser ID or configuration error", body = crate::core::error::ApiErrorResponse),
        (status = 404, description = "Browser profile not found", body = crate::core::error::ApiErrorResponse),
        (status = 409, description = "Profile session is already locked locally", body = crate::core::error::ApiErrorResponse),
        (status = 429, description = "Host concurrency limit or hardware safety guard reached", body = crate::core::error::ApiErrorResponse),
        (status = 500, description = "Process spawn failure", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn start_browser(
    State(state): State<AppState>,
    Path(browser_id): Path<String>,
    body: Bytes,
) -> Result<Json<StartBrowserSessionResponse>, ApiError> {
    let req: StartBrowserSessionRequest = if body.is_empty() {
        StartBrowserSessionRequest::default()
    } else {
        serde_json::from_slice::<StartBrowserSessionRequest>(&body)
            .map_err(|e| ApiError::BadRequest(format!("Invalid JSON payload: {e}")))?
    };
    let resp = launch_browser_session(&state, &browser_id, req.into()).await?;
    Ok(Json(resp.into()))
}

#[derive(Debug, Deserialize, IntoParams)]
pub struct StopBrowserQuery {
    /// If true, forcefully kills the process immediately without graceful closing or saving cache
    pub force: Option<bool>,
}

#[utoipa::path(
    tag = "Browsers",
    delete,
    path = "/api/v1/browsers/{id}/session",
    operation_id = "stop_browser_session",
    summary = "Terminate or stop an active browser session",
    description = "Gracefully closes the running browser process (or forcefully if force=true), sanitizes volatile caches, cleans up locks, and syncs profile data.",
    params(
        ("id" = String, Path, description = "Unique browser profile identifier"),
        StopBrowserQuery
    ),
    responses(
        (status = 200, description = "Browser session terminated successfully", body = StopBrowserResponse),
        (status = 400, description = "Invalid browser ID", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn stop_browser(
    State(state): State<crate::AppState>,
    Path(browser_id): Path<String>,
    Query(query): Query<StopBrowserQuery>,
) -> Result<Json<StopBrowserResponse>, ApiError> {
    let outcome = stop_browser_session(&state, &browser_id, query.force.unwrap_or(false)).await?;
    Ok(Json(StopBrowserResponse {
        status: "success".to_string(),
        message: outcome.message,
    }))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::config::AppConfig;
    use crate::infrastructure::db::OperonDbPool;
    use axum::http::StatusCode;
    use axum::response::IntoResponse;
    use std::sync::Arc;

    pub(in crate::api::handlers::browsers) fn create_test_state() -> AppState {
        let db = OperonDbPool::new_in_memory().unwrap();
        let config = Arc::new(AppConfig::load());
        let (tx, _) = tokio::sync::broadcast::channel(16);
        AppState {
            db,
            config,
            tx,
            gateway_token: None,
        }
    }

    #[tokio::test]
    async fn start_browser_rejects_malformed_json() {
        let state = create_test_state();
        let err = start_browser(
            State(state),
            Path("prf_test".to_string()),
            Bytes::from_static(b"{not-valid-json"),
        )
        .await
        .unwrap_err();
        assert!(matches!(err, ApiError::BadRequest(_)));
        assert_eq!(err.into_response().status(), StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn launch_browser_session_rejects_blocked_args_and_invalid_proxy() {
        let state = create_test_state();

        let err = launch_browser_session(
            &state,
            "prf_test",
            LaunchSessionParams {
                args: Some(vec!["--no-sandbox".to_string()]),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(err, ApiError::BadRequest(_)));
        assert_eq!(err.into_response().status(), StatusCode::BAD_REQUEST);

        let proxy_err = launch_browser_session(
            &state,
            "prf_test",
            LaunchSessionParams {
                proxy: Some("ftp://127.0.0.1:21".to_string()),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(proxy_err, ApiError::BadRequest(_)));
    }

    #[tokio::test]
    async fn launch_browser_session_rejects_invalid_start_and_startup_urls() {
        use crate::core::browser::launch::validate_startup_url;
        let state = create_test_state();

        let flag_url_err = launch_browser_session(
            &state,
            "prf_test",
            LaunchSessionParams {
                start_url: Some("--remote-debugging-port=9222".to_string()),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(flag_url_err, ApiError::BadRequest(_)));
        assert_eq!(
            flag_url_err.into_response().status(),
            StatusCode::BAD_REQUEST
        );

        let bad_scheme_err = launch_browser_session(
            &state,
            "prf_test",
            LaunchSessionParams {
                startup_urls: Some(vec!["file:///etc/passwd".to_string()]),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
        assert!(matches!(bad_scheme_err, ApiError::BadRequest(_)));

        assert_eq!(
            validate_startup_url("https://example.com").unwrap(),
            Some("https://example.com".to_string())
        );
        assert_eq!(
            validate_startup_url("about:blank").unwrap(),
            Some("about:blank".to_string())
        );
        assert_eq!(validate_startup_url("   ").unwrap(), None);
    }

    #[tokio::test]
    async fn launch_browser_session_rejects_inactive_pool_proxy_when_fail_closed() {
        let tmp_dir =
            std::env::temp_dir().join(format!("operon_sess_proxy_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp_dir).unwrap();
        let mut cfg = AppConfig::load();
        cfg.data_dir = tmp_dir.to_string_lossy().to_string();
        let (tx, _) = tokio::sync::broadcast::channel(16);
        let state = AppState {
            db: OperonDbPool::new_in_memory().unwrap(),
            config: Arc::new(cfg),
            tx,
            gateway_token: None,
        };

        state
            .db
            .write(|db| {
                db.proxies()
                    .create_proxy(&crate::infrastructure::db::CreateProxyRecord {
                        id: "px_disabled",
                        workspace_id: "local-default",
                        protocol: "socks5",
                        host: "127.0.0.1",
                        port: 1080,
                        ..Default::default()
                    })
                    .unwrap();
                db.proxies()
                    .patch_proxy(
                        "px_disabled",
                        &crate::infrastructure::db::PatchProxyRecord {
                            is_active: Some(false),
                            ..Default::default()
                        },
                    )
                    .unwrap();
                db.browsers()
                    .create_browser_record(&crate::infrastructure::db::CreateBrowserRecord {
                        id: "prf_px_test",
                        workspace_id: "local-default",
                        name: "Proxy Fail Closed Test",
                        proxy_id: Some("px_disabled"),
                        ..Default::default()
                    })
                    .unwrap();
                Ok(())
            })
            .await
            .unwrap();

        let err = launch_browser_session(&state, "prf_px_test", LaunchSessionParams::default())
            .await
            .unwrap_err();
        assert!(matches!(err, ApiError::Conflict(_)));
        assert_eq!(err.into_response().status(), StatusCode::CONFLICT);
        assert!(
            std::fs::read_dir(&tmp_dir).unwrap().count() == 0,
            "fail-closed block must leave no extracted profile directory on disk"
        );

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    #[tokio::test]
    async fn launch_browser_session_rejects_unknown_profile_with_not_found() {
        let state = create_test_state();
        let err = launch_browser_session(&state, "prf_missing_id", LaunchSessionParams::default())
            .await
            .unwrap_err();
        assert!(matches!(err, ApiError::NotFound(_)));
        assert_eq!(err.into_response().status(), StatusCode::NOT_FOUND);
    }
}
