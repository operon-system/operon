//! HTTP handlers for revocable **Access Tokens** (`Authorization: Bearer opn_tok_...`).

use axum::{
    Json,
    extract::{Path as AxumPath, State},
};
use chrono::{Duration, Utc};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::AppState;
use crate::core::error::ApiError;
use crate::core::gateway_auth::generate_access_token;
use crate::infrastructure::db::AccessTokenRecord;

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AccessTokenListResponse {
    pub items: Vec<AccessTokenRecord>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateAccessTokenRequest {
    pub name: String,
    pub expires_in_days: Option<u32>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreateAccessTokenResponse {
    pub token: String,
    pub record: AccessTokenRecord,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeleteAccessTokenResponse {
    pub ok: bool,
    pub id: String,
}

/// GET /api/v1/access-tokens — list token metadata (never plaintext or hash).
#[utoipa::path(
    tag = "Access Tokens",
    get,
    path = "/api/v1/access-tokens",
    operation_id = "list_access_tokens",
    summary = "List access tokens",
    description = "Returns access token metadata without raw secret tokens or hashes.",
    responses(
        (status = 200, description = "Access tokens list", body = AccessTokenListResponse),
        (status = 500, description = "Database error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn list_access_tokens(
    State(state): State<AppState>,
) -> Result<Json<AccessTokenListResponse>, ApiError> {
    let items = state
        .db
        .read(|db| {
            db.access_tokens()
                .list()
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;
    Ok(Json(AccessTokenListResponse { items }))
}

/// POST /api/v1/access-tokens — create a persistent Bearer access token (raw value returned once).
#[utoipa::path(
    tag = "Access Tokens",
    post,
    path = "/api/v1/access-tokens",
    operation_id = "create_access_token",
    summary = "Create access token",
    description = "Issues a new revocable Bearer access token. The raw token is returned only once.",
    request_body = CreateAccessTokenRequest,
    responses(
        (status = 200, description = "Access token created", body = CreateAccessTokenResponse),
        (status = 400, description = "Invalid request", body = crate::core::error::ApiErrorResponse),
        (status = 500, description = "Database error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn create_access_token(
    State(state): State<AppState>,
    Json(req): Json<CreateAccessTokenRequest>,
) -> Result<Json<CreateAccessTokenResponse>, ApiError> {
    let trimmed_name = req.name.trim().to_string();
    if trimmed_name.is_empty() || trimmed_name.len() > 100 {
        return Err(ApiError::BadRequest(
            "Access token name must be 1 to 100 characters".to_string(),
        ));
    }

    if let Some(days) = req.expires_in_days
        && (days == 0 || days > 3650)
    {
        return Err(ApiError::BadRequest(
            "expiresInDays must be between 1 and 3650".to_string(),
        ));
    }

    let now = Utc::now();
    let created_at = now.to_rfc3339();
    let expires_at = req
        .expires_in_days
        .map(|days| (now + Duration::days(i64::from(days))).to_rfc3339());

    let id = format!("atk_{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
    let (raw_token, token_prefix, token_hash) = generate_access_token();

    let record = state
        .db
        .write(move |db| {
            db.access_tokens()
                .create(
                    &id,
                    &trimmed_name,
                    &token_prefix,
                    &token_hash,
                    expires_at.as_deref(),
                    &created_at,
                )
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;

    Ok(Json(CreateAccessTokenResponse {
        token: raw_token,
        record,
    }))
}

/// POST /api/v1/access-tokens/{id}/revoke — revoke an access token immediately.
#[utoipa::path(
    tag = "Access Tokens",
    post,
    path = "/api/v1/access-tokens/{id}/revoke",
    operation_id = "revoke_access_token",
    summary = "Revoke access token",
    description = "Marks an access token as revoked so future Bearer requests fail.",
    responses(
        (status = 200, description = "Access token revoked", body = AccessTokenRecord),
        (status = 404, description = "Token not found", body = crate::core::error::ApiErrorResponse),
        (status = 500, description = "Database error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn revoke_access_token(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<AccessTokenRecord>, ApiError> {
    let revoked_at = Utc::now().to_rfc3339();
    let updated = state
        .db
        .write(move |db| {
            db.access_tokens()
                .revoke(&id, &revoked_at)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;

    match updated {
        Some(record) => Ok(Json(record)),
        None => Err(ApiError::NotFound("Access token not found".to_string())),
    }
}

/// DELETE /api/v1/access-tokens/{id} — remove an access token row permanently.
#[utoipa::path(
    tag = "Access Tokens",
    delete,
    path = "/api/v1/access-tokens/{id}",
    operation_id = "delete_access_token",
    summary = "Delete access token",
    description = "Deletes an access token record from local storage.",
    responses(
        (status = 200, description = "Access token deleted", body = DeleteAccessTokenResponse),
        (status = 404, description = "Token not found", body = crate::core::error::ApiErrorResponse),
        (status = 500, description = "Database error", body = crate::core::error::ApiErrorResponse)
    )
)]
pub async fn delete_access_token(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<String>,
) -> Result<Json<DeleteAccessTokenResponse>, ApiError> {
    let id_for_db = id.clone();
    let deleted = state
        .db
        .write(move |db| {
            db.access_tokens()
                .delete(&id_for_db)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await?;

    if !deleted {
        return Err(ApiError::NotFound("Access token not found".to_string()));
    }

    Ok(Json(DeleteAccessTokenResponse { ok: true, id }))
}

#[cfg(test)]
mod tests {
    use crate::AppState;
    use crate::api::routes::create_router;
    use crate::config::AppConfig;
    use crate::core::gateway_auth::hash_access_token;
    use crate::infrastructure::db::OperonDbPool;
    use axum::body::Body;
    use axum::http::{Request, StatusCode};
    use chrono::{Duration, Utc};
    use serde_json::{Value, json};
    use std::sync::Arc;
    use tower::ServiceExt;

    fn create_protected_state() -> AppState {
        let (tx, _rx) = tokio::sync::broadcast::channel(16);
        let db = OperonDbPool::new_in_memory().unwrap();
        let config = Arc::new(AppConfig::load());
        AppState {
            db,
            config,
            tx,
            gateway_token: Some("internal-loopback-gateway-token".to_string()),
        }
    }

    #[tokio::test]
    async fn test_access_token_lifecycle_and_bearer_auth() {
        let state = create_protected_state();
        let app = create_router(state.clone());

        // Create token via internal gateway token
        let create_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/access-tokens")
                    .header("Authorization", "Bearer internal-loopback-gateway-token")
                    .header("Content-Type", "application/json")
                    .body(Body::from(
                        json!({
                            "name": "Local n8n Worker",
                            "expiresInDays": 30
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(create_res.status(), StatusCode::OK);
        let create_bytes = axum::body::to_bytes(create_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let created: Value = serde_json::from_slice(&create_bytes).unwrap();
        let raw_token = created["token"].as_str().unwrap().to_string();
        assert!(raw_token.starts_with("opn_tok_"));
        let token_id = created["record"]["id"].as_str().unwrap().to_string();
        assert_eq!(created["record"]["status"], json!("active"));
        assert_eq!(created["record"]["tokenPrefix"].as_str().unwrap().len(), 12);

        // New Bearer token authenticates protected endpoints
        let api_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/v1/browsers")
                    .header("Authorization", format!("Bearer {raw_token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(api_res.status(), StatusCode::OK);

        // Give spawned touch_last_used task a moment to complete
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;

        // Listing never exposes raw token or hash, and records lastUsedAt
        let list_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/v1/access-tokens")
                    .header("Authorization", format!("Bearer {raw_token}"))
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
        assert!(!list_raw.contains(&raw_token));
        let list_json: Value = serde_json::from_str(&list_raw).unwrap();
        assert!(list_json["items"][0]["lastUsedAt"].is_string());

        // Revoke token -> immediate 401 on protected endpoint
        let revoke_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/access-tokens/{token_id}/revoke"))
                    .header("Authorization", "Bearer internal-loopback-gateway-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(revoke_res.status(), StatusCode::OK);
        let revoke_bytes = axum::body::to_bytes(revoke_res.into_body(), usize::MAX)
            .await
            .unwrap();
        let revoked: Value = serde_json::from_slice(&revoke_bytes).unwrap();
        assert_eq!(revoked["status"], json!("revoked"));

        let after_revoke_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/v1/browsers")
                    .header("Authorization", format!("Bearer {raw_token}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(after_revoke_res.status(), StatusCode::UNAUTHORIZED);

        // Expired token inserted directly also yields 401
        let expired_raw = "opn_tok_expired_test_token";
        let expired_hash = hash_access_token(expired_raw);
        let past = (Utc::now() - Duration::hours(1)).to_rfc3339();
        let now_str = Utc::now().to_rfc3339();
        state
            .db
            .write(move |db| {
                db.access_tokens()
                    .create(
                        "atk_expired_1",
                        "Expired",
                        "opn_tok_expi",
                        &expired_hash,
                        Some(&past),
                        &now_str,
                    )
                    .map_err(|e| crate::core::error::ApiError::DatabaseError(e.to_string()))
            })
            .await
            .unwrap();

        let expired_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri("/api/v1/browsers")
                    .header("Authorization", format!("Bearer {expired_raw}"))
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(expired_res.status(), StatusCode::UNAUTHORIZED);

        // Delete removes token cleanly
        let del_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("DELETE")
                    .uri(format!("/api/v1/access-tokens/{token_id}"))
                    .header("Authorization", "Bearer internal-loopback-gateway-token")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(del_res.status(), StatusCode::OK);
    }
}
