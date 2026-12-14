use crate::AppState;
use crate::core::browser::archive::{
    ProfileStorageLocation, ProfileStorageMode, get_browsers_base_path,
    resolve_profile_storage_with_base, unzip_browser_folder, zip_browser_folder,
};
use crate::core::browser::profile_config::is_valid_id;
use crate::core::error::ApiError;
use std::path::PathBuf;

pub(crate) async fn resolve_profile_storage_async(
    browser_id: &str,
    data_dir: &str,
) -> ProfileStorageLocation {
    let base_rel = get_browsers_base_path(data_dir).await;
    let id_owned = browser_id.to_string();
    let data_owned = data_dir.to_string();
    tokio::task::spawn_blocking(move || {
        let ssot_profiles_dir = browser::BrowserProfile::default_profiles_dir();
        resolve_profile_storage_with_base(&id_owned, &data_owned, &base_rel, &ssot_profiles_dir)
    })
    .await
    .unwrap_or_else(|_| ProfileStorageLocation {
        dir: PathBuf::from(data_dir).join("browsers").join(browser_id),
        zip_path: PathBuf::from(data_dir)
            .join("browsers")
            .join(format!("{browser_id}.zip")),
        mode: ProfileStorageMode::Missing,
        has_cookies_db: false,
    })
}

pub(crate) async fn resolve_profile_sandbox_dir(state: &AppState, browser_id: &str) -> PathBuf {
    resolve_profile_storage_async(browser_id, &state.config.data_dir)
        .await
        .dir
}

pub(crate) fn resolve_cookie_runtime_version(
    profile_runtime_version: Option<String>,
    settings_runtime_version: Option<String>,
) -> Option<String> {
    profile_runtime_version.or(settings_runtime_version)
}

pub(crate) async fn prepare_cookie_profile_archive(
    id: &str,
    data_dir: &str,
) -> Result<bool, ApiError> {
    if resolve_profile_storage_async(id, data_dir).await.mode == ProfileStorageMode::Zip {
        unzip_browser_folder(id, data_dir)
            .await
            .map_err(|e| ApiError::Internal(format!("Failed to unzip browser profile: {}", e)))?;
        return Ok(true);
    }
    Ok(false)
}

pub(crate) async fn launch_ephemeral_cdp_op<F, Fut, T>(
    state: &AppState,
    profile_runtime_version: Option<String>,
    sandbox_dir: &std::path::Path,
    op: F,
) -> Result<T, ApiError>
where
    F: FnOnce(String) -> Fut,
    Fut: std::future::Future<Output = Result<T, ApiError>>,
{
    let _ = tokio::fs::create_dir_all(sandbox_dir).await;
    crate::core::browser::manager::sanitize_browser_profile(sandbox_dir, false).await;

    let settings_runtime_version = state
        .db
        .read(|db| {
            Ok(db
                .settings()
                .get_settings()
                .ok()
                .and_then(|s| s.engine.runtime_version))
        })
        .await
        .ok()
        .flatten();
    let runtime_version =
        resolve_cookie_runtime_version(profile_runtime_version, settings_runtime_version);
    let exe = browser::resolve_runtime_executable_path(runtime_version.as_deref())
        .await
        .map_err(|e| {
            ApiError::Internal(format!(
                "Browser driver is not available: {}. Run 'opn browser install' to install it.",
                e
            ))
        })?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| ApiError::Internal(e.to_string()))?;
    let port = listener
        .local_addr()
        .map_err(|e| ApiError::Internal(e.to_string()))?
        .port();
    drop(listener);

    let mut launcher = browser::BrowserLauncher::new(browser::BrowserLauncherOptions {
        executable_path: exe,
        user_data_dir: sandbox_dir.to_string_lossy().to_string(),
        debugging_port: port,
        extension_paths: Vec::new(),
        custom_args: vec![
            "--headless=new".to_string(),
            "--no-default-browser-check".to_string(),
        ],
        ..Default::default()
    });

    let ws_url = launcher
        .launch()
        .await
        .map_err(|e| ApiError::Internal(format!("Ephemeral headless CDP launch failed: {}", e)))?;

    let result = op(ws_url).await;
    let _ = launcher.close_gracefully(3000).await;
    crate::core::browser::manager::sanitize_browser_profile(sandbox_dir, false).await;
    result
}

pub(crate) async fn with_cdp_cookie_ws<F, Fut, T>(
    state: &AppState,
    id: &str,
    profile_runtime_version: Option<String>,
    op: F,
) -> Result<T, ApiError>
where
    F: FnOnce(String) -> Fut,
    Fut: std::future::Future<Output = Result<T, ApiError>>,
{
    let live_ws = {
        let sessions = crate::core::browser::manager::browser_sessions()
            .read()
            .await;
        sessions
            .get(id)
            .map(|s| s.ws_url.clone())
            .filter(|ws| ws.starts_with("ws://") || ws.starts_with("wss://"))
    };

    if let Some(ws) = live_ws {
        return op(ws).await;
    }

    let _lock = crate::core::browser::worker_coordinator::get_browser_launcher_lock(id).await;
    let _guard = _lock.lock().await;
    let rezip_after = prepare_cookie_profile_archive(id, &state.config.data_dir).await?;
    let sandbox_dir = resolve_profile_sandbox_dir(state, id).await;
    let result = launch_ephemeral_cdp_op(state, profile_runtime_version, &sandbox_dir, op).await;

    if rezip_after && let Err(err) = zip_browser_folder(id, &state.config.data_dir).await {
        tracing::warn!(
            browser_id = %id,
            error = %err,
            "Failed to re-zip browser profile after CDP cookie operation"
        );
    }
    result
}

pub(crate) async fn require_running_cdp_session(
    state: &AppState,
    browser_id: &str,
) -> Result<(u16, String), ApiError> {
    if !is_valid_id(browser_id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }
    let id_for_db = browser_id.to_string();
    let exists = state
        .db
        .read(move |db| Ok(db.browsers().get_browser(&id_for_db)?))
        .await?
        .is_some();
    if !exists {
        return Err(ApiError::NotFound("Browser profile not found".to_string()));
    }

    let session_opt = {
        let sessions = crate::core::browser::manager::browser_sessions()
            .read()
            .await;
        sessions
            .get(browser_id)
            .map(|s| (s.debugging_port, s.ws_url.clone()))
    };

    let Some((port, ws_url)) = session_opt else {
        return Err(ApiError::Conflict(
            "Browser session is not running".to_string(),
        ));
    };
    if ws_url.trim().is_empty() || ws_url.starts_with("zero-port") || port == 0 {
        return Err(ApiError::Conflict(
            "Browser session is running without an active CDP debugging port".to_string(),
        ));
    }

    Ok((port, ws_url))
}
