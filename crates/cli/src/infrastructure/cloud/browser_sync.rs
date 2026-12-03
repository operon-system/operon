use crate::core::error::ApiError;
use crate::infrastructure::cloud::{
    CloudApiClient, DeviceCredentials, resolve_supabase_anon_key, resolve_supabase_url,
};
use std::path::Path;

pub const STORAGE_BUCKET_BROWSER_PROFILES: &str = "browser-profiles";

pub fn resolve_cloud_storage_key(workspace_id: &str, profile_uuid: &str) -> String {
    format!("{}/{}.tar.zst", workspace_id, profile_uuid)
}

pub async fn acquire_remote_browser_lock(
    creds: &DeviceCredentials,
    profile_uuid: &str,
) -> Result<serde_json::Value, ApiError> {
    let cloud_url = resolve_supabase_url(None, creds.cloud_url.as_deref())
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    let anon_key = resolve_supabase_anon_key(creds.api_key.as_deref())
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    let client = CloudApiClient::build_http_client();

    let rpc_url = format!(
        "{}/rest/v1/rpc/acquire_browser",
        cloud_url.trim_end_matches('/')
    );
    let res = client
        .post(&rpc_url)
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", anon_key))
        .json(&serde_json::json!({
            "p_browser_id": profile_uuid,
            "p_device_id": creds.device_id,
            "p_device_token": creds.device_token
        }))
        .send()
        .await
        .map_err(|e| ApiError::Internal(format!("Cloud lock request failed: {}", e)))?;

    let body: serde_json::Value = res
        .json()
        .await
        .map_err(|e| ApiError::Internal(format!("Invalid Cloud lock response: {}", e)))?;

    if body.get("success").and_then(|v| v.as_bool()) != Some(true) {
        let holder = body
            .get("locked_by_device_id")
            .and_then(|v| v.as_str())
            .unwrap_or("another device");
        let err = body
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Browser profile locked on Cloud");
        if body.get("locked_by_device_id").is_some() {
            return Err(ApiError::Conflict(format!("{} (holder: {})", err, holder)));
        }
        return Err(ApiError::Internal(err.to_string()));
    }

    Ok(body)
}

pub async fn release_remote_browser_lock(
    creds: &DeviceCredentials,
    profile_uuid: &str,
    storage_path: Option<&str>,
    storage_size_bytes: Option<u64>,
    storage_hash: Option<&str>,
) -> Result<(), ApiError> {
    let cloud_url = resolve_supabase_url(None, creds.cloud_url.as_deref())
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    let anon_key = resolve_supabase_anon_key(creds.api_key.as_deref())
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    let client = CloudApiClient::build_http_client();

    let rpc_url = format!(
        "{}/rest/v1/rpc/release_browser",
        cloud_url.trim_end_matches('/')
    );
    let res = client
        .post(&rpc_url)
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", anon_key))
        .json(&serde_json::json!({
            "p_browser_id": profile_uuid,
            "p_device_id": creds.device_id,
            "p_device_token": creds.device_token,
            "p_storage_path": storage_path,
            "p_storage_size_bytes": storage_size_bytes,
            "p_storage_hash": storage_hash,
        }))
        .send()
        .await
        .map_err(|e| ApiError::Internal(format!("Cloud release failed: {}", e)))?;

    let body: serde_json::Value = res.json().await.unwrap_or_default();
    if body.get("success").and_then(|v| v.as_bool()) != Some(true) {
        let err = body
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("Failed to release Cloud browser lock");
        return Err(ApiError::Conflict(err.to_string()));
    }
    Ok(())
}

pub async fn force_unlock_remote_browser(
    creds: &DeviceCredentials,
    profile_uuid: &str,
) -> Result<bool, ApiError> {
    let cloud_url = resolve_supabase_url(None, creds.cloud_url.as_deref())
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    let anon_key = resolve_supabase_anon_key(creds.api_key.as_deref())
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    let bearer = creds.access_token.as_deref().unwrap_or(&anon_key);
    let client = CloudApiClient::build_http_client();

    let rpc_url = format!(
        "{}/rest/v1/rpc/force_unlock_browser",
        cloud_url.trim_end_matches('/')
    );
    let res = client
        .post(&rpc_url)
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", bearer))
        .json(&serde_json::json!({ "p_browser_id": profile_uuid }))
        .send()
        .await
        .map_err(|e| ApiError::Internal(format!("Cloud force unlock failed: {}", e)))?;

    if !res.status().is_success() {
        let txt = res.text().await.unwrap_or_default();
        return Err(ApiError::Internal(format!(
            "Cloud force unlock rejected: {}",
            txt
        )));
    }
    Ok(res.json::<bool>().await.unwrap_or(false))
}

pub async fn upload_snapshot_archive(
    creds: &DeviceCredentials,
    storage_rel_path: &str,
    archive_path: &Path,
) -> Result<(), ApiError> {
    let cloud_url = resolve_supabase_url(None, creds.cloud_url.as_deref())
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    let anon_key = resolve_supabase_anon_key(creds.api_key.as_deref())
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    let bearer = creds.access_token.as_deref().unwrap_or(&anon_key);
    let client = CloudApiClient::build_http_client();

    let bytes = tokio::fs::read(archive_path)
        .await
        .map_err(|e| ApiError::Internal(format!("Failed to read archive: {}", e)))?;
    let url = format!(
        "{}/storage/v1/object/{}/{}",
        cloud_url.trim_end_matches('/'),
        STORAGE_BUCKET_BROWSER_PROFILES,
        storage_rel_path
    );
    let res = client
        .post(&url)
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", bearer))
        .header("x-upsert", "true")
        .header("Content-Type", "application/octet-stream")
        .body(bytes)
        .send()
        .await
        .map_err(|e| ApiError::Internal(format!("Snapshot upload failed: {}", e)))?;

    if !res.status().is_success() {
        let status = res.status();
        let body = res.text().await.unwrap_or_default();
        return Err(ApiError::Internal(format!(
            "Snapshot upload error ({}): {}",
            status, body
        )));
    }
    Ok(())
}

