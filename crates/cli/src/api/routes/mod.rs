mod browsers;
mod openapi;
mod platform;
mod system;
#[cfg(test)]
mod tests;
mod workflows;

pub use openapi::ApiDoc;

use crate::api::handlers::terminal::{reject_disallowed_ws_origin, terminal_ws};
use axum::{Router, response::IntoResponse, routing::get};
use tower_http::cors::{Any, CorsLayer};
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

async fn root_handler(headers: axum::http::HeaderMap) -> axum::response::Response {
    let wants_html = headers
        .get(axum::http::header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|a| a.contains("text/html"));

    if !wants_html {
        return axum::Json(serde_json::json!({
            "service": "cli",
            "version": env!("CARGO_PKG_VERSION"),
            "role": "embedded-bff-gateway",
            "status": "running",
            "docs": "/swagger-ui/",
            "api": "/api/v1"
        }))
        .into_response();
    }

    if crate::infrastructure::updater::web::web_index_path().exists() {
        let port = 5320u16;
        if !crate::commands::desk::is_web_port_ready(port).await {
            let _ = crate::commands::desk::spawn_detached_web_server(port);
            for _ in 0..6 {
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                if crate::commands::desk::is_web_port_ready(port).await {
                    break;
                }
            }
        }
        if crate::commands::desk::is_web_port_ready(port).await {
            let target =
                crate::commands::desk::build_web_console_launch_url(port, "/dashboard/overview");
            return axum::response::Redirect::temporary(&target).into_response();
        }
    }

    let version = env!("CARGO_PKG_VERSION");
    let html = format!(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Operon Gateway v{version}</title><style>body{{margin:0;min-height:100vh;display:grid;place-items:center;font-family:system-ui,-apple-system,sans-serif;background:#09090b;color:#f4f4f5;padding:24px}}.card{{max-width:520px;width:100%;border:1px solid #27272a;border-radius:14px;background:#111114;padding:24px;box-sizing:border-box}}.badge{{display:inline-block;font-size:12px;padding:3px 10px;border-radius:999px;background:rgba(16,185,129,.14);color:#34d399;border:1px solid rgba(16,185,129,.3);margin-bottom:12px}}h1{{margin:0 0 8px;font-size:20px}}p{{margin:0 0 16px;color:#a1a1aa;font-size:14px;line-height:1.5}}.cmd{{display:flex;justify-content:space-between;align-items:center;background:#18181b;border:1px solid #27272a;border-radius:8px;padding:10px 12px;margin-bottom:10px;font-family:ui-monospace,monospace;font-size:13px}}small{{color:#71717a;font-size:12px}}.links{{margin-top:16px;display:flex;gap:14px;font-size:13px}}a{{color:#60a5fa;text-decoration:none}}a:hover{{text-decoration:underline}}</style></head><body><main class="card"><span class="badge">Gateway Online · v{version}</span><h1>Operon Local API Gateway (:8765)</h1><p>This port hosts the background API engine. To open the visual interface, run one of these commands in your terminal:</p><div class="cmd"><code>opn web</code><small>Open Web Console (:5320)</small></div><div class="cmd"><code>opn desk</code><small>Open Desktop App</small></div><div class="links"><a href="/swagger-ui/">API Docs (Swagger)</a><a href="/api/v1/health">Health JSON</a></div></main></body></html>"#
    );
    axum::response::Html(html).into_response()
}

pub fn create_router(state: crate::AppState) -> Router {
    let v1_router = Router::new()
        .merge(system::router())
        .merge(browsers::router())
        .merge(platform::router())
        .merge(workflows::router())
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::api::middleware::require_gateway_auth,
        ))
        .route(
            "/terminal/ws",
            get(terminal_ws).route_layer(axum::middleware::from_fn(reject_disallowed_ws_origin)),
        );

    let cors = CorsLayer::new()
        .allow_origin(tower_http::cors::AllowOrigin::predicate(
            |origin: &axum::http::HeaderValue, _parts: &axum::http::request::Parts| {
                origin.to_str().is_ok_and(is_allowed_cors_origin)
            },
        ))
        .allow_methods(Any)
        .allow_headers(Any)
        .allow_private_network(true);

    Router::new()
        .merge(SwaggerUi::new("/swagger-ui").url("/api-docs/openapi.json", ApiDoc::openapi()))
        .route("/", get(root_handler))
        .nest("/api/v1", v1_router.clone())
        .nest("/api", v1_router)
        .with_state(state)
        .layer(cors)
}

pub(crate) fn is_allowed_cors_origin(origin: &str) -> bool {
    let s = origin.trim_end_matches('/');
    if s.starts_with("chrome-extension://")
        || s.starts_with("moz-extension://")
        || s.starts_with("tauri://")
    {
        return true;
    }

    fn extract_host(rest: &str) -> &str {
        rest.split(':').next().unwrap_or(rest)
    }

    if let Some(rest) = s.strip_prefix("http://") {
        let host = extract_host(rest);
        return matches!(
            host,
            "localhost" | "127.0.0.1" | "tauri.localhost" | "asset.localhost"
        );
    }

    if let Some(rest) = s.strip_prefix("https://") {
        let host = extract_host(rest);
        return matches!(
            host,
            "localhost" | "127.0.0.1" | "tauri.localhost" | "asset.localhost"
        );
    }

    false
}
