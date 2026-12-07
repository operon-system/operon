use super::*;
use crate::AppState;
use crate::config::AppConfig;
use crate::core::error::ApiError;
use crate::infrastructure::db::OperonDbPool;
use axum::extract::{Json, Path, Query, State};
use serde_json::json;
use std::sync::Arc;

fn create_test_state() -> AppState {
    let db = OperonDbPool::new_in_memory().unwrap();
    let config = Arc::new(AppConfig::load());
    let (tx, _rx) = tokio::sync::broadcast::channel(100);

    AppState {
        db,
        config,
        tx,
        profile_sync: Arc::new(crate::core::ports::NoopProfileSync),
        daemon_token: None,
    }
}

#[tokio::test]
async fn test_create_get_patch_clone_move_and_delete_guards() {
    let state = create_test_state();
    let create_req = CreateBrowserRequest {
        id: Some("test_browser_profile_1".to_string()),
        workspace_id: Some("workspace-a".to_string()),
        name: "Test Browser 1".to_string(),
        user_agent: Some("TestAgent/1.0".to_string()),
        timezone: Some("UTC".to_string()),
        proxy: Some("socks5://127.0.0.1:1080".to_string()),
        extensions: Some(vec!["ublock".to_string()]),
        ..Default::default()
    };

    let create_res = create_browser(State(state.clone()), Json(create_req))
        .await
        .unwrap();
    assert_eq!(create_res.0.id, "test_browser_profile_1");
    assert!(create_res.0.success);

    // Duplicate ID -> 409 Conflict
    let dup_err = create_browser(
        State(state.clone()),
        Json(CreateBrowserRequest {
            id: Some("test_browser_profile_1".to_string()),
            name: "Duplicate".to_string(),
            ..Default::default()
        }),
    )
    .await
    .unwrap_err();
    assert!(matches!(dup_err, ApiError::Conflict(_)));

    // Workspace-scoped query
    let list_a = get_browsers(
        State(state.clone()),
        Query(GetBrowsersQuery {
            workspace_id: Some("workspace-a".to_string()),
            ..Default::default()
        }),
    )
    .await
    .unwrap();
    assert_eq!(list_a.len(), 1);
    assert_eq!(list_a[0].workspace_id, "workspace-a");
    assert_eq!(list_a[0].proxy.as_deref(), Some("socks5://127.0.0.1:1080"));

    // PATCH partial update preserves proxy while clearing timezone via explicit null
    let patch_payload: PatchBrowserRequest =
        serde_json::from_value(json!({ "name": "Patched Browser", "timezone": null })).unwrap();
    let patched = patch_browser(
        State(state.clone()),
        Path("test_browser_profile_1".to_string()),
        Json(patch_payload),
    )
    .await
    .unwrap();
    assert_eq!(patched.0.name, "Patched Browser");
    assert_eq!(patched.0.timezone, None);
    assert_eq!(patched.0.proxy.as_deref(), Some("socks5://127.0.0.1:1080"));

    // Clone across workspace with fresh seed
    let cloned = clone_browser(
        State(state.clone()),
        Path("test_browser_profile_1".to_string()),
        Json(CloneBrowserRequest {
            new_id: Some("cloned_1".to_string()),
            target_workspace_id: Some("workspace-b".to_string()),
            ..Default::default()
        }),
    )
    .await
    .unwrap();
    assert_eq!(cloned.0.workspace_id, "workspace-b");
    assert_eq!(cloned.0.name, "Patched Browser (Copy)");

    // Move across workspace
    let moved = move_browser(
        State(state.clone()),
        Path("test_browser_profile_1".to_string()),
        Json(MoveBrowserRequest {
            target_workspace_id: "workspace-b".to_string(),
        }),
    )
    .await
    .unwrap();
    assert_eq!(moved.0.workspace_id, "workspace-b");

    // Update extensions
    let updated_exts = update_browser_extensions(
        State(state.clone()),
        Path("test_browser_profile_1".to_string()),
        Json(UpdateExtensionsRequest {
            extensions: vec!["cookie-injector".to_string()],
        }),
    )
    .await
    .unwrap();
    assert_eq!(
        updated_exts.0.extensions,
        vec!["cookie-injector".to_string()]
    );

    // Batch soft-delete missing + existing (moves to Trash)
    let batch = batch_delete_browsers(
        State(state.clone()),
        Json(BatchDeleteBrowsersRequest {
            ids: vec![
                "missing_id".to_string(),
                "test_browser_profile_1".to_string(),
                "cloned_1".to_string(),
            ],
            force: Some(false),
            permanent: None,
        }),
    )
    .await;
    assert_eq!(batch.0.deleted.len(), 2);
    assert_eq!(batch.0.skipped.len(), 1);

    // Verify Trash listing & Restore, then permanent purge
    let trash_list = crate::api::handlers::browser_ops::list_trashed_browsers(
        State(state.clone()),
        Query(crate::api::handlers::browser_ops::ListTrashQuery {
            scope: Some("all".to_string()),
            ..Default::default()
        }),
    )
    .await
    .unwrap();
    assert_eq!(trash_list.0.len(), 2);

    let restored = crate::api::handlers::browser_ops::restore_browser(
        State(state.clone()),
        Path("cloned_1".to_string()),
    )
    .await
    .unwrap();
    assert!(restored.0.deleted_at.is_none());

    let purged = delete_browser(
        State(state.clone()),
        Path("cloned_1".to_string()),
        Query(DeleteBrowserQuery {
            force: Some(false),
            permanent: Some(true),
        }),
    )
    .await
    .unwrap();
    assert!(purged.0.success);
}

