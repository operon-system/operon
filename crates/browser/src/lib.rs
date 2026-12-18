pub mod cdp;
pub mod constants;
pub mod cookies;
pub mod coordinator;
pub mod extension;
pub mod launcher;
pub mod manager;
pub mod manifest;
pub mod packer;
pub mod profile;
pub mod proxy;
pub mod proxy_forwarder;
pub mod resolver;

pub use cdp::{
    CdpConnection, CdpSession, InputSyncManager, InputSyncOptions, InputSyncStateSnapshot,
    InputSyncTarget, PageTabInfo, RawStealthAuditOutput, ScreenshotCapture, StealthAuditCheck,
    SyncStopCallback, WindowTeleportTarget, build_offline_stealth_audit_expression,
    focus_browser_window, minimize_browser_window, run_offline_stealth_audit,
    teleport_browser_window, teleport_browser_window_with_pid, teleport_browser_windows_batch,
    teleport_browser_windows_targets,
};
pub use cookies::{
    CookieFormat, PortableCookie, export_cookies_via_cdp, format_cookies, format_cookies_json,
    format_netscape_cookies, import_cookies_via_cdp, parse_cookies, parse_cookies_json,
    parse_netscape_cookies,
};
pub use packer::{DEFAULT_PROFILE_IGNORE, PackReport, ProfilePacker, UnpackReport};
pub use proxy::{ProxyProbe, ProxyProbeResult};
pub use proxy_forwarder::{ProxyEndpoint, ProxyForwarder, browser_forwarders, redact_proxy_url};

pub use coordinator::{connected_browsers, get_browser_launcher_lock};
pub use extension::{
    Extension, ExtensionRegistry, RemoteExtensionManifest, fetch_available_extensions,
    install_remote_extension, resolve_profile_extension_paths, strip_windows_verbatim,
};
pub use launcher::{BrowserLauncher, BrowserLauncherOptions};
pub use manager::{
    BrowserManager, BrowserManagerOptions, BrowserSession, browser_launchers, browser_registry,
    browser_sessions, epoch_now_secs, extract_forced_device_scale_factor, graceful_stop_browser,
    graceful_stop_browser_with_timeout, kill_browser_processes, sanitize_browser_profile,
    touch_session_activity,
};
pub use manifest::{
    BrowserManifest, DRIVER_CAPABILITIES_JSON, PlatformAsset, ReleaseEntry, fetch_manifest,
};
pub use profile::{BrowserPreset, BrowserPresetSpec, BrowserProfile};
pub use resolver::{
    BrowserConfigFile, DetectedHostBrowser, DownloadProgressEvent, InstalledRuntimeInfo,
    PINNED_CHROMIUM_REVISION, PINNED_CHROMIUM_VERSION, PINNED_STEALTH_CHROMIUM_VERSION,
    RuntimeStatus, cancel_driver_download, classify_driver_error_code, clean_runtime,
    detect_host_browsers, detect_version_from_dir, download_chromium_runtime,
    download_stealth_runtime, download_stealth_runtime_with_progress,
    ensure_stealth_runtime_single_flight, get_active_runtime_name, get_active_version,
    get_browser_config_path, get_download_url, get_platform_exe_rel_path, get_platform_key,
    get_runtime_dir, get_runtime_exe_path, get_runtime_status, list_active_driver_downloads,
    list_installed_runtimes, list_installed_runtimes_without_sizes, resolve_data_dir,
    resolve_installed_runtime_executable_path, resolve_runtime_executable_path, set_active_runtime,
    set_active_version, subscribe_driver_downloads,
};
