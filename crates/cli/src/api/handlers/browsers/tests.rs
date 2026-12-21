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
        gateway_token: None,
    }
}

async fn seed_test_workspaces(state: &AppState, ids: &[&str]) {
    let owned: Vec<String> = ids.iter().map(|s| (*s).to_string()).collect();
    state
        .db
        .write(move |db| {
            for id in &owned {
                if db.workspaces().get_workspace(id).unwrap().is_none() {
                    db.workspaces()
                        .create_workspace(&crate::infrastructure::db::CreateWorkspaceRecord {
                            id: Some(id),
                            name: id,
                            slug: id,
                            status: None,
                            avatar_url: None,
                            created_by: Some("test"),
                        })
                        .unwrap();
                }
            }
            Ok(())
        })
        .await
        .unwrap();
}

#[tokio::test]
async fn test_create_get_patch_clone_move_and_delete_guards() {
    let state = create_test_state();
    seed_test_workspaces(&state, &["workspace-a", "workspace-b"]).await;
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

    // Blank name -> auto-generated friendly "Profile xxxx" name
    let auto_created = create_browser(
        State(state.clone()),
        Json(CreateBrowserRequest {
            name: "   ".to_string(),
            ..Default::default()
        }),
    )
    .await
    .unwrap();
    assert!(
        auto_created
            .0
            .browser
            .as_ref()
            .is_some_and(|b| b.name.starts_with("Profile "))
    );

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
        gateway_token: None,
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
        .unseal_proxy_uri(&stored_proxy)
        .unwrap();
    assert_eq!(unsealed, "socks5://alice:s3cr3t@1.2.3.4:1080");

    let _ = std::fs::remove_dir_all(&tmp_root);
}

#[tokio::test]
async fn clone_copy_storage_and_move_workspace_boundaries() {
    let tmp_root = std::env::temp_dir().join(format!("operon_clone_move_{}", uuid::Uuid::new_v4()));
    let data_dir = tmp_root.join("data");
    std::fs::create_dir_all(&data_dir).unwrap();

    let mut cfg = AppConfig::load();
    cfg.data_dir = data_dir.to_string_lossy().to_string();
    let (tx, _rx) = tokio::sync::broadcast::channel(16);
    let state = AppState {
        db: OperonDbPool::new_in_memory().unwrap(),
        config: Arc::new(cfg),
        tx,
        gateway_token: None,
    };
    seed_test_workspaces(&state, &["ws_src", "ws_dst"]).await;

    state
        .db
        .write(|db| {
            db.proxies()
                .create_proxy(&crate::infrastructure::db::CreateProxyRecord {
                    id: "px_pool_ws",
                    workspace_id: "ws_src",
                    protocol: "socks5",
                    host: "127.0.0.1",
                    port: 1080,
                    ..Default::default()
                })
                .unwrap();
            Ok(())
        })
        .await
        .unwrap();

    let _ = create_browser(
        State(state.clone()),
        Json(CreateBrowserRequest {
            id: Some("prf_src_disk".to_string()),
            workspace_id: Some("ws_src".to_string()),
            name: "Source Profile".to_string(),
            proxy_id: Some("px_pool_ws".to_string()),
            ..Default::default()
        }),
    )
    .await
    .unwrap();

    // Seed fake Chromium profile directory + lock file on disk
    let src_profile_dir = data_dir
        .join("browsers")
        .join("prf_src_disk")
        .join("Default");
    std::fs::create_dir_all(&src_profile_dir).unwrap();
    std::fs::write(src_profile_dir.join("Cookies"), b"cookie-bytes").unwrap();
    std::fs::write(
        data_dir
            .join("browsers")
            .join("prf_src_disk")
            .join("SingletonLock"),
        b"lock",
    )
    .unwrap();

    // Clone with copyStorage: true across workspaces
    let cloned = clone_browser(
        State(state.clone()),
        Path("prf_src_disk".to_string()),
        Json(CloneBrowserRequest {
            new_id: Some("prf_cloned_disk".to_string()),
            target_workspace_id: Some("ws_dst".to_string()),
            copy_storage: Some(true),
            ..Default::default()
        }),
    )
    .await
    .unwrap();
    assert_eq!(cloned.0.proxy_id, None);
    let dst_root = data_dir.join("browsers").join("prf_cloned_disk");
    assert_eq!(
        std::fs::read(dst_root.join("Default").join("Cookies")).unwrap(),
        b"cookie-bytes"
    );
    assert!(!dst_root.join("SingletonLock").exists());

    // Moving to missing workspace fails with 404
    let missing_err = move_browser(
        State(state.clone()),
        Path("prf_src_disk".to_string()),
        Json(MoveBrowserRequest {
            target_workspace_id: "ws_does_not_exist".to_string(),
        }),
    )
    .await
    .unwrap_err();
    assert!(matches!(missing_err, ApiError::NotFound(_)));

    // Moving across valid workspaces clears cross-workspace proxy_id
    let moved = move_browser(
        State(state.clone()),
        Path("prf_src_disk".to_string()),
        Json(MoveBrowserRequest {
            target_workspace_id: "ws_dst".to_string(),
        }),
    )
    .await
    .unwrap();
    assert_eq!(moved.0.workspace_id, "ws_dst");
    assert_eq!(moved.0.proxy_id, None);

    let _ = std::fs::remove_dir_all(&tmp_root);
}

