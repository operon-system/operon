//! HTTP surface for the local encrypted **Secret Store** (schema `secrets`).
//!
//! Route naming follows the database schema / table names (see
//! `docs/en/console/specs/SPEC-core-route-foundation.md` §5.1):
//!
//! - `/secrets`                       → schema-level status
//! - `/secrets/credentials`           → table `secrets.credentials`
//! - `/secrets/credentials/{name}`    → one credential row
//! - `/secrets/workspace-keys/rotate`    → table `secrets.workspace_keys` (rotate the workspace DEK)
//!
//! Consumed by the desktop console (`opn desktop`). Values are never returned in
//! plaintext by this API — only names/metadata (zero-knowledge; see SPEC-secret-store).

use axum::{
    Json,
    extract::{Path as AxumPath, State},
};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::AppState;
use crate::core::error::ApiError;
use crate::core::secrets::{DeviceKeypair, SecretStore};
use crate::infrastructure::cloud::SecretClient;

#[derive(Debug, Serialize, ToSchema)]
pub struct SecretRow {
    pub name: String,
    pub key_version: Option<i64>,
}

/// Schema-level status of the Secret Store (`secrets`).
#[derive(Debug, Serialize, ToSchema)]
pub struct SecretStoreStatus {
    pub store_path: String,
    pub device_public_key: Option<String>,
    pub enrolled: bool,
    pub local_count: usize,
    pub cloud_count: usize,
    pub cloud_error: Option<String>,
}

/// Listing of the `secrets.credentials` resource.
#[derive(Debug, Serialize, ToSchema)]
pub struct CredentialList {
    pub local: Vec<SecretRow>,
    pub cloud: Vec<SecretRow>,
    pub cloud_error: Option<String>,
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
    #[cfg(not(test))]
    {
        let _ = state;
        SecretStore::new()
    }
    #[cfg(test)]
    {
        SecretStore::with_dir(std::path::PathBuf::from(&state.config.data_dir))
    }
}

async fn connect_client_for_state(
    state: &AppState,
    dir: &std::path::Path,
) -> Result<SecretClient, String> {
    #[cfg(not(test))]
    {
        let _ = state;
        SecretClient::connect(dir).await
    }
    #[cfg(test)]
    {
        let _ = dir;
        let identity = std::path::Path::new(&state.config.data_dir).join(".identity.json");
        if !identity.exists() {
            return Err("Desktop not enrolled with Cloud. Run `opn auth login` first.".to_string());
        }
        SecretClient::connect(dir).await
    }
}

