use super::cdp_ephemeral::{prepare_cookie_profile_archive, resolve_cookie_runtime_version};
use super::portable_bundle::{
    ExportBundleQuery, ImportBundleRequest, export_browser_bundle, import_browser_bundle,
};
use super::stealth::build_expected_stealth_payload;
use super::tabs::{
    BatchNavigateBrowsersRequest, BrowserTabActionRequest, CaptureScreenshotQuery,
    ClearBrowserStorageRequest, EvaluateBrowserScriptRequest, batch_navigate_browsers,
    capture_browser_screenshot, clear_browser_storage, evaluate_browser_js, list_browser_tabs,
    normalize_storage_types, operate_browser_tab,
};
use crate::AppState;
use crate::core::error::ApiError;
use axum::extract::{Json, Path, Query, State};

#[test]
fn resolve_cookie_runtime_version_prefers_profile() {
    assert_eq!(
        resolve_cookie_runtime_version(
            Some("142.0.7444.175".to_string()),
            Some("148.0.7778.215".to_string())
        )
        .as_deref(),
        Some("142.0.7444.175")
    );
    assert_eq!(
        resolve_cookie_runtime_version(None, Some("148.0.7778.215".to_string())).as_deref(),
        Some("148.0.7778.215")
    );
}

#[tokio::test]
async fn prepare_cookie_profile_archive_roundtrips_zipped_profile() {
    let dir = std::env::temp_dir().join(format!(
        "operon_cookie_zip_test_{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let data_dir = dir.to_string_lossy().to_string();
    let profile_id = "prf_zip_cookie_test";
    let profile_dir = dir.join("browsers").join(profile_id);
    let cookies_dir = profile_dir.join("Default");
    std::fs::create_dir_all(&cookies_dir).unwrap();
    std::fs::write(cookies_dir.join("Cookies"), b"sqlite-cookie-data").unwrap();

    crate::core::browser::archive::zip_browser_folder(profile_id, &data_dir)
        .await
        .unwrap();
    assert!(!profile_dir.exists());
    assert!(
        dir.join("browsers")
            .join(format!("{}.zip", profile_id))
            .exists()
    );

    let rezip_after = prepare_cookie_profile_archive(profile_id, &data_dir)
        .await
        .unwrap();
    assert!(rezip_after);
    assert_eq!(
        std::fs::read(cookies_dir.join("Cookies")).unwrap(),
        b"sqlite-cookie-data"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn builds_expected_stealth_payload_with_timezone() {
    let fp = crate::infrastructure::db::FingerprintConfig {
        os_platform: Some("linux".to_string()),
        hardware_concurrency: Some(8),
        ..Default::default()
    };
    let payload = build_expected_stealth_payload(&fp, Some("Asia/Ho_Chi_Minh"), true);
    assert_eq!(
        payload.get("osPlatform").and_then(|v| v.as_str()),
        Some("linux")
    );
    assert_eq!(
        payload.get("hardwareConcurrency").and_then(|v| v.as_u64()),
        Some(8)
    );
    assert_eq!(
        payload.get("timezone").and_then(|v| v.as_str()),
        Some("Asia/Ho_Chi_Minh")
    );

    let direct_payload = build_expected_stealth_payload(&fp, Some("Asia/Ho_Chi_Minh"), false);
    assert!(direct_payload.get("timezone").is_none());

    let no_tz = build_expected_stealth_payload(&fp, Some("   "), true);
    assert!(no_tz.get("timezone").is_none());
}

#[tokio::test]
async fn export_and_import_browser_bundle_roundtrips_db_and_storage() {
    let dir = std::env::temp_dir().join(format!(
        "operon_bundle_api_{}",
        uuid::Uuid::new_v4().simple()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let data_dir = dir.to_string_lossy().to_string();
    let mut config = crate::config::AppConfig::load();
    config.data_dir = data_dir.clone();
    let db = crate::infrastructure::db::OperonDbPool::new_in_memory().unwrap();
    let ws_id = db
        .read(|conn| Ok(conn.workspaces().get_active_workspace_id().unwrap()))
        .await
        .unwrap();
    let profile_id = "prf_api_bundle_src";
    let fp = crate::infrastructure::db::FingerprintConfig {
        seed: Some(4_445_556),
        os_platform: Some("windows".to_string()),
        brand: Some("Chrome".to_string()),
        ..Default::default()
    };
    db.write({
        let ws_id = ws_id.clone();
        move |conn| {
            conn.browsers()
                .create_browser_record(&crate::infrastructure::db::CreateBrowserRecord {
                    id: profile_id,
                    workspace_id: &ws_id,
                    name: "Hồ sơ 0a36-1",
                    group_name: Some("fb"),
                    tags: Some(&["logged-in".to_string()]),
                    fingerprint_config: Some(&fp),
                    ..Default::default()
                })
                .unwrap();
            Ok(())
        }
    })
    .await
    .unwrap();

    let local_storage = dir
        .join("browsers")
        .join(profile_id)
        .join("Default")
        .join("Local Storage");
    std::fs::create_dir_all(&local_storage).unwrap();
    std::fs::write(local_storage.join("LOCK"), b"").unwrap();
    std::fs::write(local_storage.join("000001.log"), b"fb-token").unwrap();

    let (tx, _) = tokio::sync::broadcast::channel(16);
    let state = AppState {
        db,
        config: std::sync::Arc::new(config),
        tx,
        gateway_token: None,
    };

    let exported = export_browser_bundle(
        State(state.clone()),
        Path(profile_id.to_string()),
        Query(ExportBundleQuery {
            include_proxy: Some(false),
        }),
    )
    .await
    .unwrap();
    assert!(exported.0.storage_included);
    assert!(exported.0.filename.ends_with(".zip"));

    let imported = import_browser_bundle(
        State(state),
        Json(ImportBundleRequest {
            zip_base64: exported.0.zip_base64,
            workspace_id: Some(ws_id),
            name: Some("Imported Copy".to_string()),
            include_proxy: Some(false),
        }),
    )
    .await
    .unwrap();
    assert!(imported.0.success);
    assert_eq!(imported.0.browser.name, "Imported Copy");
    assert_ne!(imported.0.browser.id, profile_id);
    assert_eq!(imported.0.browser.fingerprint_config.seed, Some(4_445_556));
    assert_eq!(imported.0.browser.storage_mode.as_deref(), Some("zip"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn live_tabs_and_batch_navigate_validate_inputs_and_state() {
    let mut config = crate::config::AppConfig::load();
    let db = crate::infrastructure::db::OperonDbPool::new_in_memory().unwrap();
    let ws_id = db
        .read(|conn| Ok(conn.workspaces().get_active_workspace_id().unwrap()))
        .await
        .unwrap();
    db.write({
        let ws_id = ws_id.clone();
        move |conn| {
            conn.browsers()
                .create_browser_record(&crate::infrastructure::db::CreateBrowserRecord {
                    id: "prf_stopped_tabs",
                    workspace_id: &ws_id,
                    name: "Stopped Tabs Profile",
                    ..Default::default()
                })
                .unwrap();
            Ok(())
        }
    })
    .await
    .unwrap();

    config.data_dir = std::env::temp_dir().to_string_lossy().to_string();
    let (tx, _) = tokio::sync::broadcast::channel(16);
    let state = AppState {
        db,
        config: std::sync::Arc::new(config),
        tx,
        gateway_token: None,
    };

    let not_running = list_browser_tabs(State(state.clone()), Path("prf_stopped_tabs".to_string()))
        .await
        .unwrap_err();
    assert!(matches!(not_running, ApiError::Conflict(_)));

    let bad_action = operate_browser_tab(
        State(state.clone()),
        Path("prf_stopped_tabs".to_string()),
        Json(BrowserTabActionRequest {
            action: Some("destroy".to_string()),
            url: None,
            target_id: None,
        }),
    )
    .await
    .unwrap_err();
    assert!(matches!(bad_action, ApiError::BadRequest(_)));

    let bad_url = batch_navigate_browsers(
        State(state.clone()),
        Json(BatchNavigateBrowsersRequest {
            browser_ids: vec!["prf_stopped_tabs".to_string()],
            action: Some("goto".to_string()),
            url: Some("file:///etc/passwd".to_string()),
            new_tab: None,
        }),
    )
    .await
    .unwrap_err();
    assert!(matches!(bad_url, ApiError::BadRequest(_)));

    let stopped_batch = batch_navigate_browsers(
        State(state),
        Json(BatchNavigateBrowsersRequest {
            browser_ids: vec!["prf_stopped_tabs".to_string()],
            action: Some("reload".to_string()),
            url: None,
            new_tab: None,
        }),
    )
    .await
    .unwrap();
    assert_eq!(stopped_batch.0.succeeded, 0);
    assert_eq!(stopped_batch.0.failed, 1);
}

#[tokio::test]
async fn screenshot_storage_and_evaluate_validate_inputs_and_state() {
    let mut config = crate::config::AppConfig::load();
    let db = crate::infrastructure::db::OperonDbPool::new_in_memory().unwrap();
    let ws_id = db
        .read(|conn| Ok(conn.workspaces().get_active_workspace_id().unwrap()))
        .await
        .unwrap();
    db.write({
        let ws_id = ws_id.clone();
        move |conn| {
            conn.browsers()
                .create_browser_record(&crate::infrastructure::db::CreateBrowserRecord {
                    id: "prf_ops_guard",
                    workspace_id: &ws_id,
                    name: "Stopped Ops Profile",
                    ..Default::default()
                })
                .unwrap();
            Ok(())
        }
    })
    .await
    .unwrap();

    config.data_dir = std::env::temp_dir().to_string_lossy().to_string();
    let (tx, _) = tokio::sync::broadcast::channel(16);
    let state = AppState {
        db,
        config: std::sync::Arc::new(config),
        tx,
        gateway_token: None,
    };

    let bad_fmt = capture_browser_screenshot(
        State(state.clone()),
        Path("prf_ops_guard".to_string()),
        Query(CaptureScreenshotQuery {
            format: Some("bmp".to_string()),
            ..Default::default()
        }),
    )
    .await
    .unwrap_err();
    assert!(matches!(bad_fmt, ApiError::BadRequest(_)));

    let stopped_shot = capture_browser_screenshot(
        State(state.clone()),
        Path("prf_ops_guard".to_string()),
        Query(CaptureScreenshotQuery::default()),
    )
    .await
    .unwrap_err();
    assert!(matches!(stopped_shot, ApiError::Conflict(_)));

    let bad_storage = clear_browser_storage(
        State(state.clone()),
        Path("prf_ops_guard".to_string()),
        Json(ClearBrowserStorageRequest {
            types: Some(vec!["everything_unsafe".to_string()]),
            ..Default::default()
        }),
    )
    .await
    .unwrap_err();
    assert!(matches!(bad_storage, ApiError::BadRequest(_)));

    let default_types = normalize_storage_types(None, false).unwrap();
    assert!(!default_types.iter().any(|t| t == "cookies"));

    let empty_eval = evaluate_browser_js(
        State(state.clone()),
        Path("prf_ops_guard".to_string()),
        Json(EvaluateBrowserScriptRequest {
            script: "   ".to_string(),
            ..Default::default()
        }),
    )
    .await
    .unwrap_err();
    assert!(matches!(empty_eval, ApiError::BadRequest(_)));

    let stopped_eval = evaluate_browser_js(
        State(state),
        Path("prf_ops_guard".to_string()),
        Json(EvaluateBrowserScriptRequest {
            script: "document.title".to_string(),
            ..Default::default()
        }),
    )
    .await
    .unwrap_err();
    assert!(matches!(stopped_eval, ApiError::Conflict(_)));
}