#[tokio::test]
async fn list_browsers_filters_pooled_proxy_and_paginates_in_sql() {
    let state = create_test_state();
    seed_test_workspaces(&state, &["ws_filter"]).await;
    state
        .db
        .write(|db| {
            db.proxies()
                .create_proxy(&crate::infrastructure::db::CreateProxyRecord {
                    id: "px_pooled",
                    workspace_id: "ws_filter",
                    protocol: "http",
                    host: "127.0.0.1",
                    port: 8080,
                    ..Default::default()
                })
                .unwrap();
            Ok(())
        })
        .await
        .unwrap();

    for (id, name, group, proxy_id) in [
        ("prf_a", "Alpha", "ads", Some("px_pooled")),
        ("prf_b", "Beta", "ads", None),
        ("prf_c", "Gamma", "ads", Some("px_pooled")),
    ] {
        let _ = create_browser(
            State(state.clone()),
            Json(CreateBrowserRequest {
                id: Some(id.to_string()),
                workspace_id: Some("ws_filter".to_string()),
                name: name.to_string(),
                group_name: Some(group.to_string()),
                proxy_id: proxy_id.map(str::to_string),
                ..Default::default()
            }),
        )
        .await
        .unwrap();
    }

    let proxied = get_browsers(
        State(state.clone()),
        Query(GetBrowsersQuery {
            workspace_id: Some("ws_filter".to_string()),
            has_proxy: Some(true),
            group: Some("ads".to_string()),
            limit: Some(1),
            offset: Some(1),
            ..Default::default()
        }),
    )
    .await
    .unwrap();
    assert_eq!(proxied.len(), 1);
    assert_eq!(proxied[0].id, "prf_c");
}

#[tokio::test]
async fn test_single_create_randomizes_with_coherent_ua_brand_and_locale() {
    let state = create_test_state();
    seed_test_workspaces(&state, &["ws_rand"]).await;

    let res = create_browser(
        State(state.clone()),
        Json(CreateBrowserRequest {
            workspace_id: Some("ws_rand".to_string()),
            name: "API Minimal Profile".to_string(),
            ..Default::default()
        }),
    )
    .await
    .unwrap();

    let browser = res.0.browser.expect("created browser response");
    assert!(browser.fingerprint_config.seed.unwrap_or(0) > 0);
    assert_eq!(browser.fingerprint_config.brand.as_deref(), Some("Chrome"));
    assert!(browser.fingerprint_config.brand_version.is_some());
    // Auto profiles do not pin static User-Agent strings unless explicitly requested.
    assert_eq!(browser.user_agent, None);
    assert_eq!(browser.timezone, None);
    // Auto language by timezone stays None in DB so direct profiles don't get random locales like ja-JP.
    assert_eq!(browser.fingerprint_config.lang, None);
    assert_eq!(browser.fingerprint_config.accept_lang, None);

    let custom_ua = create_browser(
        State(state.clone()),
        Json(CreateBrowserRequest {
            workspace_id: Some("ws_rand".to_string()),
            name: "Manual UA Profile".to_string(),
            user_agent: Some("Mozilla/5.0 Custom/1.0".to_string()),
            ..Default::default()
        }),
    )
    .await
    .unwrap();
    assert_eq!(
        custom_ua.0.browser.unwrap().user_agent.as_deref(),
        Some("Mozilla/5.0 Custom/1.0")
    );

    let proxied = create_browser(
        State(state),
        Json(CreateBrowserRequest {
            workspace_id: Some("ws_rand".to_string()),
            name: "API Proxied Profile".to_string(),
            proxy: Some("socks5://127.0.0.1:1080".to_string()),
            ..Default::default()
        }),
    )
    .await
    .unwrap();
    let proxied_browser = proxied.0.browser.expect("created proxied response");
    assert!(proxied_browser.timezone.is_some());
    assert_eq!(proxied_browser.user_agent, None);
    assert_eq!(proxied_browser.fingerprint_config.lang, None);
}

