use axum::{Json, http::StatusCode, response::IntoResponse};
use serde::Serialize;
use utoipa::ToSchema;

#[derive(Serialize, ToSchema)]
#[schema(example = json!({"status": "ok", "version": "1.0.0", "message": "Gateway is running"}))]
/// Gateway health check response
pub struct HealthResponse {
    /// Overall operational status ("ok", "degraded")
    pub status: String,
    /// Semantic version of the running gateway binary
    pub version: String,
    /// Status message description
    pub message: String,
}

#[utoipa::path(
    tag = "System",
    get,
    path = "/api/v1/health",
    operation_id = "get_health",
    summary = "Check gateway health status",
    description = "Returns active operational health status, gateway version, and server readiness for clients.",
    responses(
        (status = 200, description = "Gateway is healthy and accepting requests", body = HealthResponse)
    )
)]
pub async fn health() -> impl IntoResponse {
    let response = HealthResponse {
        status: "ok".to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        message: "Gateway is running".to_string(),
    };

    (StatusCode::OK, Json(response)).into_response()
}
