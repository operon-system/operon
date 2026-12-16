use crate::AppState;
pub(crate) use crate::core::browser::lifecycle::{
    cleanup_profile_disk, emit_browser_event, is_browser_running,
};
use crate::core::browser::profile_config::deterministic_seed_for_profile;
use crate::core::models::settings::BrowsersSettings;
use crate::infrastructure::db::{Browser, BrowserActivityLog, FingerprintConfig};
use serde::{Deserialize, Deserializer, Serialize};
use utoipa::ToSchema;

pub(crate) fn deserialize_some<'de, T, D>(deserializer: D) -> Result<Option<T>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Deserialize::deserialize(deserializer).map(Some)
}

pub(crate) fn dir_size_bytes(path: &std::path::Path) -> u64 {
    if !path.exists() {
        return 0;
    }
    let Ok(entries) = std::fs::read_dir(path) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if meta.is_file() {
            total = total.saturating_add(meta.len());
        } else if meta.is_dir() && !meta.file_type().is_symlink() {
            total = total.saturating_add(dir_size_bytes(&entry.path()));
        }
    }
    total
}

pub(crate) fn seal_opt_proxy_uri(
    data_dir: &str,
    proxy: Option<String>,
) -> Result<Option<String>, crate::core::error::ApiError> {
    let Some(raw) = proxy else {
        return Ok(None);
    };
    let store = crate::core::secrets::SecretStore::for_data_dir(data_dir);
    store.seal_proxy_uri(&raw).map(Some).map_err(|e| {
        crate::core::error::ApiError::Internal(format!("Failed to encrypt proxy: {e}"))
    })
}

pub(crate) fn build_browser_response_with_context(
    p: Browser,
    settings: &BrowsersSettings,
    is_running: bool,
    session: Option<&browser::BrowserSession>,
    disk_size_bytes: Option<u64>,
    data_dir: &str,
    base_rel: &str,
    ssot_profiles_dir: &std::path::Path,
    proxy_store: &crate::core::secrets::SecretStore,
) -> BrowserResponse {
    let default_for_workspace = settings.get_default_profile_for(&p.workspace_id);
    let is_default = default_for_workspace == Some(p.id.as_str())
        || (default_for_workspace.is_none() && p.id == "default");
    let extensions = p.extensions.unwrap_or_default();
    let mut fp = p.fingerprint_config;
    if fp.seed.unwrap_or(0) == 0 {
        fp.seed = Some(deterministic_seed_for_profile(&p.id));
    }

    let redacted_proxy = p
        .proxy
        .as_deref()
        .map(|raw| proxy_store.redact_stored_proxy_uri(raw));
    let (resolved_dir, storage_mode, has_cookies_db) =
        crate::core::browser::archive::inspect_profile_storage_with_base(
            &p.id,
            data_dir,
            base_rel,
            ssot_profiles_dir,
        );
    let user_data_dir = session
        .map(|s| s.user_data_dir.clone())
        .unwrap_or(resolved_dir);

    BrowserResponse {
        id: p.id,
        workspace_id: p.workspace_id,
        name: p.name,
        group_name: p.group_name,
        tags: p.tags,
        user_agent: p.user_agent,
        timezone: p.timezone,
        proxy: redacted_proxy,
        proxy_id: p.proxy_id,
        extensions,
        fingerprint_config: fp,
        startup_flags: p.startup_flags,
        startup_urls: p.startup_urls,
        runtime_version: p.runtime_version,
        deleted_at: p.deleted_at,
        is_default,
        created_at: p.created_at,
        updated_at: p.updated_at,
        is_running,
        pid: session.map(|s| s.pid),
        debugging_port: session.map(|s| s.debugging_port),
        ws_url: session.map(|s| s.ws_url.clone()),
        proxy_forward_port: session.and_then(|s| s.proxy_forward_port),
        disk_size_bytes,
        user_data_dir: Some(user_data_dir),
        storage_mode: Some(storage_mode),
        has_cookies_db: Some(has_cookies_db),
        active_url: None,
        active_title: None,
        tab_count: None,
        last_activity_at: None,
        session_checks: Vec::new(),
    }
}

pub(crate) fn build_browser_response(
    p: Browser,
    settings: &BrowsersSettings,
    is_running: bool,
    session: Option<&browser::BrowserSession>,
    disk_size_bytes: Option<u64>,
    data_dir: &str,
) -> BrowserResponse {
    let base_rel = crate::core::browser::archive::get_browsers_base_path_sync(data_dir);
    let ssot_profiles_dir = browser::BrowserProfile::default_profiles_dir();
    let proxy_store = crate::core::secrets::SecretStore::for_data_dir(data_dir);
    build_browser_response_with_context(
        p,
        settings,
        is_running,
        session,
        disk_size_bytes,
        data_dir,
        &base_rel,
        &ssot_profiles_dir,
        &proxy_store,
    )
}

