use super::*;
use crate::AppState;
use crate::infrastructure::db::OperonDbPool;
use std::sync::Arc;
use tokio::sync::broadcast;

fn create_test_state() -> AppState {
    let (tx, _) = broadcast::channel(10);
    let db = OperonDbPool::new_in_memory().unwrap();
    let config = Arc::new(crate::config::AppConfig::load());
    AppState {
        db,
        config,
        tx,
        gateway_token: None,
    }
}

#[tokio::test]
async fn test_loopback_bearer_auth_enforced_when_token_configured() {
    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    let mut state = create_test_state();
    state.gateway_token = Some("ephemeral-test-token-123".to_string());
    let app = create_router(state);

    // /api/v1/health stays accessible for liveness checks
    let health_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/health")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await;
    assert_eq!(health_res.unwrap().status(), StatusCode::OK);

    // API caller on `/` receives JSON; browser caller (`Accept: text/html`) receives HTML welcome
    let api_root = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/")
                .header("Accept", "application/json")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(api_root.status(), StatusCode::OK);
    let api_ct = api_root
        .headers()
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(api_ct.contains("application/json"));

    let html_root = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/")
                .header("Accept", "text/html")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(
        html_root.status() == StatusCode::OK
            || html_root.status() == StatusCode::TEMPORARY_REDIRECT
    );

    // Protected route without token -> 401
    let unauth_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/browsers")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth_res.status(), StatusCode::UNAUTHORIZED);

    // Protected route with wrong token -> 401
    let bad_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/system/workspaces")
                .method("POST")
                .header("Authorization", "Bearer wrong-token")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_res.status(), StatusCode::UNAUTHORIZED);

    // Protected route with valid bearer token -> 200
    let auth_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/browsers")
                .header("Authorization", "Bearer ephemeral-test-token-123")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(auth_res.status(), StatusCode::OK);

    // SSE query token is rejected -> 401 (must use Authorization: Bearer)
    let sse_query_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/v1/events?token=ephemeral-test-token-123")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sse_query_res.status(), StatusCode::UNAUTHORIZED);

    // SSE with Bearer header -> 200
    let sse_res = app
        .oneshot(
            Request::builder()
                .uri("/api/v1/events")
                .header("Authorization", "Bearer ephemeral-test-token-123")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sse_res.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_root_service_info() {
    let state = create_test_state();
    let app = create_router(state);

    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    let res_root = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res_root.status(), StatusCode::OK);
}

#[tokio::test]
async fn test_cors_origins() {
    let state = create_test_state();
    let app = create_router(state);

    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    let valid_origins = [
        "tauri://localhost",
        "http://tauri.localhost",
        "https://tauri.localhost",
        "http://asset.localhost",
        "http://localhost:5173",
        "http://127.0.0.1:8765",
        "chrome-extension://abcdefghijklmnop",
        "https://browser.tuquet.com",
    ];

    for origin in valid_origins {
        let req = Request::builder()
            .method("OPTIONS")
            .uri("/api/v1/health")
            .header("Origin", origin)
            .header("Access-Control-Request-Method", "GET")
            .body(axum::body::Body::empty())
            .unwrap();

        let res = app.clone().oneshot(req).await.unwrap();
        assert_eq!(
            res.status(),
            StatusCode::OK,
            "Failed for origin: {}",
            origin
        );
        let allow_origin = res.headers().get("access-control-allow-origin");
        assert!(
            allow_origin.is_some(),
            "CORS header missing for origin: {}",
            origin
        );
    }

    for remote_origin in [
        "https://operon.tuquet.com",
        "https://id.tuquet.com",
        "https://tuquet.com",
        "https://operon.github.io",
    ] {
        let req = Request::builder()
            .method("OPTIONS")
            .uri("/api/v1/health")
            .header("Origin", remote_origin)
            .header("Access-Control-Request-Method", "GET")
            .body(axum::body::Body::empty())
            .unwrap();
        let res = app.clone().oneshot(req).await.unwrap();
        assert!(
            res.headers().get("access-control-allow-origin").is_none(),
            "Remote origin '{}' must not receive CORS access to local gateway",
            remote_origin
        );
    }
}

