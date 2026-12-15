use crate::AppState;
use crate::core::error::{ApiError, ApiErrorResponse};
use crate::core::gateway_auth::{ACCESS_TOKEN_PREFIX, constant_time_eq, hash_access_token};
use crate::infrastructure::db::is_timestamp_expired;
use axum::Json;
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Duration, Utc};

pub(crate) fn extract_bearer_from_headers(headers: &axum::http::HeaderMap) -> Option<&str> {
    let raw = headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    let trimmed = raw.trim();
    trimmed
        .strip_prefix("Bearer ")
        .or_else(|| trimmed.strip_prefix("bearer "))
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

fn should_touch_last_used(last_used_at: Option<&str>, now: DateTime<Utc>) -> bool {
    let Some(raw) = last_used_at.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    DateTime::parse_from_rfc3339(raw)
        .map(|dt| now.signed_duration_since(dt.with_timezone(&Utc)) >= Duration::seconds(60))
        .unwrap_or(true)
}

async fn verify_access_token(state: &AppState, bearer: &str) -> bool {
    if !bearer.starts_with(ACCESS_TOKEN_PREFIX) {
        return false;
    }

    let hash = hash_access_token(bearer);
    let Ok(Some(entry)) = state
        .db
        .read(move |db| {
            db.access_tokens()
                .find_by_hash(&hash)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await
    else {
        return false;
    };

    if entry.revoked_at.is_some() {
        return false;
    }

    let now = Utc::now();
    if is_timestamp_expired(entry.expires_at.as_deref(), now) {
        return false;
    }

    if should_touch_last_used(entry.last_used_at.as_deref(), now) {
        let db = state.db.clone();
        let token_id = entry.id;
        let ts = now.to_rfc3339();
        tokio::spawn(async move {
            let _ = db
                .write(move |conn| {
                    conn.access_tokens()
                        .touch_last_used(&token_id, &ts)
                        .map_err(|e| ApiError::DatabaseError(e.to_string()))
                })
                .await;
        });
    }

    true
}

/// Verifies a raw bearer secret against the gateway token or active SQLite access tokens.
pub(crate) async fn verify_bearer_secret(state: &AppState, expected: &str, bearer: &str) -> bool {
    constant_time_eq(bearer, expected) || verify_access_token(state, bearer).await
}

/// Enforces loopback gateway bearer token or persistent SQLite access token authentication on `/api/v1/*`
/// when `AppState.gateway_token` is configured.
pub async fn require_gateway_auth(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let Some(ref expected) = state.gateway_token else {
        return next.run(req).await;
    };

    if req.method() == Method::OPTIONS {
        return next.run(req).await;
    }

    let path = req.uri().path();
    if path == "/health" {
        return next.run(req).await;
    }

    if let Some(bearer) = extract_bearer_from_headers(req.headers())
        && verify_bearer_secret(&state, expected, bearer).await
    {
        return next.run(req).await;
    }

    (
        StatusCode::UNAUTHORIZED,
        Json(ApiErrorResponse {
            error: "Unauthorized: valid local gateway token required".to_string(),
            status: StatusCode::UNAUTHORIZED.as_u16(),
        }),
    )
        .into_response()
}