#[tokio::test]
async fn test_batch_create_browsers_enforces_bounds_and_diversity() {
    let state = create_test_state();
    seed_test_workspaces(&state, &["ws_batch"]).await;

    let zero_err = batch_create_browsers(
        State(state.clone()),
        Json(BatchCreateBrowsersRequest {
            count: 0,
            ..Default::default()
        }),
    )
    .await
    .unwrap_err();
    assert!(matches!(zero_err, ApiError::BadRequest(_)));

    let over_err = batch_create_browsers(
        State(state.clone()),
        Json(BatchCreateBrowsersRequest {
            count: 51,
            ..Default::default()
        }),
    )
    .await
    .unwrap_err();
    assert!(matches!(over_err, ApiError::BadRequest(_)));

    let mac_batch = batch_create_browsers(
        State(state.clone()),
        Json(BatchCreateBrowsersRequest {
            count: 8,
            os_platform: Some("macos".to_string()),
            workspace_id: Some("ws_batch".to_string()),
            name_prefix: Some("MacBatch".to_string()),
            group_name: Some("seeding".to_string()),
            tags: Some(vec!["q4".to_string(), "vip".to_string()]),
            proxies: Some(vec![
                "http://127.0.0.1:8080".to_string(),
                "socks5://127.0.0.1:1080".to_string(),
            ]),
            runtime_version: Some("148.0.7778.215".to_string()),
            startup_urls: Some(vec!["https://www.google.com".to_string()]),
            extensions: Some(vec!["ext_demo".to_string()]),
            lang: Some("ja-JP".to_string()),
            timezone: Some("Asia/Tokyo".to_string()),
            ..Default::default()
        }),
    )
    .await
    .unwrap();

    assert!(mac_batch.0.success);
    assert_eq!(mac_batch.0.count, 8);
    assert_eq!(mac_batch.0.created.len(), 8);
    let mut seeds = std::collections::HashSet::new();
    for item in &mac_batch.0.created {
        assert_eq!(
            item.fingerprint_config.os_platform.as_deref(),
            Some("macos")
        );
        assert_eq!(item.fingerprint_config.device_pixel_ratio, Some(2.0));
        assert_eq!(item.user_agent, None);
        assert_eq!(item.group_name.as_deref(), Some("seeding"));
        assert_eq!(item.tags, vec!["q4", "vip"]);
        assert_eq!(item.extensions, vec!["ext_demo"]);
        assert_eq!(item.runtime_version.as_deref(), Some("148.0.7778.215"));
        assert_eq!(item.startup_urls, vec!["https://www.google.com"]);
        assert_eq!(item.fingerprint_config.lang.as_deref(), Some("ja-JP"));
        assert_eq!(item.timezone.as_deref(), Some("Asia/Tokyo"));
        assert!(item.proxy.is_some());
        seeds.insert(item.fingerprint_config.seed.unwrap());
    }
    assert!(seeds.len() >= 6);

    // Direct batch profiles must clear explicit timezone to avoid host-IP mismatch.
    let direct_batch = batch_create_browsers(
        State(state.clone()),
        Json(BatchCreateBrowsersRequest {
            count: 2,
            workspace_id: Some("ws_batch".to_string()),
            timezone: Some("America/New_York".to_string()),
            lang: Some("vi-VN".to_string()),
            ..Default::default()
        }),
    )
    .await
    .unwrap();
    for item in &direct_batch.0.created {
        assert!(item.proxy.is_none());
        assert!(item.timezone.is_none());
        assert_eq!(item.fingerprint_config.lang.as_deref(), Some("vi-VN"));
    }
}

