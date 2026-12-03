use axum::{Json, extract::State, http::StatusCode, response::IntoResponse};

use std::collections::HashMap;
use std::sync::LazyLock;
use std::sync::Mutex;
use std::time::{Duration, Instant};

static PENDING_AUTH_NONCES: LazyLock<Mutex<HashMap<String, Instant>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

use super::types::{
    CloudLoginRequest, CloudLoginResponse, CloudLogoutResponse, CloudStatusResponse,
    CloudSyncResponse, DesktopAuthCallbackParams, DesktopAuthCallbackResponse,
    DesktopAuthStartResponse,
};

async fn load_credentials_for_state(
    data_dir: &str,
) -> Option<crate::infrastructure::cloud::DeviceCredentials> {
    #[cfg(not(test))]
    {
        crate::infrastructure::cloud_reporter::CloudReporter::load_credentials(data_dir).await
    }
    #[cfg(test)]
    {
        let path = std::path::Path::new(data_dir).join(".identity.json");
        let content = tokio::fs::read_to_string(&path).await.ok()?;
        serde_json::from_str(&content).ok()
    }
}

async fn logout_for_state(
    data_dir: &str,
) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    #[cfg(not(test))]
    {
        crate::infrastructure::cloud_reporter::CloudReporter::logout(data_dir).await
    }
    #[cfg(test)]
    {
        let path = std::path::Path::new(data_dir).join(".identity.json");
        if path.exists() {
            tokio::fs::remove_file(&path).await?;
            Ok(true)
        } else {
            Ok(false)
        }
    }
}

#[utoipa::path(
    tag = "System",
    get,
    path = "/api/v1/system/cloud/status",
    operation_id = "get_cloud_status",
    summary = "Get Cloud reporting and device enrollment status",
    description = "Returns current enrollment credentials, hardware fingerprint, cloud endpoint URL, and last synchronization state.",
    responses(
        (status = 200, description = "Cloud reporting status retrieved successfully", body = CloudStatusResponse)
    )
)]
pub async fn get_cloud_status(State(state): State<crate::AppState>) -> impl IntoResponse {
    let cloud_url = state.config.cloud_url.clone();
    let enabled = cloud_url.is_some();
    let creds = load_credentials_for_state(&state.config.data_dir).await;
    let fingerprint =
        crate::infrastructure::cloud_reporter::CloudReporter::generate_machine_fingerprint();

    let (
        enrolled,
        device_id,
        device_name,
        user_email,
        workspace_id,
        workspace_slug,
        workspace_name,
        workspace_role,
    ) = match creds {
        Some(c) => (
            true,
            Some(c.device_id),
            Some(c.name),
            c.email,
            c.workspace_id,
            c.workspace_slug,
            c.workspace_name,
            c.workspace_role,
        ),
        None => (false, None, None, None, None, None, None, None),
    };

    (
        StatusCode::OK,
        Json(CloudStatusResponse {
            enabled,
            cloud_url,
            enrolled,
            device_id,
            device_name,
            machine_fingerprint: fingerprint,
            heartbeat_interval_secs: state.config.cloud_heartbeat_interval_secs,
            user_email,
            workspace_id,
            workspace_slug,
            workspace_name,
            workspace_role,
        }),
    )
        .into_response()
}

#[utoipa::path(
    tag = "System",
    post,
    path = "/api/v1/system/cloud/sync",
    operation_id = "trigger_cloud_sync",
    summary = "Trigger immediate inventory and heartbeat sync to Cloud",
    description = "Forces an immediate snapshot of local SQLite browser profiles and system telemetry to be sent to Cloud central hub.",
    responses(
        (status = 200, description = "Sync completed or attempted", body = CloudSyncResponse)
    )
)]
pub async fn trigger_cloud_sync(State(state): State<crate::AppState>) -> impl IntoResponse {
    match crate::infrastructure::cloud_reporter::CloudReporter::sync_inventory_and_heartbeat(&state)
        .await
    {
        Ok(res) => (
            StatusCode::OK,
            Json(CloudSyncResponse {
                success: res.success,
                enrolled: res.enrolled,
                device_id: res.device_id,
                browsers_synced: res.browsers_synced,
                heartbeat_sent: res.heartbeat_sent,
                message: res.message,
            }),
        )
            .into_response(),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(CloudSyncResponse {
                success: false,
                enrolled: false,
                device_id: "".to_string(),
                browsers_synced: 0,
                heartbeat_sent: false,
                message: e.to_string(),
            }),
        )
            .into_response(),
    }
}

