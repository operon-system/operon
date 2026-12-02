use crate::AppState;
use crate::core::daemon_auth::constant_time_eq;
use crate::core::error::ApiErrorResponse;
use axum::Json;
use axum::extract::{Request, State};
use axum::http::{Method, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

fn extract_bearer_token(req: &Request) -> Option<&str> {
    let raw = req.headers().get(header::AUTHORIZATION)?.to_str().ok()?;
    let trimmed = raw.trim();
    trimmed
        .strip_prefix("Bearer ")
        .or_else(|| trimmed.strip_prefix("bearer "))
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

fn extract_sse_query_token(req: &Request) -> Option<String> {
    let query = req.uri().query()?;
    for pair in query.split('&') {
        if let Some(val) = pair.strip_prefix("token=") {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

/// Enforces ephemeral loopback bearer authentication on all protected `/api/v1/*` routes
/// when `AppState.daemon_token` is configured.
pub async fn require_daemon_auth(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let Some(ref expected) = state.daemon_token else {
        return next.run(req).await;
    };

    if req.method() == Method::OPTIONS {
        return next.run(req).await;
    }

    let path = req.uri().path();
    if path == "/health" || (path == "/auth/callback" && req.method() == Method::GET) {
        return next.run(req).await;
    }

    let header_ok = extract_bearer_token(&req).is_some_and(|t| constant_time_eq(t, expected));
    let sse_query_ok = !header_ok
        && path == "/events"
        && req.method() == Method::GET
        && extract_sse_query_token(&req).is_some_and(|t| constant_time_eq(&t, expected));

    if header_ok || sse_query_ok {
        return next.run(req).await;
    }

    (
        StatusCode::UNAUTHORIZED,
        Json(ApiErrorResponse {
            error: "Unauthorized: valid local daemon token required".to_string(),
            status: StatusCode::UNAUTHORIZED.as_u16(),
        }),
    )
        .into_response()
}