/// GET /api/v1/secrets — schema-level status (no secret material).
#[utoipa::path(
    tag = "Secrets",
    get,
    path = "/api/v1/secrets",
    operation_id = "get_secret_store_status",
    summary = "Secret Store status",
    description = "Returns the local Secret Store status (store path, device X25519 public key, cloud enrollment, counts). Never returns secret material.",
    responses(
        (status = 200, description = "Secret Store status", body = SecretStoreStatus),
        (status = 400, description = "Invalid request", body = crate::core::error::ApiErrorResponse),
        (status = 500, description = "Store error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn get_secrets(
    State(state): State<AppState>,
) -> Result<Json<SecretStoreStatus>, ApiError> {
    let s = store_for_state(&state);
    let local = s.load_all().map_err(ApiError::Internal)?;
    let device_public_key = DeviceKeypair::load_or_create(s.dir())
        .ok()
        .map(|k| k.public_b64());

    let mut cloud_count = 0;
    let mut cloud_error = None;
    let mut enrolled = false;
    match connect_client_for_state(&state, s.dir()).await {
        Ok(client) => {
            enrolled = true;
            match client.remote_list().await {
                Ok(rows) => cloud_count = rows.len(),
                Err(e) => cloud_error = Some(e),
            }
        }
        Err(e) => cloud_error = Some(e),
    }

    Ok(Json(SecretStoreStatus {
        store_path: s.dir().join("secrets.json").display().to_string(),
        device_public_key,
        enrolled,
        local_count: local.len(),
        cloud_count,
        cloud_error,
    }))
}

/// GET /api/v1/secrets/credentials — list `secrets.credentials` (local + cloud names).
#[utoipa::path(
    tag = "Secrets",
    get,
    path = "/api/v1/secrets/credentials",
    operation_id = "list_credentials",
    summary = "List credentials",
    description = "Lists credential names of the workspace (local + cloud). Values are never returned (schema `secrets.credentials`).",
    responses(
        (status = 200, description = "Credential names", body = CredentialList),
        (status = 400, description = "Invalid request", body = crate::core::error::ApiErrorResponse),
        (status = 500, description = "Store error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn list_credentials(
    State(state): State<AppState>,
) -> Result<Json<CredentialList>, ApiError> {
    let s = store_for_state(&state);
    let local = s.load_all().map_err(ApiError::Internal)?;

    let mut cloud = Vec::new();
    let mut cloud_error = None;
    if let Ok(client) = connect_client_for_state(&state, s.dir()).await {
        match client.remote_list().await {
            Ok(rows) => {
                cloud = rows
                    .into_iter()
                    .map(|r| SecretRow {
                        name: r.name,
                        key_version: Some(r.key_version),
                    })
                    .collect()
            }
            Err(e) => cloud_error = Some(e),
        }
    }

    Ok(Json(CredentialList {
        local: local
            .keys()
            .map(|n| SecretRow {
                name: n.clone(),
                key_version: None,
            })
            .collect(),
        cloud,
        cloud_error,
    }))
}

/// POST /api/v1/secrets/credentials — create or update a credential (stored locally, encrypted).
#[utoipa::path(
    tag = "Secrets",
    post,
    path = "/api/v1/secrets/credentials",
    operation_id = "set_credential",
    summary = "Create or update a credential",
    description = "Stores a credential locally, encrypted at rest (AES-256-GCM). Table `secrets.credentials`.",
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
    description = "Removes a credential from the local store. Table `secrets.credentials`.",
    responses(
        (status = 200, description = "Removed", body = SecretOpResult),
        (status = 400, description = "Invalid request", body = crate::core::error::ApiErrorResponse),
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

/// POST /api/v1/secrets/credentials/push — upload credentials, client-side encrypted.
#[utoipa::path(
    tag = "Secrets",
    post,
    path = "/api/v1/secrets/credentials/push",
    operation_id = "push_credentials",
    summary = "Push credentials to Cloud",
    description = "Registers the device X25519 key and uploads client-side-encrypted credentials. Table `secrets.credentials`.",
    responses(
        (status = 200, description = "Pushed", body = SecretOpResult),
        (status = 400, description = "Invalid request", body = crate::core::error::ApiErrorResponse),
        (status = 500, description = "Store error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn push_secrets(State(state): State<AppState>) -> Result<Json<SecretOpResult>, ApiError> {
    let s = store_for_state(&state);
    let map = s.load_all().map_err(ApiError::Internal)?;
    if map.is_empty() {
        return Ok(Json(SecretOpResult {
            ok: true,
            affected: 0,
            message: "No local credentials to push.".into(),
        }));
    }
    let client = connect_client_for_state(&state, s.dir())
        .await
        .map_err(ApiError::BadRequest)?;
    let n = client.push(&map).await.map_err(ApiError::Internal)?;
    Ok(Json(SecretOpResult {
        ok: true,
        affected: n,
        message: format!(
            "Pushed {} credential(s) to Cloud (client-side encrypted).",
            n
        ),
    }))
}

/// POST /api/v1/secrets/credentials/pull — receive the sealed DEK, fetch ciphertext, decrypt.
#[utoipa::path(
    tag = "Secrets",
    post,
    path = "/api/v1/secrets/credentials/pull",
    operation_id = "pull_credentials",
    summary = "Pull credentials from Cloud",
    description = "Receives the workspace DEK (sealed) and decrypts the workspace credentials locally. Table `secrets.credentials`.",
    responses(
        (status = 200, description = "Pulled", body = SecretOpResult),
        (status = 400, description = "Invalid request", body = crate::core::error::ApiErrorResponse),
        (status = 500, description = "Store error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn pull_secrets(State(state): State<AppState>) -> Result<Json<SecretOpResult>, ApiError> {
    let s = store_for_state(&state);
    let client = connect_client_for_state(&state, s.dir())
        .await
        .map_err(ApiError::BadRequest)?;
    let map = client.pull().await.map_err(ApiError::Internal)?;
    let n = map.len();
    s.save_all(&map).map_err(ApiError::Internal)?;
    Ok(Json(SecretOpResult {
        ok: true,
        affected: n,
        message: format!("Pulled {} credential(s) from Cloud (device-portable).", n),
    }))
}

/// POST /api/v1/secrets/workspace-keys/rotate — rotate the workspace DEK (`secrets.workspace_keys`).
#[utoipa::path(
    tag = "Secrets",
    post,
    path = "/api/v1/secrets/workspace-keys/rotate",
    operation_id = "rotate_workspace_dek",
    summary = "Rotate the workspace DEK",
    description = "Rotates the workspace DEK, re-encrypts every credential and re-seals the DEK for all registered devices. Table `secrets.workspace_keys`.",
    responses(
        (status = 200, description = "Rotated", body = SecretOpResult),
        (status = 400, description = "Invalid request", body = crate::core::error::ApiErrorResponse),
        (status = 500, description = "Store error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn rotate_secrets(
    State(state): State<AppState>,
) -> Result<Json<SecretOpResult>, ApiError> {
    let s = store_for_state(&state);
    let client = connect_client_for_state(&state, s.dir())
        .await
        .map_err(ApiError::BadRequest)?;
    let n = client.rotate().await.map_err(ApiError::Internal)? as usize;
    Ok(Json(SecretOpResult {
        ok: true,
        affected: n,
        message: format!(
            "Rotated the workspace DEK and re-encrypted {} secret(s).",
            n
        ),
    }))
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
            "operon_secrets_test_{}_{}",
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
    async fn test_get_secrets_unauthenticated_status() {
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
        assert_eq!(payload["enrolled"], json!(false));
        assert_eq!(payload["local_count"], json!(0));
        assert_eq!(payload["cloud_count"], json!(0));
        assert!(payload["device_public_key"].is_string());
    }

    #[tokio::test]
    async fn test_secrets_post_list_and_delete_roundtrip() {
        let (state, _guard) = create_isolated_state();
        let app = create_router(state);

        // 1. POST /api/v1/secrets/credentials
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

        // 2. GET /api/v1/secrets/credentials lists names without plaintext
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

        // 3. DELETE /api/v1/secrets/credentials/{name}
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
        let del_bytes = axum::body::to_bytes(del_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let del_json: Value = serde_json::from_slice(&del_bytes).unwrap();
        assert_eq!(del_json["ok"], json!(true));
        assert_eq!(del_json["affected"], json!(1));

        // 4. Verify removed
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