#[utoipa::path(
    tag = "System",
    post,
    path = "/api/v1/system/cloud/login",
    operation_id = "cloud_login",
    summary = "Enroll and authenticate this runner with Cloud",
    description = "Authenticates this desktop runner with Cloud using an enrollment token or JWT and stores credentials locally.",
    request_body = CloudLoginRequest,
    responses(
        (status = 200, description = "Successfully enrolled desktop", body = CloudLoginResponse),
        (status = 400, description = "Enrollment failed or invalid parameters", body = CloudLoginResponse)
    )
)]
pub async fn cloud_login(
    State(state): State<crate::AppState>,
    Json(payload): Json<CloudLoginRequest>,
) -> impl IntoResponse {
    let cloud_url = payload.cloud_url.or_else(|| state.config.cloud_url.clone());

    let is_otp = payload.otp.unwrap_or(false);

    match crate::commands::cloud::login(
        cloud_url,
        payload.email,
        payload.password,
        is_otp,
        payload.code,
        payload.token,
        payload.workspace,
        payload.name,
        payload.api_key,
        crate::ui::OutputFormat::Json,
    )
    .await
    {
        Ok(()) => {
            let creds = crate::infrastructure::cloud_reporter::CloudReporter::load_credentials(
                &state.config.data_dir,
            )
            .await;
            if let Some(c) = creds {
                (
                    StatusCode::OK,
                    Json(CloudLoginResponse {
                        success: true,
                        enrolled: true,
                        device_id: c.device_id,
                        workspace_id: c.workspace_id,
                        workspace_slug: c.workspace_slug,
                        workspace_name: c.workspace_name,
                        workspace_role: c.workspace_role,
                        user_email: c.email,
                        name: c.name,
                        message: "Desktop authenticated and paired successfully with Cloud"
                            .to_string(),
                    }),
                )
                    .into_response()
            } else {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(CloudLoginResponse {
                        success: false,
                        enrolled: false,
                        device_id: "".to_string(),
                        workspace_id: None,
                        workspace_slug: None,
                        workspace_name: None,
                        workspace_role: None,
                        user_email: None,
                        name: "".to_string(),
                        message: "Enrollment succeeded but failed to reload credentials"
                            .to_string(),
                    }),
                )
                    .into_response()
            }
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(CloudLoginResponse {
                success: false,
                enrolled: false,
                device_id: "".to_string(),
                workspace_id: None,
                workspace_slug: None,
                workspace_name: None,
                workspace_role: None,
                user_email: None,
                name: "".to_string(),
                message: format!("Enrollment failed: {}", e),
            }),
        )
            .into_response(),
    }
}

#[utoipa::path(
    tag = "System",
    post,
    path = "/api/v1/system/cloud/logout",
    operation_id = "cloud_logout",
    summary = "Disconnect and unenroll this runner from Cloud",
    description = "Removes locally stored device credentials, disconnecting this desktop from Cloud.",
    responses(
        (status = 200, description = "Successfully logged out", body = CloudLogoutResponse)
    )
)]
pub async fn cloud_logout(State(state): State<crate::AppState>) -> impl IntoResponse {
    match logout_for_state(&state.config.data_dir).await {
        Ok(_) => {
            let _ = state.tx.send(
                serde_json::json!({
                    "type": "auth_state_changed",
                    "isAuthenticated": false,
                    "message": "Logged out from Cloud"
                })
                .to_string(),
            );

            (
                StatusCode::OK,
                Json(CloudLogoutResponse {
                    success: true,
                    message: "Successfully logged out and disconnected from Cloud".to_string(),
                }),
            )
                .into_response()
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(CloudLogoutResponse {
                success: false,
                message: format!("Failed to remove credentials: {}", e),
            }),
        )
            .into_response(),
    }
}

#[utoipa::path(
    tag = "System",
    post,
    path = "/api/v1/system/cloud/auth/start",
    operation_id = "start_desktop_auth",
    summary = "Initiate Desktop SSO authorization flow via Admin",
    description = "Generates authorization URL for Admin portal with local loopback configuration.",
    responses(
        (status = 200, description = "Desktop auth URL generated successfully", body = DesktopAuthStartResponse)
    )
)]
pub async fn start_desktop_auth(State(_state): State<crate::AppState>) -> impl IntoResponse {
    let nonce = uuid::Uuid::new_v4().to_string();
    let hostname = std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "Local-Desktop".to_string());
    let port = 8765;
    let auth_url = format!(
        "https://operon.tuquet.com/auth/desktop?client_id=desktop&state={}&port={}&machine_name={}",
        nonce, port, hostname
    );

    // Record nonce in memory with TTL cleanup (10 minutes)
    if let Ok(mut map) = PENDING_AUTH_NONCES.lock() {
        let now = Instant::now();
        map.retain(|_, created_at| now.duration_since(*created_at) < Duration::from_secs(600));
        map.insert(nonce.clone(), now);
    }

    (
        StatusCode::OK,
        Json(DesktopAuthStartResponse {
            auth_url,
            state: nonce,
            port,
        }),
    )
        .into_response()
}

