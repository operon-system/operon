use axum::{Json, extract::State, http::StatusCode, response::IntoResponse};
use std::collections::BTreeSet;

use super::types::SystemResponse;

#[utoipa::path(
    tag = "Browsers",
    delete,
    path = "/api/v1/browsers/sessions",
    operation_id = "kill_all_browsers",
    summary = "Terminate all running browser processes",
    description = "Gracefully closes managed browser sessions so cookies/storage flush cleanly, archives their directories, and sweeps any remaining zombie processes.",
    responses(
        (status = 200, description = "All managed browser processes terminated", body = SystemResponse)
    )
)]
pub async fn kill_browsers(State(state): State<crate::AppState>) -> impl IntoResponse {
    let mut active_ids = BTreeSet::new();
    {
        let registry = crate::core::browser::manager::browser_registry()
            .read()
            .await;
        active_ids.extend(registry.keys().cloned());
    }
    {
        let sessions = crate::core::browser::manager::browser_sessions()
            .read()
            .await;
        active_ids.extend(sessions.keys().cloned());
    }

    if !active_ids.is_empty() {
        let stops = active_ids.into_iter().map(|id| {
            let st = state.clone();
            async move {
                let _ =
                    crate::core::browser::lifecycle::stop_browser_session(&st, &id, false).await;
            }
        });
        futures::future::join_all(stops).await;
    }

    crate::core::browser::manager::BrowserManager::destroy_all().await;
    {
        let mut connected = browser::connected_browsers().write().await;
        connected.clear();
    }
    let _ = state.tx.send(
        serde_json::json!({
            "type": "browser_stopped",
            "all": true
        })
        .to_string(),
    );

    (
        StatusCode::OK,
        Json(SystemResponse {
            success: true,
            message: "All managed browser processes have been stopped cleanly".to_string(),
        }),
    )
        .into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::StatusCode;
    use std::sync::Arc;

    #[tokio::test]
    async fn kill_browsers_returns_ok_when_no_sessions_active() {
        let db = crate::infrastructure::db::OperonDbPool::new_in_memory().unwrap();
        let config = Arc::new(crate::config::AppConfig::load());
        let (tx, _) = tokio::sync::broadcast::channel(8);
        let state = crate::AppState {
            db,
            config,
            tx,
            gateway_token: None,
        };
        let resp = kill_browsers(State(state)).await.into_response();
        assert_eq!(resp.status(), StatusCode::OK);
    }
}