#[tokio::test]
async fn test_patch_browser_losslessly_merges_partial_fingerprint_config() {
    let state = create_test_state();
    seed_test_workspaces(&state, &["ws_patch"]).await;

    let created = create_browser(
        State(state.clone()),
        Json(CreateBrowserRequest {
            workspace_id: Some("ws_patch".to_string()),
            name: "Lossless Target".to_string(),
            randomize: Some(true),
            fingerprint_config: Some(crate::infrastructure::db::FingerprintConfig {
                os_platform: Some("windows".to_string()),
                os_version: Some("15.0.0".to_string()),
                brand: Some("Edge".to_string()),
                device_pixel_ratio: Some(1.25),
                disable_spoofing: Some(vec!["font".to_string()]),
                ..Default::default()
            }),
            ..Default::default()
        }),
    )
    .await
    .unwrap();
    let target = created.0.browser.expect("created browser");
    let orig_seed = target.fingerprint_config.seed.unwrap();
    let orig_brand_ver = target.fingerprint_config.brand_version.clone();
    let orig_accept_lang = target.fingerprint_config.accept_lang.clone();

    let patched = patch_browser(
        State(state),
        Path(target.id.clone()),
        Json(PatchBrowserRequest {
            name: Some("Renamed Profile".to_string()),
            fingerprint_config: Some(crate::infrastructure::db::FingerprintConfig {
                webrtc_mode: Some("disabled".to_string()),
                ..Default::default()
            }),
            ..Default::default()
        }),
    )
    .await
    .unwrap();

    assert_eq!(patched.0.name, "Renamed Profile");
    assert_eq!(patched.0.fingerprint_config.seed, Some(orig_seed));
    assert_eq!(patched.0.fingerprint_config.brand.as_deref(), Some("Edge"));
    assert_eq!(patched.0.fingerprint_config.brand_version, orig_brand_ver);
    assert_eq!(
        patched.0.fingerprint_config.os_version.as_deref(),
        Some("15.0.0")
    );
    assert_eq!(patched.0.fingerprint_config.device_pixel_ratio, Some(1.25));
    assert_eq!(patched.0.fingerprint_config.accept_lang, orig_accept_lang);
    assert_eq!(
        patched.0.fingerprint_config.disable_spoofing,
        Some(vec!["font".to_string()])
    );
    assert_eq!(
        patched.0.fingerprint_config.webrtc_mode.as_deref(),
        Some("disabled")
    );
}

#[tokio::test]
async fn test_per_profile_runtime_version_and_custom_params_roundtrip() {
    let state = create_test_state();
    seed_test_workspaces(&state, &["ws_drv"]).await;

    let mut custom = std::collections::BTreeMap::new();
    custom.insert("gpuVendor".to_string(), json!("NVIDIA"));
    custom.insert("gpuRenderer".to_string(), json!("RTX 4070"));

    let created = create_browser(
        State(state.clone()),
        Json(CreateBrowserRequest {
            workspace_id: Some("ws_drv".to_string()),
            name: "Legacy Driver Profile".to_string(),
            runtime_version: Some("142.0.7444.175".to_string()),
            fingerprint_config: Some(crate::infrastructure::db::FingerprintConfig {
                os_platform: Some("windows".to_string()),
                custom_params: Some(custom),
                ..Default::default()
            }),
            ..Default::default()
        }),
    )
    .await
    .unwrap();

    let browser = created.0.browser.expect("created browser");
    assert_eq!(browser.runtime_version.as_deref(), Some("142.0.7444.175"));
    let map = browser.fingerprint_config.custom_params.as_ref().unwrap();
    assert_eq!(map.get("gpuVendor"), Some(&json!("NVIDIA")));

    // Patching runtimeVersion to null resets back to active driver while keeping customParams
    let reset = patch_browser(
        State(state),
        Path(browser.id),
        Json(PatchBrowserRequest {
            runtime_version: Some(None),
            ..Default::default()
        }),
    )
    .await
    .unwrap();
    assert_eq!(reset.0.runtime_version, None);
    assert_eq!(
        reset
            .0
            .fingerprint_config
            .custom_params
            .as_ref()
            .and_then(|m| m.get("gpuVendor")),
        Some(&json!("NVIDIA"))
    );
}

#[tokio::test]
async fn test_force_delete_releases_grid_slot() {
    let state = create_test_state();
    let created = create_browser(
        State(state.clone()),
        Json(CreateBrowserRequest {
            name: "Grid Slot Force Delete".to_string(),
            ..Default::default()
        }),
    )
    .await
    .unwrap();
    let id = created.0.browser.expect("created browser").id;

    let grid = crate::core::models::settings::GridSettings {
        enabled: true,
        ..Default::default()
    };
    let (mut guard, _, _) = crate::core::browser::admission::reserve_grid_slot(&id, &grid).await;
    guard.disarm();
    assert!(
        crate::core::browser::admission::allocated_grid_slot(&id)
            .await
            .is_some()
    );

    browser::connected_browsers()
        .write()
        .await
        .insert(id.clone());

    let deleted = delete_browser(
        State(state),
        Path(id.clone()),
        Query(DeleteBrowserQuery {
            force: Some(true),
            permanent: None,
        }),
    )
    .await
    .unwrap();
    assert!(deleted.0.success);
    assert!(
        crate::core::browser::admission::allocated_grid_slot(&id)
            .await
            .is_none(),
        "force delete must release the profile's grid slot"
    );
}