async fn process_desktop_auth_payload(
    state: &crate::AppState,
    params: &DesktopAuthCallbackParams,
) -> Result<(Option<String>, Option<String>), (StatusCode, String)> {
    // 1. Validate CSRF state nonce (fail closed if missing, blank, unknown, expired, or lock poisoned)
    let is_valid_state = match params
        .state
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(st) => {
            if let Ok(mut map) = PENDING_AUTH_NONCES.lock() {
                let now = Instant::now();
                map.retain(|_, created_at| {
                    now.duration_since(*created_at) < Duration::from_secs(600)
                });
                map.remove(st).is_some()
            } else {
                false
            }
        }
        None => false,
    };

    if !is_valid_state {
        return Err((
            StatusCode::BAD_REQUEST,
            "CSRF state nonce is invalid or expired".to_string(),
        ));
    }

    // 2. Validate token and persist session
    if let Some(ref token) = params.token {
        let workspace_id = params.workspace_id.clone();
        let data_dir = state.config.data_dir.clone();
        let cloud_url = crate::infrastructure::cloud::resolve_supabase_url(
            state.config.cloud_url.as_deref(),
            None,
        )
        .map_err(|e| (StatusCode::BAD_REQUEST, e))?;

        let client = crate::infrastructure::cloud::CloudApiClient::build_http_client();
        let anon_key = crate::infrastructure::cloud::resolve_supabase_anon_key(None)
            .map_err(|e| (StatusCode::BAD_REQUEST, e))?;

        match crate::infrastructure::cloud::SupabaseAuthClient::validate_token(
            &client, &cloud_url, &anon_key, token,
        )
        .await
        {
            Ok(user) => {
                let mut creds = crate::infrastructure::cloud::CredentialStore::load(&data_dir)
                    .await
                    .unwrap_or_default();
                creds.user_id = Some(user.id.clone());
                creds.email = user.email.clone();
                creds.access_token = Some(token.clone());
                if let Some(ref rt) = params.refresh_token {
                    creds.refresh_token = Some(rt.clone());
                }
                creds.cloud_url = Some(cloud_url);
                creds.api_key = Some(anon_key);
                if let Some(ref t) = workspace_id {
                    creds.workspace_id = Some(t.clone());
                }

                let _ =
                    crate::infrastructure::cloud::CredentialStore::save(&data_dir, &creds).await;

                // Broadcast SSE event
                let _ = state.tx.send(
                    serde_json::json!({
                        "type": "auth_state_changed",
                        "isAuthenticated": true,
                        "userEmail": user.email,
                        "workspaceId": workspace_id,
                        "message": "Authenticated with Admin successfully"
                    })
                    .to_string(),
                );

                Ok((user.email, workspace_id))
            }
            Err(e) => Err((
                StatusCode::UNAUTHORIZED,
                format!("Token validation failed: {}", e),
            )),
        }
    } else {
        Err((
            StatusCode::BAD_REQUEST,
            "Missing authentication token".to_string(),
        ))
    }
}