#[test]
fn test_openapi_spec_generation() {
    let openapi = ApiDoc::openapi();
    let json_str = openapi
        .to_pretty_json()
        .expect("OpenAPI spec serialization failed");
    assert!(json_str.contains("CLI & Core Gateway API"));
    assert!(json_str.contains("/api/v1/system/ci-logs"));
    assert!(json_str.contains("/api/v1/system/monitors"));
    assert!(json_str.contains("/api/v1/system/processes"));
    assert!(json_str.contains("/api/v1/browsers"));
    assert!(json_str.contains("/api/v1/tasks"));

    let spec_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("openapi.json");
    if std::env::var("OPERON_UPDATE_OPENAPI").ok().as_deref() == Some("1") {
        std::fs::write(&spec_path, &json_str).expect("Failed to update crates/cli/openapi.json");
    } else {
        let committed = std::fs::read_to_string(&spec_path)
            .expect("crates/cli/openapi.json missing; run with OPERON_UPDATE_OPENAPI=1");
        assert_eq!(
            committed.replace("\r\n", "\n"),
            json_str.replace("\r\n", "\n"),
            "crates/cli/openapi.json is out of sync with ApiDoc; run `OPERON_UPDATE_OPENAPI=1 cargo test -p operon --lib test_openapi_spec_generation` (or `opn gateway export-openapi`)"
        );
    }
}