pub(crate) async fn build_browser_response_async(
    p: Browser,
    settings: BrowsersSettings,
    is_running: bool,
    session: Option<browser::BrowserSession>,
    disk_size_bytes: Option<u64>,
    data_dir: String,
) -> BrowserResponse {
    let base_rel = crate::core::browser::archive::get_browsers_base_path(&data_dir).await;
    tokio::task::spawn_blocking(move || {
        let ssot_profiles_dir = browser::BrowserProfile::default_profiles_dir();
        let proxy_store = crate::core::secrets::SecretStore::for_data_dir(&data_dir);
        build_browser_response_with_context(
            p,
            &settings,
            is_running,
            session.as_ref(),
            disk_size_bytes,
            &data_dir,
            &base_rel,
            &ssot_profiles_dir,
            &proxy_store,
        )
    })
    .await
    .unwrap_or_else(|_| {
        panic!("build_browser_response_async blocking task panicked");
    })
}

pub(crate) fn apply_persisted_last_activity(
    resp: &mut BrowserResponse,
    log: Option<&BrowserActivityLog>,
) {
    let Some(entry) = log else {
        return;
    };
    resp.last_activity_at = Some(entry.created_at.clone());
    if resp.active_url.is_none() {
        resp.active_url = entry.url.clone();
    }
    if resp.active_title.is_none() {
        resp.active_title = entry.title.clone();
    }
    if resp.tab_count.is_none() {
        resp.tab_count = entry.tab_count;
    }
}

/// Populates `active_url`, `active_title`, and `tab_count` from Chromium's local CDP JSON endpoint when running,
/// and records meaningful page visits into `browser_activity_logs`.
pub(crate) async fn enrich_live_activity(state: &AppState, resp: &mut BrowserResponse) {
    if !resp.is_running {
        return;
    }
    let Some(port) = resp.debugging_port.filter(|&p| p > 0) else {
        return;
    };
    let prev_url = resp.active_url.clone();
    let prev_title = resp.active_title.clone();
    let prev_tabs = resp.tab_count;

    let Ok(targets) = browser::CdpConnection::list_page_targets(port).await else {
        return;
    };
    if targets.is_empty() {
        return;
    }
    resp.tab_count = Some(targets.len());

    let preferred = targets
        .iter()
        .find(|t| {
            t.url
                .as_deref()
                .is_some_and(|u| u.starts_with("http://") || u.starts_with("https://"))
        })
        .or_else(|| {
            targets.iter().find(|t| {
                t.url
                    .as_deref()
                    .is_some_and(|u| !u.starts_with("devtools://"))
            })
        })
        .or_else(|| targets.first());

    if let Some(target) = preferred {
        resp.active_url = target
            .url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        resp.active_title = target
            .title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        if resp.active_url == prev_url
            && resp.active_title == prev_title
            && resp.tab_count == prev_tabs
        {
            return;
        }
        let browser_id = resp.id.clone();
        let url_clone = resp.active_url.clone();
        let title_clone = resp.active_title.clone();
        let tabs = resp.tab_count;
        let _ = state
            .db
            .write(move |db| {
                let _ = db.browsers().record_live_page_activity(
                    &browser_id,
                    url_clone.as_deref(),
                    title_clone.as_deref(),
                    tabs,
                );
                Ok(())
            })
            .await;
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
#[schema(example = json!({
    "id": "profile_1",
    "workspaceId": "550e8400-e29b-41d4-a716-446655440000",
    "name": "Personal Profile",
    "groupName": "default",
    "tags": ["vip"],
    "userAgent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36",
    "timezone": "Asia/Ho_Chi_Minh",
    "proxy": "socks5://127.0.0.1:1080",
    "extensions": ["ublock"],
    "isDefault": true,
    "createdAt": "2026-08-25T00:00:00Z",
    "updatedAt": "2026-08-25T00:00:00Z",
    "isRunning": false
}))]
/// Browser profile descriptor
pub struct BrowserResponse {
    /// Unique browser profile identifier
    pub id: String,
    /// Owning workspace UUID identifier
    pub workspace_id: String,
    /// User-friendly profile label
    pub name: String,
    /// Logical group/folder name
    pub group_name: Option<String>,
    /// Profile tags
    pub tags: Vec<String>,
    /// Custom User-Agent header string
    pub user_agent: Option<String>,
    /// Emulated timezone ID
    pub timezone: Option<String>,
    /// Proxy server string
    pub proxy: Option<String>,
    /// Optional linked Proxy Pool ID
    pub proxy_id: Option<String>,
    /// Active extension identifiers configured for this profile
    pub extensions: Vec<String>,
    /// Deterministic antidetect fingerprint configuration
    pub fingerprint_config: FingerprintConfig,
    /// Extra startup Chromium CLI flags
    pub startup_flags: Vec<String>,
    /// Initial URLs opened on profile launch
    pub startup_urls: Vec<String>,
    /// Optional per-profile Chromium driver version override (defaults to active driver)
    pub runtime_version: Option<String>,
    /// Soft-delete timestamp (NULL if active)
    pub deleted_at: Option<String>,
    /// Whether this profile is currently configured as the workspace default
    pub is_default: bool,
    /// Creation timestamp (ISO 8601)
    pub created_at: String,
    /// Last update timestamp (ISO 8601)
    pub updated_at: String,
    /// Whether an active browser process is currently connected
    pub is_running: bool,
    /// Live OS PID while running
    pub pid: Option<u32>,
    /// Live CDP port while running
    pub debugging_port: Option<u16>,
    /// Live CDP WebSocket URL while running
    pub ws_url: Option<String>,
    /// Ephemeral local port of authenticated proxy forwarder if active
    pub proxy_forward_port: Option<u16>,
    /// Profile disk footprint in bytes (populated on detail inspect)
    pub disk_size_bytes: Option<u64>,
    /// Local Chromium `--user-data-dir` path for this profile
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user_data_dir: Option<String>,
    /// On-disk persistence mode (`dir`, `zip`, or `missing`)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub storage_mode: Option<String>,
    /// True if a Chromium Cookies SQLite file (or non-empty archive) exists on disk
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has_cookies_db: Option<bool>,
    /// Live URL currently active in the running Chromium session
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_url: Option<String>,
    /// Live page title currently active in the running Chromium session
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_title: Option<String>,
    /// Number of open page tabs in the running Chromium session
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tab_count: Option<usize>,
    /// Timestamp (ISO/SQLite UTC) of the most recent collected activity for this profile
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_activity_at: Option<String>,
    /// Persisted multi-domain live session check results keyed by domain
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub session_checks: Vec<crate::infrastructure::db::BrowserSessionCheckRecord>,
}