#[utoipa::path(
    tag = "System",
    get,
    path = "/api/v1/auth/callback",
    operation_id = "desktop_auth_callback",
    summary = "Handle loopback authorization callback from Admin (GET redirect)",
    description = "Receives delegated session token from Admin consent screen via URL redirect, saves to local keystore, and renders success page.",
    params(
        DesktopAuthCallbackParams
    ),
    responses(
        (status = 200, description = "Authorization callback received and processed")
    )
)]
pub async fn desktop_auth_callback(
    State(state): State<crate::AppState>,
    axum::extract::Query(params): axum::extract::Query<DesktopAuthCallbackParams>,
) -> impl IntoResponse {
    match process_desktop_auth_payload(&state, &params).await {
        Ok(_) => {
            let html = r#"<!DOCTYPE html>
<html>
<head>
  <meta charset="utf-8">
  <title>Desk Connected</title>
  <style>
    body { font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif; display: flex; align-items: center; justify-content: center; height: 100vh; margin: 0; background: #f8fafc; }
    .card { text-align: center; background: white; padding: 2.5rem; border-radius: 1rem; box-shadow: 0 10px 15px -3px rgba(0, 0, 0, 0.1); max-width: 420px; }
    h2 { color: #0284c7; margin-top: 0; margin-bottom: 0.5rem; }
    p { color: #64748b; margin-bottom: 1.5rem; }
    .hint { color: #94a3b8; font-size: 0.875rem; }
  </style>
</head>
<body>
  <div class="card">
    <h2>Desk Connected!</h2>
    <p>Your desktop is now securely paired with Admin.</p>
    <div class="hint">You can safely close this browser tab.</div>
  </div>
  <script>setTimeout(() => window.close(), 1500);</script>
</body>
</html>"#;
            (
                StatusCode::OK,
                [("content-type", "text/html; charset=utf-8")],
                html.to_string(),
            )
                .into_response()
        }
        Err((code, msg)) => {
            let html = format!(
                r#"<!DOCTYPE html><html><body style="font-family: sans-serif; text-align: center; padding: 3rem;">
                <h2 style="color: #ef4444;">Authentication failed ({})</h2>
                <p>{}</p>
                <p>Please reopen Desk and try again.</p></body></html>"#,
                code, msg
            );
            (code, [("content-type", "text/html; charset=utf-8")], html).into_response()
        }
    }
}

#[utoipa::path(
    tag = "System",
    post,
    path = "/api/v1/auth/callback",
    operation_id = "desktop_auth_callback_post",
    summary = "Handle loopback authorization callback from Admin (POST JSON body)",
    description = "Securely receives delegated session token in JSON body to prevent token exposure in URLs and browser history.",
    request_body = DesktopAuthCallbackParams,
    responses(
        (status = 200, description = "Authorization callback received and processed successfully", body = DesktopAuthCallbackResponse),
        (status = 400, description = "Invalid or expired state nonce", body = DesktopAuthCallbackResponse),
        (status = 401, description = "Token validation failed", body = DesktopAuthCallbackResponse)
    )
)]
pub async fn desktop_auth_callback_post(
    State(state): State<crate::AppState>,
    Json(params): Json<DesktopAuthCallbackParams>,
) -> impl IntoResponse {
    match process_desktop_auth_payload(&state, &params).await {
        Ok((user_email, workspace_id)) => (
            StatusCode::OK,
            Json(DesktopAuthCallbackResponse {
                success: true,
                message: "Desktop paired successfully with Admin".to_string(),
                user_email,
                workspace_id,
            }),
        )
            .into_response(),
        Err((code, msg)) => (
            code,
            Json(DesktopAuthCallbackResponse {
                success: false,
                message: msg,
                user_email: None,
                workspace_id: None,
            }),
        )
            .into_response(),
    }
}

#[cfg(test)]
mod tests {
    use crate::AppState;
    use crate::api::routes::create_router;
    use crate::config::AppConfig;
    use crate::infrastructure::db::OperonDbPool;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use serde_json::{Value, json};
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::Arc;
    use tower::ServiceExt;

    struct TempDirGuard(PathBuf);
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn create_isolated_state() -> (AppState, TempDirGuard) {
        let dir = std::env::temp_dir().join(format!(
            "operon_cloud_handler_test_{}_{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        let db = OperonDbPool::new_in_memory().unwrap();
        let mut cfg = AppConfig::load();
        cfg.data_dir = dir.to_string_lossy().to_string();
        cfg.cloud_url = None;
        let (tx, _rx) = tokio::sync::broadcast::channel(16);
        let (worker_tx, _worker_rx) = tokio::sync::broadcast::channel(16);

        let state = AppState {
            db,
            config: Arc::new(cfg),
            tx,
            worker_tx,
            active_jobs: Arc::new(tokio::sync::RwLock::new(HashMap::new())),
            daemon_token: None,
        };
        (state, TempDirGuard(dir))
    }

    #[tokio::test]
    async fn test_get_cloud_status_unauthenticated() {
        let (state, _guard) = create_isolated_state();
        let app = create_router(state);

        let res = app
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/v1/system/cloud/status")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let payload: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(payload["enrolled"], json!(false));
        assert!(payload["deviceId"].is_null());
    }

    #[tokio::test]
    async fn test_start_desktop_auth_returns_state_nonce() {
        let (state, _guard) = create_isolated_state();
        let app = create_router(state);

        let res = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/system/cloud/auth/start")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let payload: Value = serde_json::from_slice(&bytes).unwrap();
        let nonce = payload["state"].as_str().unwrap();
        assert!(!nonce.is_empty());
        let auth_url = payload["authUrl"].as_str().unwrap();
        assert!(
            auth_url.contains(&format!("state={}", nonce)),
            "authUrl '{}' missing state nonce '{}'",
            auth_url,
            nonce
        );
    }

    #[tokio::test]
    async fn test_cloud_logout_without_identity_file_succeeds() {
        let (state, _guard) = create_isolated_state();
        let app = create_router(state);

        let res = app
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/system/cloud/logout")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
            .await
            .unwrap();
        let payload: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(payload["success"], json!(true));
    }
}