#[tokio::test]
async fn test_tasks_and_browsers_sqlite_fk_roundtrip() {
    let state = create_test_state();
    let app = create_router(state);

    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    // 1. Create browser profile
    let create_browser_req = Request::builder()
        .method("POST")
        .uri("/api/v1/browsers")
        .header("Content-Type", "application/json")
        .body(axum::body::Body::from(
            serde_json::json!({ "id": "prf_task_link", "name": "Linked Browser" }).to_string(),
        ))
        .unwrap();
    let res = app.clone().oneshot(create_browser_req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    // 2. Reject task referencing unknown browser
    let bad_task_req = Request::builder()
        .method("POST")
        .uri("/api/v1/tasks")
        .header("Content-Type", "application/json")
        .body(axum::body::Body::from(
            serde_json::json!({ "title": "Bad", "browserId": "prf_nope" }).to_string(),
        ))
        .unwrap();
    let res_bad = app.clone().oneshot(bad_task_req).await.unwrap();
    assert_eq!(res_bad.status(), StatusCode::NOT_FOUND);

    // 3. Create task linked to browser and verify joined browserName
    let create_task_req = Request::builder()
        .method("POST")
        .uri("/api/v1/tasks")
        .header("Content-Type", "application/json")
        .body(axum::body::Body::from(
            serde_json::json!({
                "id": "TASK-DB-1",
                "title": "Sync cookies",
                "browserId": "prf_task_link"
            })
            .to_string(),
        ))
        .unwrap();
    let res_task = app.clone().oneshot(create_task_req).await.unwrap();
    assert_eq!(res_task.status(), StatusCode::OK);
    let body_bytes = axum::body::to_bytes(res_task.into_body(), usize::MAX)
        .await
        .unwrap();
    let created: serde_json::Value = serde_json::from_slice(&body_bytes).unwrap();
    assert_eq!(created["browserId"], "prf_task_link");
    assert_eq!(created["browserName"], "Linked Browser");

    // 4. Create ws_other and reject cross-workspace task link (409 Conflict)
    let create_ws_req = Request::builder()
        .method("POST")
        .uri("/api/v1/system/workspaces")
        .header("Content-Type", "application/json")
        .body(axum::body::Body::from(
            serde_json::json!({ "id": "ws_other", "name": "Other Workspace", "slug": "ws-other" })
                .to_string(),
        ))
        .unwrap();
    let res_ws = app.clone().oneshot(create_ws_req).await.unwrap();
    assert_eq!(res_ws.status(), StatusCode::OK);

    let cross_ws_req = Request::builder()
        .method("POST")
        .uri("/api/v1/tasks")
        .header("Content-Type", "application/json")
        .body(axum::body::Body::from(
            serde_json::json!({
                "title": "Cross-workspace leak",
                "workspaceId": "ws_other",
                "browserId": "prf_task_link"
            })
            .to_string(),
        ))
        .unwrap();
    let res_cross = app.clone().oneshot(cross_ws_req).await.unwrap();
    assert_eq!(res_cross.status(), StatusCode::CONFLICT);

    // 5. Move browser to ws_other -> task in old workspace is unlinked (browserId = null)
    let move_req = Request::builder()
        .method("POST")
        .uri("/api/v1/browsers/prf_task_link/move")
        .header("Content-Type", "application/json")
        .body(axum::body::Body::from(
            serde_json::json!({ "targetWorkspaceId": "ws_other" }).to_string(),
        ))
        .unwrap();
    let res_move = app.clone().oneshot(move_req).await.unwrap();
    assert_eq!(res_move.status(), StatusCode::OK);

    let after_move_req = Request::builder()
        .method("GET")
        .uri("/api/v1/tasks")
        .body(axum::body::Body::empty())
        .unwrap();
    let res_after_move = app.clone().oneshot(after_move_req).await.unwrap();
    let move_bytes = axum::body::to_bytes(res_after_move.into_body(), usize::MAX)
        .await
        .unwrap();
    let moved_list: Vec<serde_json::Value> = serde_json::from_slice(&move_bytes).unwrap();
    assert_eq!(moved_list.len(), 1);
    assert!(moved_list[0]["browserId"].is_null());

    // 6. Re-link in ws_other via PATCH then delete browser -> ON DELETE SET NULL
    let patch_req = Request::builder()
        .method("PATCH")
        .uri("/api/v1/tasks/TASK-DB-1")
        .header("Content-Type", "application/json")
        .body(axum::body::Body::from(
            serde_json::json!({ "browserId": "prf_task_link" }).to_string(),
        ))
        .unwrap();
    let res_patch_cross = app.clone().oneshot(patch_req).await.unwrap();
    assert_eq!(res_patch_cross.status(), StatusCode::CONFLICT);

    let del_browser_req = Request::builder()
        .method("DELETE")
        .uri("/api/v1/browsers/prf_task_link")
        .body(axum::body::Body::empty())
        .unwrap();
    let res_del = app.clone().oneshot(del_browser_req).await.unwrap();
    assert_eq!(res_del.status(), StatusCode::OK);

    let list_tasks_req = Request::builder()
        .method("GET")
        .uri("/api/v1/tasks")
        .body(axum::body::Body::empty())
        .unwrap();
    let res_list = app.oneshot(list_tasks_req).await.unwrap();
    assert_eq!(res_list.status(), StatusCode::OK);
    let list_bytes = axum::body::to_bytes(res_list.into_body(), usize::MAX)
        .await
        .unwrap();
    let list: Vec<serde_json::Value> = serde_json::from_slice(&list_bytes).unwrap();
    assert_eq!(list.len(), 1);
    assert!(list[0]["browserId"].is_null());
    assert!(list[0]["browserName"].is_null());
}

#[tokio::test]
async fn test_get_ci_logs_endpoint_returns_json() {
    let state = create_test_state();
    let app = create_router(state);

    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    let req = Request::builder()
        .method("GET")
        .uri("/api/v1/system/ci-logs")
        .body(axum::body::Body::empty())
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX)
        .await
        .unwrap();
    let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert!(payload["cache"].is_object());
    assert!(payload["files"].is_array());
    assert!(payload["runnerAvailable"].is_boolean());
    assert!(payload["runningSuites"].is_array());
}