#[derive(Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
#[schema(example = json!({
    "id": "profile_1",
    "workspaceId": "550e8400-e29b-41d4-a716-446655440000",
    "name": "Personal Profile",
    "groupName": "marketing",
    "tags": ["sea"],
    "userAgent": "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36",
    "timezone": "Asia/Ho_Chi_Minh",
    "proxy": "socks5://127.0.0.1:1080",
    "extensions": ["ublock"]
}))]
/// Request payload for creating a new browser profile
pub struct CreateBrowserRequest {
    /// Optional custom ID (auto-generated if omitted)
    pub id: Option<String>,
    /// Owning workspace UUID (defaults to active local workspace)
    #[serde(default)]
    pub workspace_id: Option<String>,
    /// User-friendly profile name
    pub name: String,
    /// Optional group name
    #[serde(default)]
    pub group_name: Option<String>,
    /// Optional tags
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    /// Custom User-Agent header
    pub user_agent: Option<String>,
    /// Emulated timezone ID
    pub timezone: Option<String>,
    /// Optional proxy server URL
    pub proxy: Option<String>,
    /// Optional Proxy Pool ID
    #[serde(default)]
    pub proxy_id: Option<String>,
    /// Optional coherent hardware/OS preset ID (e.g. win11_chrome_148, macos_arm_chrome_148)
    #[serde(default)]
    pub preset: Option<String>,
    /// Optional extension identifiers
    pub extensions: Option<Vec<String>>,
    /// Optional antidetect fingerprint overrides
    #[serde(default)]
    pub fingerprint_config: Option<FingerprintConfig>,
    /// Randomize omitted hardware, display, locale, and User-Agent fields via backend matrix (defaults to true)
    #[serde(default)]
    pub randomize: Option<bool>,
    /// Optional extra Chromium startup flags
    #[serde(default)]
    pub startup_flags: Option<Vec<String>>,
    /// Optional startup URLs opened at launch
    #[serde(default)]
    pub startup_urls: Option<Vec<String>>,
    /// Optional Chromium driver version override (omit or null to follow active driver)
    #[serde(default)]
    pub runtime_version: Option<String>,
}