#[tokio::test]
async fn test_validation_and_404_errors() {
    let state = create_test_state();

    // Blank name -> 400
    let err = create_browser(
        State(state.clone()),
        Json(CreateBrowserRequest {
            name: "   ".to_string(),
            ..Default::default()
        }),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, ApiError::BadRequest(_)));

    // Invalid proxy -> 400
    let err = create_browser(
        State(state.clone()),
        Json(CreateBrowserRequest {
            name: "Valid Name".to_string(),
            proxy: Some("ftp://invalid:21".to_string()),
            ..Default::default()
        }),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, ApiError::BadRequest(_)));

    // Missing ID on PUT/PATCH/DELETE -> 404
    let put_err = update_browser(
        State(state.clone()),
        Path("missing_id".to_string()),
        Json(UpdateBrowserRequest {
            name: Some("Valid".to_string()),
            ..Default::default()
        }),
    )
    .await
    .unwrap_err();
    assert!(matches!(put_err, ApiError::NotFound(_)));

    let del_err = delete_browser(
        State(state.clone()),
        Path("missing_id".to_string()),
        Query(DeleteBrowserQuery::default()),
    )
    .await
    .unwrap_err();
    assert!(matches!(del_err, ApiError::NotFound(_)));
}

#[tokio::test]
async fn test_set_default_browser_per_workspace() {
    let state = create_test_state();
    let _ = create_browser(
        State(state.clone()),
        Json(CreateBrowserRequest {
            id: Some("p_workspace_1".to_string()),
            workspace_id: Some("workspace-1".to_string()),
            name: "Workspace 1 Profile".to_string(),
            ..Default::default()
        }),
    )
    .await
    .unwrap();

    let set_res = set_default_browser(State(state.clone()), Path("p_workspace_1".to_string()))
        .await
        .unwrap();
    assert!(set_res.0.success);
    assert_eq!(set_res.0.workspace_id, "workspace-1");

    let detail = get_browser_detail(State(state.clone()), Path("p_workspace_1".to_string()))
        .await
        .unwrap();
    assert!(detail.is_default);
}

#[tokio::test]
async fn test_profile_launch_lock_serializes_concurrent_calls() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let active = Arc::new(AtomicUsize::new(0));
    let max_seen = Arc::new(AtomicUsize::new(0));
    let profile_id = format!("prf_lock_test_{}", uuid::Uuid::new_v4().simple());

    let mut handles = Vec::new();
    for _ in 0..4 {
        let active_c = Arc::clone(&active);
        let max_c = Arc::clone(&max_seen);
        let pid = profile_id.clone();
        handles.push(tokio::spawn(async move {
            let lock =
                crate::core::browser::worker_coordinator::get_browser_launcher_lock(&pid).await;
            let _guard = lock.lock().await;
            let prev = active_c.fetch_add(1, Ordering::SeqCst);
            max_c.fetch_max(prev + 1, Ordering::SeqCst);
            tokio::time::sleep(std::time::Duration::from_millis(15)).await;
            active_c.fetch_sub(1, Ordering::SeqCst);
        }));
    }

    for h in handles {
        h.await.unwrap();
    }
    assert_eq!(max_seen.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn test_browser_proxy_credentials_encrypted_in_db_and_redacted_in_api() {
    let tmp_root = std::env::temp_dir().join(format!("operon_proxy_sec_{}", uuid::Uuid::new_v4()));
    let data_dir = tmp_root.join("data");
    std::fs::create_dir_all(&data_dir).unwrap();

    let mut cfg = AppConfig::load();
    cfg.data_dir = data_dir.to_string_lossy().to_string();
    let (tx, _rx) = tokio::sync::broadcast::channel(16);
    let state = AppState {
        db: OperonDbPool::new_in_memory().unwrap(),
        config: Arc::new(cfg),
        tx,
        profile_sync: Arc::new(crate::core::ports::NoopProfileSync),
        daemon_token: None,
    };

    let res = create_browser(
        State(state.clone()),
        Json(CreateBrowserRequest {
            id: Some("prf_proxy_sec_1".to_string()),
            name: "Proxy Secret Profile".to_string(),
            proxy: Some("socks5://alice:s3cr3t@1.2.3.4:1080".to_string()),
            ..Default::default()
        }),
    )
    .await
    .unwrap();

    assert_eq!(
        res.0.browser.as_ref().and_then(|b| b.proxy.as_deref()),
        Some("socks5://***@1.2.3.4:1080")
    );

    let stored = state
        .db
        .read(|db| {
            Ok(db
                .browsers()
                .get_browser("prf_proxy_sec_1")
                .unwrap()
                .unwrap())
        })
        .await
        .unwrap();
    let stored_proxy = stored.proxy.expect("proxy stored in db");
    assert!(
        stored_proxy.starts_with("enc:v1:"),
        "expected encrypted proxy envelope in SQLite, got: {stored_proxy}"
    );
    assert!(!stored_proxy.contains("s3cr3t"));

    let unsealed = crate::core::secrets::SecretStore::for_data_dir(&state.config.data_dir)
        .unseal_proxy_uri(&stored_proxy);
    assert_eq!(unsealed, "socks5://alice:s3cr3t@1.2.3.4:1080");

    let _ = std::fs::remove_dir_all(&tmp_root);
}