#[tokio::test]
async fn test_post_ci_run_rejects_invalid_suite() {
    let state = create_test_state();
    let app = create_router(state);

    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    let req = Request::builder()
        .method("POST")
        .uri("/api/v1/system/ci-run")
        .header("content-type", "application/json")
        .body(axum::body::Body::from(r#"{"suite":"invalid"}"#))
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::BAD_REQUEST);
}

#[test]
fn cors_origin_allows_local_and_rejects_remote_domains() {
    assert!(is_allowed_cors_origin("http://localhost:5320"));
    assert!(is_allowed_cors_origin("http://127.0.0.1:8765"));
    assert!(is_allowed_cors_origin("http://tauri.localhost"));
    assert!(is_allowed_cors_origin("https://tauri.localhost"));
    assert!(is_allowed_cors_origin("chrome-extension://abcdef"));
    assert!(is_allowed_cors_origin("tauri://localhost"));
    assert!(is_allowed_cors_origin("https://browser.tuquet.com"));
    assert!(is_allowed_cors_origin("https://browser.tuquet.com/"));
    assert!(!is_allowed_local_origin("https://browser.tuquet.com"));

    assert!(!is_allowed_cors_origin("http://browser.tuquet.com"));
    assert!(!is_allowed_cors_origin("https://operon.tuquet.com"));
    assert!(!is_allowed_cors_origin("https://tuquet.com"));
    assert!(!is_allowed_cors_origin("https://operon.github.io"));
    assert!(!is_allowed_cors_origin("http://tuquet.com"));
    assert!(!is_allowed_cors_origin("http://operon.tuquet.com"));
    assert!(!is_allowed_cors_origin("http://operon.github.io"));
    assert!(!is_allowed_cors_origin("https://evil-tuquet.com"));
}

#[tokio::test]
async fn test_get_system_monitors_returns_valid_json() {
    let state = create_test_state();
    let app = create_router(state);

    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    let req = Request::builder()
        .method("GET")
        .uri("/api/v1/system/monitors")
        .body(axum::body::Body::empty())
        .unwrap();
    let res = app.oneshot(req).await.unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = axum::body::to_bytes(res.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let payload: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert!(payload["monitors"].is_array());
}

#[tokio::test]
async fn test_sqlite_profile_notifications_and_chat_roundtrip() {
    let state = create_test_state();
    let app = create_router(state.clone());

    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    // 1. Operator Profile persists in SQLite system_settings
    let res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/system/profile")
                .header("content-type", "application/json")
                .body(axum::body::Body::from(
                    r#"{"fullName":"Alice Ops","introduction":"Lead"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let profile_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/system/profile")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let p_bytes = axum::body::to_bytes(profile_res.into_body(), 1024 * 64)
        .await
        .unwrap();
    let p_json: serde_json::Value = serde_json::from_slice(&p_bytes).unwrap();
    assert_eq!(p_json["fullName"], "Alice Ops");
    assert_eq!(p_json["introduction"], "Lead");

    // 2. Notifications + DND persist in SQLite
    let n_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/system/notifications")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        r#"{"id":"n1","title":"Run Done","message":"ok","severity":"success","isRead":false,"date":"10:00"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
    assert_eq!(n_res.status(), StatusCode::OK);

    let dnd_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/v1/system/notifications/dnd")
                .header("content-type", "application/json")
                .body(axum::body::Body::from(r#"{"doNotDisturb":true}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(dnd_res.status(), StatusCode::OK);

    let list_n = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/system/notifications")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let n_bytes = axum::body::to_bytes(list_n.into_body(), 1024 * 64)
        .await
        .unwrap();
    let n_json: serde_json::Value = serde_json::from_slice(&n_bytes).unwrap();
    assert_eq!(n_json["doNotDisturb"], true);
    assert_eq!(n_json["items"][0]["id"], "n1");

    // 3. Chat threads + messages + checkpoints persist and cascade delete in SQLite
    let c_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/v1/chat/threads/thread_abc")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        r#"{"title":"Inspect Ops","state":{"messages":[{"id":"m1","role":"user","parts":[{"type":"text","content":"hello"}]}]}}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
    assert_eq!(c_res.status(), StatusCode::OK);

    let ckpt_res = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/v1/chat/threads/thread_abc/checkpoints")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        r#"{"entry":{"id":"ckpt_1","label":"Snap 1","messageCount":1,"messages":[],"timestamp":"2026-12-09T00:00:00Z"}}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
    assert_eq!(ckpt_res.status(), StatusCode::OK);

    let ws_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/chat/workspace")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let ws_bytes = axum::body::to_bytes(ws_res.into_body(), 1024 * 64)
        .await
        .unwrap();
    let ws_json: serde_json::Value = serde_json::from_slice(&ws_bytes).unwrap();
    assert_eq!(ws_json["threads"][0]["id"], "thread_abc");
    assert_eq!(ws_json["threads"][0]["messageCount"], 1);
    assert_eq!(
        ws_json["checkpointsByThread"]["thread_abc"][0]["id"],
        "ckpt_1"
    );

    let del_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/v1/chat/threads/thread_abc")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_res.status(), StatusCode::OK);

    let get_deleted = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/chat/threads/thread_abc")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let d_bytes = axum::body::to_bytes(get_deleted.into_body(), 1024 * 64)
        .await
        .unwrap();
    let d_json: serde_json::Value = serde_json::from_slice(&d_bytes).unwrap();
    assert!(d_json["state"].is_null());

    // 4. Corrupted browsers_settings JSON must fail instead of overwriting saved SQLite row
    state
            .db
            .write(|db| {
                db.raw_conn().execute(
                    "INSERT INTO system_settings (key, value) VALUES ('browsers_settings', '{corrupted')
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    [],
                )?;
                assert!(db.settings().get_settings().is_err());
                let raw: String = db.raw_conn().query_row(
                    "SELECT value FROM system_settings WHERE key = 'browsers_settings'",
                    [],
                    |r| r.get(0),
                )?;
                assert_eq!(raw, "{corrupted");
                Ok(())
            })
            .await
            .unwrap();
}

#[tokio::test]
async fn test_skills_memory_and_chat_recall_roundtrip() {
    let mut state = create_test_state();
    let tmp_dir = std::env::temp_dir().join(format!("opn-api-skill-{}", uuid::Uuid::new_v4()));
    let mut cfg = (*state.config).clone();
    cfg.data_dir = tmp_dir.to_string_lossy().to_string();
    state.config = std::sync::Arc::new(cfg);

    let app = create_router(state.clone());

    use axum::http::{Request, StatusCode};
    use tower::ServiceExt;

    // 1. Invalid slug is rejected (400)
    let bad_skill = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/skills")
                .header("content-type", "application/json")
                .body(axum::body::Body::from(
                    r#"{"workspaceId":"ws_default","slug":"../escape","name":"Bad","body":"x"}"#,
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_skill.status(), StatusCode::BAD_REQUEST);

    // 2. Save skill -> creates SKILL.md on disk + FTS5 searchable + refines version 1 -> 2
    let create_skill = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/skills")
                .header("content-type", "application/json")
                .body(axum::body::Body::from(
                    serde_json::json!({
                        "workspaceId": "ws_default",
                        "slug": "proxy-audit",
                        "name": "Proxy Audit",
                        "description": "Check SOCKS5 IP before launch",
                        "triggers": ["proxy", "audit"],
                        "body": "## Steps\n1. Probe proxy-eu-04"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_skill.status(), StatusCode::OK);
    let s_bytes = axum::body::to_bytes(create_skill.into_body(), 1024 * 64)
        .await
        .unwrap();
    let s_json: serde_json::Value = serde_json::from_slice(&s_bytes).unwrap();
    assert_eq!(s_json["version"], 1);
    let skill_id = s_json["id"].as_str().unwrap().to_string();
    assert!(std::path::Path::new(s_json["filePath"].as_str().unwrap()).exists());

    let refine_skill = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!("/api/v1/skills/{skill_id}"))
                .header("content-type", "application/json")
                .body(axum::body::Body::from(
                    serde_json::json!({
                        "body": "## Steps\n1. Probe proxy-eu-04\n2. Enable fail-closed"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(refine_skill.status(), StatusCode::OK);
    let r_bytes = axum::body::to_bytes(refine_skill.into_body(), 1024 * 64)
        .await
        .unwrap();
    let r_json: serde_json::Value = serde_json::from_slice(&r_bytes).unwrap();
    assert_eq!(r_json["version"], 2);

    let search_skills = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/skills?workspaceId=ws_default&q=fail-closed")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let ls_bytes = axum::body::to_bytes(search_skills.into_body(), 1024 * 64)
        .await
        .unwrap();
    let ls_json: serde_json::Value = serde_json::from_slice(&ls_bytes).unwrap();
    assert_eq!(ls_json["skills"].as_array().unwrap().len(), 1);
    assert!(ls_json["skills"][0].get("body").is_none());

    let load_skill = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/v1/skills/{skill_id}?trackUsage=true"))
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let loaded_bytes = axum::body::to_bytes(load_skill.into_body(), 1024 * 64)
        .await
        .unwrap();
    let loaded_json: serde_json::Value = serde_json::from_slice(&loaded_bytes).unwrap();
    assert_eq!(loaded_json["usageCount"], 1);
    assert!(
        loaded_json["body"]
            .as_str()
            .unwrap()
            .contains("fail-closed")
    );

    // 3. FTS5 cross-session chat recall matches body text even when title omits it
    let save_chat = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("PUT")
                    .uri("/api/v1/chat/threads/thread_recall_1")
                    .header("content-type", "application/json")
                    .body(axum::body::Body::from(
                        r#"{"workspaceId":"ws_default","title":"Morning Check","state":{"messages":[{"id":"m1","role":"user","parts":[{"type":"text","content":"Verify proxy-eu-04 latency and stealth settings"}]}]}}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
    assert_eq!(save_chat.status(), StatusCode::OK);

    let recall = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/chat/recall?workspaceId=ws_default&q=proxy-eu-04")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(recall.status(), StatusCode::OK);
    let rc_bytes = axum::body::to_bytes(recall.into_body(), 1024 * 64)
        .await
        .unwrap();
    let rc_json: serde_json::Value = serde_json::from_slice(&rc_bytes).unwrap();
    assert_eq!(rc_json["matches"].as_array().unwrap().len(), 1);
    assert_eq!(rc_json["matches"][0]["threadId"], "thread_recall_1");

    // 4. Bounded workspace memory enforces 8000 char ceiling with 409 Conflict
    let big_note = "a".repeat(7900);
    let m1 = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/memory")
                .header("content-type", "application/json")
                .body(axum::body::Body::from(
                    serde_json::json!({
                        "workspaceId": "ws_default",
                        "category": "rule",
                        "content": big_note,
                        "pinned": true
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(m1.status(), StatusCode::OK);

    let overflow = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/v1/memory")
                .header("content-type", "application/json")
                .body(axum::body::Body::from(
                    serde_json::json!({
                        "workspaceId": "ws_default",
                        "category": "fact",
                        "content": "b".repeat(200)
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(overflow.status(), StatusCode::CONFLICT);

    let del_skill = app
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/v1/skills/{skill_id}"))
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(del_skill.status(), StatusCode::OK);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}