#[tokio::test]
async fn test_tile_browser_windows_applies_and_persists_overrides() {
    let state = create_test_state();
    let res = crate::api::handlers::browsers::tile_browser_windows(
        State(state.clone()),
        axum::body::Bytes::from(
            serde_json::to_vec(&serde_json::json!({
                "mode": "fixed",
                "columns": 4,
                "rows": 3,
                "margin": 12,
                "scaleFactor": 1.25,
                "monitorIndex": 1,
                "workArea": {
                    "screenWidth": 1600,
                    "screenHeight": 900,
                    "offsetX": 100,
                    "offsetY": 50
                },
                "persist": true
            }))
            .unwrap(),
        ),
    )
    .await
    .unwrap();

    assert_eq!(res.0.mode, "fixed");
    assert_eq!(res.0.columns, 4);
    assert_eq!(res.0.rows, 3);
    assert_eq!(res.0.skipped_no_cdp, 0);

    let saved = state
        .db
        .read(|db| Ok(db.settings().get_settings().unwrap()))
        .await
        .unwrap();
    assert_eq!(saved.grid.mode, "fixed");
    assert_eq!(saved.grid.matrix.columns, 4);
    assert_eq!(saved.grid.matrix.rows, 3);
    assert_eq!(saved.grid.display.margin, 12);
    assert_eq!(saved.grid.display.monitor_index, 1);
    assert_eq!(saved.grid.display.offset_x, 100);
    assert_eq!(saved.grid.display.screen_width, 1600);
}

#[tokio::test]
async fn test_batch_patch_browsers_merges_language_tags_and_reports_skipped() {
    let state = create_test_state();
    seed_test_workspaces(&state, &["ws_batch_patch"]).await;

    let mut custom = std::collections::BTreeMap::new();
    custom.insert("gpuVendor".to_string(), json!("NVIDIA"));

    for (id, tags) in [
        ("bp_1", vec!["seed-tag".to_string(), "tiktok".to_string()]),
        ("bp_2", vec!["tiktok".to_string()]),
    ] {
        let _ = create_browser(
            State(state.clone()),
            Json(CreateBrowserRequest {
                id: Some(id.to_string()),
                workspace_id: Some("ws_batch_patch".to_string()),
                name: format!("Batch {id}"),
                tags: Some(tags),
                proxy: Some("socks5://127.0.0.1:1080".to_string()),
                timezone: Some("America/New_York".to_string()),
                fingerprint_config: Some(crate::infrastructure::db::FingerprintConfig {
                    seed: Some(9001),
                    os_platform: Some("windows".to_string()),
                    lang: Some("en-US".to_string()),
                    accept_lang: Some("en-US,en;q=0.9".to_string()),
                    custom_params: Some(custom.clone()),
                    ..Default::default()
                }),
                randomize: Some(false),
                ..Default::default()
            }),
        )
        .await
        .unwrap();
    }

    // Batch patch language -> vi-VN + append tag "vietnam" while preserving timezone, seed, customParams
    let patch_req: PatchBrowserRequest = serde_json::from_value(json!({
        "tags": ["vietnam", "tiktok"],
        "fingerprintConfig": {
            "lang": "vi-VN",
            "acceptLang": "vi-VN,vi;q=0.9,en-US;q=0.8,en;q=0.7"
        }
    }))
    .unwrap();

    let res = batch_patch_browsers(
        State(state.clone()),
        Json(BatchPatchBrowsersRequest {
            ids: vec![
                "bp_1".to_string(),
                "bp_2".to_string(),
                "bp_1".to_string(),
                "bp_missing".to_string(),
            ],
            tags_mode: BatchTagsMode::Append,
            patch: patch_req,
        }),
    )
    .await
    .unwrap();

    assert_eq!(res.0.updated.len(), 2);
    assert_eq!(res.0.skipped.len(), 1);
    assert_eq!(res.0.skipped[0].id, "bp_missing");
    assert!(res.0.errors.is_empty());

    let p1 = res.0.updated.iter().find(|b| b.id == "bp_1").unwrap();
    assert_eq!(p1.timezone.as_deref(), Some("America/New_York"));
    assert_eq!(p1.tags, vec!["seed-tag", "tiktok", "vietnam"]);
    assert_eq!(p1.fingerprint_config.seed, Some(9001));
    assert_eq!(p1.fingerprint_config.lang.as_deref(), Some("vi-VN"));
    assert_eq!(
        p1.fingerprint_config.accept_lang.as_deref(),
        Some("vi-VN,vi;q=0.9,en-US;q=0.8,en;q=0.7")
    );
    assert_eq!(
        p1.fingerprint_config
            .custom_params
            .as_ref()
            .and_then(|m| m.get("gpuVendor")),
        Some(&json!("NVIDIA"))
    );

    // Batch remove tag "tiktok" without altering group/lang
    let remove_patch: PatchBrowserRequest = serde_json::from_value(json!({
        "tags": ["tiktok"]
    }))
    .unwrap();
    let rm_res = batch_patch_browsers(
        State(state.clone()),
        Json(BatchPatchBrowsersRequest {
            ids: vec!["bp_2".to_string()],
            tags_mode: BatchTagsMode::Remove,
            patch: remove_patch,
        }),
    )
    .await
    .unwrap();
    assert_eq!(rm_res.0.updated[0].tags, vec!["vietnam"]);
    assert_eq!(
        rm_res.0.updated[0].fingerprint_config.lang.as_deref(),
        Some("vi-VN")
    );
}