#[derive(Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
#[schema(example = json!({
    "name": "Updated Profile Name",
    "userAgent": null,
    "timezone": "UTC",
    "proxy": "http://10.0.0.1:8080",
    "extensions": ["ublock", "cookie-injector"]
}))]
/// Request payload for replacing an existing browser profile (PUT)
pub struct UpdateBrowserRequest {
    /// Profile display name (required non-empty on PUT)
    pub name: Option<String>,
    /// Group name
    #[serde(default)]
    pub group_name: Option<String>,
    /// Profile tags
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    /// New custom User-Agent
    pub user_agent: Option<String>,
    /// New emulated timezone ID
    pub timezone: Option<String>,
    /// New proxy server URL
    pub proxy: Option<String>,
    /// Optional Proxy Pool ID
    #[serde(default)]
    pub proxy_id: Option<String>,
    /// Optional coherent preset ID
    #[serde(default)]
    pub preset: Option<String>,
    /// Optional updated list of extension identifiers
    pub extensions: Option<Vec<String>>,
    /// Optional antidetect fingerprint config
    #[serde(default)]
    pub fingerprint_config: Option<FingerprintConfig>,
    /// Optional extra Chromium startup flags
    #[serde(default)]
    pub startup_flags: Option<Vec<String>>,
    /// Optional startup URLs
    #[serde(default)]
    pub startup_urls: Option<Vec<String>>,
    /// Optional Chromium driver version override
    #[serde(default)]
    pub runtime_version: Option<String>,
}

#[derive(Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
/// Partial update payload (PATCH) preserving omitted fields and clearing explicit null fields
pub struct PatchBrowserRequest {
    pub name: Option<String>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub group_name: Option<Option<String>>,
    pub tags: Option<Vec<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub user_agent: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub timezone: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub proxy: Option<Option<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub proxy_id: Option<Option<String>>,
    pub preset: Option<String>,
    pub extensions: Option<Vec<String>>,
    pub fingerprint_config: Option<FingerprintConfig>,
    pub startup_flags: Option<Vec<String>>,
    pub startup_urls: Option<Vec<String>>,
    #[serde(default, deserialize_with = "deserialize_some")]
    pub runtime_version: Option<Option<String>>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
/// Response payload when a browser process is terminated
pub struct StopBrowserResponse {
    pub status: String,
    pub message: String,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
/// Response returned upon creating a new browser profile
pub struct CreateBrowserResponse {
    pub success: bool,
    pub id: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub browser: Option<BrowserResponse>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
/// Confirmation returned upon updating a browser profile
pub struct UpdateBrowserResponse {
    pub success: bool,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub browser: Option<BrowserResponse>,
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
/// Confirmation returned upon deleting a browser profile
pub struct DeleteBrowserResponse {
    pub success: bool,
    pub message: String,
}

#[derive(Debug, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
/// Request payload for batch creating randomized browser profiles
pub struct BatchCreateBrowsersRequest {
    /// Number of profiles to generate (1..=50)
    pub count: u32,
    /// Optional OS filter (`auto`, `windows`, `macos`, `linux`)
    #[serde(default)]
    pub os_platform: Option<String>,
    /// Optional coherent hardware preset ID
    #[serde(default)]
    pub preset: Option<String>,
    /// Optional display name prefix (defaults to "Profile")
    #[serde(default)]
    pub name_prefix: Option<String>,
    /// Optional group folder name (defaults to "default")
    #[serde(default)]
    pub group_name: Option<String>,
    /// Optional owning workspace UUID
    #[serde(default)]
    pub workspace_id: Option<String>,
    /// Optional tags applied to every generated profile
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    /// Optional list of custom proxy URIs assigned round-robin across generated profiles
    #[serde(default)]
    pub proxies: Option<Vec<String>>,
    /// Optional Proxy Pool ID applied to generated profiles
    #[serde(default)]
    pub proxy_id: Option<String>,
    /// Optional Chromium driver version override
    #[serde(default)]
    pub runtime_version: Option<String>,
    /// Optional initial URLs opened on launch
    #[serde(default)]
    pub startup_urls: Option<Vec<String>>,
    /// Optional WebRTC policy (`proxy_shielded`, `disabled`, `default`)
    #[serde(default)]
    pub webrtc_mode: Option<String>,
    /// Optional unpacked extension paths or IDs applied to generated profiles
    #[serde(default)]
    pub extensions: Option<Vec<String>>,
    /// Optional navigator language override (e.g. `en-US`, `vi-VN`)
    #[serde(default)]
    pub lang: Option<String>,
    /// Optional IANA timezone applied when a proxy is assigned
    #[serde(default)]
    pub timezone: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
/// Response payload returned from batch browser creation
pub struct BatchCreateBrowsersResponse {
    pub success: bool,
    pub count: usize,
    pub created: Vec<BrowserResponse>,
}
