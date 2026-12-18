pub mod config;
pub mod detector;
pub mod downloader;
pub mod extractor;
pub mod paths;
pub mod types;

pub use config::{
    canonical_ssot_dir, get_active_runtime_name, get_active_version, get_browser_config_path,
    set_active_runtime, set_active_version,
};
pub use detector::{
    detect_host_browsers, detect_version_from_dir, get_runtime_status, list_installed_runtimes,
    list_installed_runtimes_without_sizes,
};
pub use downloader::{
    DownloadProgressEvent, cancel_driver_download, classify_driver_error_code,
    download_chromium_runtime, download_stealth_runtime, download_stealth_runtime_with_progress,
    ensure_stealth_runtime_single_flight, get_download_url, get_download_urls,
    list_active_driver_downloads, resolve_installed_runtime_executable_path,
    resolve_runtime_executable_path, subscribe_driver_downloads,
};
pub use extractor::unpack_archive_file;
pub use paths::{
    calculate_dir_size, clean_runtime, get_platform_exe_rel_path, get_platform_key,
    get_runtime_dir, get_runtime_exe_path, resolve_data_dir,
};
pub use types::{
    BrowserConfigFile, DEFAULT_SSOT_DIR_NAME, DetectedHostBrowser, InstalledRuntimeInfo,
    PINNED_CHROMIUM_REVISION, PINNED_CHROMIUM_VERSION, PINNED_STEALTH_CHROMIUM_VERSION,
    RuntimeStatus,
};