#[tokio::test]
async fn test_stage_a_proxy_guards_tag_search_and_replace_clear_tags() {
    let state = create_test_state();
    seed_test_workspaces(&state, &["ws_iso_a", "ws_iso_b"]).await;

    state
        .db
        .write(|db| {
            // 1. CHECK constraint rejects proxy port == 0
            assert!(
                db.proxies()
                    .create_proxy(&crate::infrastructure::db::CreateProxyRecord {
                        id: "px_zero_port",
                        workspace_id: "ws_iso_a",
                        protocol: "socks5",
                        host: "127.0.0.1",
                        port: 0,
                        ..Default::default()
                    })
                    .is_err()
            );

            db.proxies()
                .create_proxy(&crate::infrastructure::db::CreateProxyRecord {
                    id: "px_ws_a",
                    workspace_id: "ws_iso_a",
                    protocol: "socks5",
                    host: "127.0.0.1",
                    port: 1080,
                    ..Default::default()
                })
                .unwrap();
            Ok(())
        })
        .await
        .unwrap();

    // 2. Rejects cross-workspace proxy_id assignment
    let cross_ws_err = create_browser(
        State(state.clone()),
        Json(CreateBrowserRequest {
            id: Some("prf_cross_ws".to_string()),
            workspace_id: Some("ws_iso_b".to_string()),
            name: "Cross WS".to_string(),
            proxy_id: Some("px_ws_a".to_string()),
            ..Default::default()
        }),
    )
    .await
    .unwrap_err();
    assert!(matches!(cross_ws_err, ApiError::BadRequest(_)));

    // 3. Tag search returns profiles matched by tags
    let _ = create_browser(
        State(state.clone()),
        Json(CreateBrowserRequest {
            id: Some("prf_tag_hit".to_string()),
            workspace_id: Some("ws_iso_a".to_string()),
            name: "Opaque Profile".to_string(),
            tags: Some(vec!["vip".to_string(), "checkout-vn".to_string()]),
            ..Default::default()
        }),
    )
    .await
    .unwrap();

    let searched = get_browsers(
        State(state.clone()),
        Query(GetBrowsersQuery {
            workspace_id: Some("ws_iso_a".to_string()),
            search: Some("checkout-vn".to_string()),
            ..Default::default()
        }),
    )
    .await
    .unwrap();
    assert_eq!(searched.len(), 1);
    assert_eq!(searched[0].id, "prf_tag_hit");

    // 4. Replace mode with empty tags clears all tags
    let clear_patch: PatchBrowserRequest = serde_json::from_value(json!({
        "tags": []
    }))
    .unwrap();
    let cleared = batch_patch_browsers(
        State(state.clone()),
        Json(BatchPatchBrowsersRequest {
            ids: vec!["prf_tag_hit".to_string()],
            tags_mode: BatchTagsMode::Replace,
            patch: clear_patch,
        }),
    )
    .await
    .unwrap();
    assert!(cleared.0.updated[0].tags.is_empty());
}
