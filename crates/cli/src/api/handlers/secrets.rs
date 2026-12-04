//! HTTP surface for the local encrypted **Secret Store**.
//!
//! - `/secrets`                    → local Secret Store status
//! - `/secrets/credentials`        → list/set local encrypted credentials
//! - `/secrets/credentials/{name}` → remove a credential row
//!
//! Values are never returned in plaintext — only names are exposed.

use axum::{
    Json,
    extract::{Path as AxumPath, State},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::AppState;
use crate::core::error::ApiError;
use crate::core::secrets::SecretStore;

#[derive(Debug, Serialize, ToSchema)]
pub struct SecretRow {
    pub name: String,
}

/// Status of the local encrypted Secret Store.
#[derive(Debug, Serialize, ToSchema)]
pub struct SecretStoreStatus {
    pub store_path: String,
    pub local_count: usize,
}

/// Listing of locally stored credential names.
#[derive(Debug, Serialize, ToSchema)]
pub struct CredentialList {
    pub local: Vec<SecretRow>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SetSecretRequest {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SecretOpResult {
    pub ok: bool,
    pub affected: usize,
    pub message: String,
}

fn store_for_state(state: &AppState) -> SecretStore {
    let base = std::path::Path::new(&state.config.data_dir);
    let system_dir = if base.file_name().and_then(|s| s.to_str()) == Some("data") {
        base.parent().unwrap_or(base).join("system")
    } else {
        base.join("system")
    };
    SecretStore::with_dir(system_dir)
}

/// GET /api/v1/secrets — local Secret Store status (no secret material).
#[utoipa::path(
    tag = "Secrets",
    get,
    path = "/api/v1/secrets",
    operation_id = "get_secret_store_status",
    summary = "Secret Store status",
    description = "Returns the local Secret Store status (store path and count). Never returns secret material.",
    responses(
        (status = 200, description = "Secret Store status", body = SecretStoreStatus),
        (status = 500, description = "Store error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn get_secrets(
    State(state): State<AppState>,
) -> Result<Json<SecretStoreStatus>, ApiError> {
    let s = store_for_state(&state);
    let local = s.load_all().map_err(ApiError::Internal)?;

    Ok(Json(SecretStoreStatus {
        store_path: s.dir().join("secrets.json").display().to_string(),
        local_count: local.len(),
    }))
}

/// GET /api/v1/secrets/credentials — list local credential names.
#[utoipa::path(
    tag = "Secrets",
    get,
    path = "/api/v1/secrets/credentials",
    operation_id = "list_credentials",
    summary = "List credentials",
    description = "Lists locally stored credential names. Values are never returned.",
    responses(
        (status = 200, description = "Credential names", body = CredentialList),
        (status = 500, description = "Store error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn list_credentials(
    State(state): State<AppState>,
) -> Result<Json<CredentialList>, ApiError> {
    let s = store_for_state(&state);
    let local = s.load_all().map_err(ApiError::Internal)?;

    Ok(Json(CredentialList {
        local: local.into_keys().map(|name| SecretRow { name }).collect(),
    }))
}

/// POST /api/v1/secrets/credentials — create or update a credential (stored locally, encrypted).
#[utoipa::path(
    tag = "Secrets",
    post,
    path = "/api/v1/secrets/credentials",
    operation_id = "set_credential",
    summary = "Create or update a credential",
    description = "Stores a credential locally, encrypted at rest (AES-256-GCM).",
    request_body = SetSecretRequest,
    responses(
        (status = 200, description = "Stored", body = SecretOpResult),
        (status = 400, description = "Invalid request", body = crate::core::error::ApiErrorResponse),
        (status = 500, description = "Store error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn set_secret(
    State(state): State<AppState>,
    Json(req): Json<SetSecretRequest>,
) -> Result<Json<SecretOpResult>, ApiError> {
    if req.name.trim().is_empty() {
        return Err(ApiError::BadRequest(
            "Credential name must not be empty".into(),
        ));
    }
    let s = store_for_state(&state);
    s.set(req.name.trim(), &req.value)
        .map_err(ApiError::Internal)?;
    Ok(Json(SecretOpResult {
        ok: true,
        affected: 1,
        message: format!(
            "Credential '{}' stored locally (encrypted).",
            req.name.trim()
        ),
    }))
}

/// DELETE /api/v1/secrets/credentials/{name}
#[utoipa::path(
    tag = "Secrets",
    delete,
    path = "/api/v1/secrets/credentials/{name}",
    operation_id = "delete_credential",
    summary = "Delete a credential",
    description = "Removes a credential from the local store.",
    responses(
        (status = 200, description = "Removed", body = SecretOpResult),
        (status = 500, description = "Store error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn delete_secret(
    State(state): State<AppState>,
    AxumPath(name): AxumPath<String>,
) -> Result<Json<SecretOpResult>, ApiError> {
    let s = store_for_state(&state);
    let existed = s.remove(&name).map_err(ApiError::Internal)?;
    Ok(Json(SecretOpResult {
        ok: existed,
        affected: usize::from(existed),
        message: if existed {
            format!("Credential '{}' removed.", name)
        } else {
            format!("Credential '{}' not found.", name)
        },
    }))
}

#[cfg(test)]
mod tests {
    use crate::AppState;
    use crate::api::routes::create_router;
    use crate::config::AppConfig;
    use crate::core::ports::NoopProfileSync;
    use crate::infrastructure::db::OperonDbPool;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use serde_json::{Value, json};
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
            "operon_secrets_test_{}_{}",
            std::process::id(),
            uuid::Uuid::new_v4()
        ));
        std::fs::create_dir_all(&dir).unwrap();

        let db = OperonDbPool::new_in_memory().unwrap();
        let mut cfg = AppConfig::load();
        cfg.data_dir = dir.to_string_lossy().to_string();
        let (tx, _rx) = tokio::sync::broadcast::channel(16);

        let state = AppState {
            db,
            config: Arc::new(cfg),
            tx,
            profile_sync: Arc::new(NoopProfileSync),
            daemon_token: None,
        };
        (state, TempDirGuard(dir))
    }

    #[tokio::test]
    async fn test_get_secrets_local_status() {
        let (state, _guard) = create_isolated_state();
        let app = create_router(state);

        let res = app
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/v1/secrets")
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
        assert_eq!(payload["local_count"], json!(0));
        assert!(payload["store_path"].is_string());
    }

    #[tokio::test]
    async fn test_secrets_post_list_and_delete_roundtrip() {
        let (state, _guard) = create_isolated_state();
        let app = create_router(state);

        let set_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/secrets/credentials")
                    .header("Content-Type", "application/json")
                    .body(Body::from(
                        json!({
                            "name": "API_TOKEN",
                            "value": "super-secret-plaintext-value"
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(set_res.status(), StatusCode::OK);
        let set_bytes = axum::body::to_bytes(set_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let set_json: Value = serde_json::from_slice(&set_bytes).unwrap();
        assert_eq!(set_json["ok"], json!(true));
        assert_eq!(set_json["affected"], json!(1));

        let list_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/v1/secrets/credentials")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list_res.status(), StatusCode::OK);
        let list_bytes = axum::body::to_bytes(list_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let list_raw = String::from_utf8(list_bytes.to_vec()).unwrap();
        assert!(
            !list_raw.contains("super-secret-plaintext-value"),
            "plaintext leaked in credentials list response"
        );
        let list_json: Value = serde_json::from_str(&list_raw).unwrap();
        let local = list_json["local"].as_array().unwrap();
        assert_eq!(local.len(), 1);
        assert_eq!(local[0]["name"], json!("API_TOKEN"));

        let del_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri("/api/v1/secrets/credentials/API_TOKEN")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(del_res.status(), StatusCode::OK);

        let list_after = app
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/v1/secrets/credentials")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let after_bytes = axum::body::to_bytes(list_after.into_body(), usize::MAX)
            .await
            .unwrap();
        let after_json: Value = serde_json::from_slice(&after_bytes).unwrap();
        assert_eq!(after_json["local"].as_array().unwrap().len(), 0);
    }
}