pub async fn download_snapshot_archive(
    creds: &DeviceCredentials,
    storage_rel_path: &str,
    dest_archive_path: &Path,
) -> Result<(), ApiError> {
    let cloud_url = resolve_supabase_url(None, creds.cloud_url.as_deref())
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    let anon_key = resolve_supabase_anon_key(creds.api_key.as_deref())
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    let bearer = creds.access_token.as_deref().unwrap_or(&anon_key);
    let client = CloudApiClient::build_http_client();

    let url = format!(
        "{}/storage/v1/object/authenticated/{}/{}",
        cloud_url.trim_end_matches('/'),
        STORAGE_BUCKET_BROWSER_PROFILES,
        storage_rel_path
    );
    let res = client
        .get(&url)
        .header("apikey", &anon_key)
        .header("Authorization", format!("Bearer {}", bearer))
        .send()
        .await
        .map_err(|e| ApiError::Internal(format!("Snapshot download failed: {}", e)))?;

    if !res.status().is_success() {
        let status = res.status();
        let body = res.text().await.unwrap_or_default();
        return Err(ApiError::Internal(format!(
            "Snapshot download error ({}): {}",
            status, body
        )));
    }
    let bytes = res
        .bytes()
        .await
        .map_err(|e| ApiError::Internal(format!("Failed reading snapshot bytes: {}", e)))?;
    if let Some(parent) = dest_archive_path.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }
    tokio::fs::write(dest_archive_path, &bytes)
        .await
        .map_err(|e| ApiError::Internal(format!("Failed writing local archive: {}", e)))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Json, Router, routing::post};
    use serde_json::{Value, json};
    use std::net::SocketAddr;
    use tokio::net::TcpListener;

    async fn spawn_mock_cloud(app: Router) -> SocketAddr {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        addr
    }

    fn test_creds(addr: SocketAddr) -> DeviceCredentials {
        DeviceCredentials {
            cloud_url: Some(format!("http://{}", addr)),
            api_key: Some("test-anon-key".to_string()),
            device_id: "dev-1".to_string(),
            device_token: "tok-1".to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn test_resolve_cloud_storage_key() {
        assert_eq!(
            resolve_cloud_storage_key("ws-123", "prof-abc"),
            "ws-123/prof-abc.tar.zst"
        );
    }

    #[tokio::test]
    async fn test_acquire_remote_browser_lock_succeeds() {
        let app = Router::new().route(
            "/rest/v1/rpc/acquire_browser",
            post(|Json(body): Json<Value>| async move {
                assert_eq!(body["p_browser_id"], "prof-1");
                assert_eq!(body["p_device_id"], "dev-1");
                assert_eq!(body["p_device_token"], "tok-1");
                Json(json!({ "success": true }))
            }),
        );
        let addr = spawn_mock_cloud(app).await;
        let creds = test_creds(addr);

        let res = acquire_remote_browser_lock(&creds, "prof-1").await.unwrap();
        assert_eq!(res["success"], json!(true));
    }

    #[tokio::test]
    async fn test_acquire_remote_browser_lock_conflict() {
        let app = Router::new().route(
            "/rest/v1/rpc/acquire_browser",
            post(|| async {
                Json(json!({
                    "success": false,
                    "locked_by_device_id": "dev-other"
                }))
            }),
        );
        let addr = spawn_mock_cloud(app).await;
        let creds = test_creds(addr);

        let err = acquire_remote_browser_lock(&creds, "prof-1")
            .await
            .unwrap_err();
        match err {
            ApiError::Conflict(msg) => assert!(msg.contains("dev-other"), "msg was: {}", msg),
            other => panic!("expected ApiError::Conflict, got {:?}", other),
        }
    }

    #[tokio::test]
    async fn test_release_remote_browser_lock_ok_and_error() {
        let ok_app = Router::new().route(
            "/rest/v1/rpc/release_browser",
            post(|Json(body): Json<Value>| async move {
                assert_eq!(body["p_browser_id"], "prof-1");
                assert_eq!(body["p_storage_path"], "ws/prof-1.tar.zst");
                assert_eq!(body["p_storage_size_bytes"], 42);
                assert_eq!(body["p_storage_hash"], "sha256-abc");
                Json(json!({ "success": true }))
            }),
        );
        let ok_addr = spawn_mock_cloud(ok_app).await;
        release_remote_browser_lock(
            &test_creds(ok_addr),
            "prof-1",
            Some("ws/prof-1.tar.zst"),
            Some(42),
            Some("sha256-abc"),
        )
        .await
        .unwrap();

        let err_app = Router::new().route(
            "/rest/v1/rpc/release_browser",
            post(|| async { Json(json!({ "success": false, "error": "lease expired" })) }),
        );
        let err_addr = spawn_mock_cloud(err_app).await;
        let err = release_remote_browser_lock(&test_creds(err_addr), "prof-1", None, None, None)
            .await
            .unwrap_err();
        match err {
            ApiError::Conflict(msg) => assert!(msg.contains("lease expired"), "msg was: {}", msg),
            other => panic!("expected ApiError::Conflict, got {:?}", other),
        }
    }
}
