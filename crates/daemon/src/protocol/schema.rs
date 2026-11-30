use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Unique identifier for an execution job
pub type JobId = String;

/// Driver category to execute the job
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DriverType {
    Shell,
    Agent,
    Browser,
    Http,
    #[serde(untagged)]
    Custom(String),
}

impl std::fmt::Display for DriverType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DriverType::Shell => write!(f, "shell"),
            DriverType::Agent => write!(f, "agent"),
            DriverType::Browser => write!(f, "browser"),
            DriverType::Http => write!(f, "http"),
            DriverType::Custom(s) => write!(f, "{}", s),
        }
    }
}

/// Execution status of a job
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum JobStatus {
    Pending,
    Running,
    Completed,
    Failed,
    Cancelled,
    TimedOut,
}

/// Channel source of a log chunk
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogChannel {
    Stdout,
    Stderr,
    System,
}

/// Individual streaming log line or text chunk
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogChunk {
    pub job_id: JobId,
    pub timestamp: i64,
    pub channel: LogChannel,
    pub text: String,
}

impl LogChunk {
    pub fn new(job_id: impl Into<JobId>, channel: LogChannel, text: impl Into<String>) -> Self {
        Self {
            job_id: job_id.into(),
            timestamp: Utc::now().timestamp_millis(),
            channel,
            text: text.into(),
        }
    }
}

/// Universal job specification dispatchable to any driver
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Job {
    pub id: JobId,
    pub driver: DriverType,
    #[serde(default)]
    pub payload: serde_json::Value,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub env: Option<HashMap<String, String>>,
    #[serde(default = "default_timeout_ms")]
    pub timeout_ms: u64,
    #[serde(default)]
    pub created_at: Option<DateTime<Utc>>,
}

fn default_timeout_ms() -> u64 {
    300_000 // 5 minutes default
}

/// Final outcome of a job execution
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JobResult {
    pub job_id: JobId,
    pub status: JobStatus,
    pub exit_code: Option<i32>,
    pub duration_ms: u64,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub output: Option<serde_json::Value>,
}

impl JobResult {
    pub fn success(
        job_id: impl Into<JobId>,
        duration_ms: u64,
        output: Option<serde_json::Value>,
    ) -> Self {
        Self {
            job_id: job_id.into(),
            status: JobStatus::Completed,
            exit_code: Some(0),
            duration_ms,
            error: None,
            output,
        }
    }

    pub fn failure(
        job_id: impl Into<JobId>,
        exit_code: Option<i32>,
        duration_ms: u64,
        error: impl Into<String>,
    ) -> Self {
        Self {
            job_id: job_id.into(),
            status: JobStatus::Failed,
            exit_code,
            duration_ms,
            error: Some(error.into()),
            output: None,
        }
    }

    pub fn timed_out(job_id: impl Into<JobId>, duration_ms: u64) -> Self {
        Self {
            job_id: job_id.into(),
            status: JobStatus::TimedOut,
            exit_code: Some(124),
            duration_ms,
            error: Some("Execution timed out".to_string()),
            output: None,
        }
    }

    pub fn cancelled(job_id: impl Into<JobId>, duration_ms: u64) -> Self {
        Self {
            job_id: job_id.into(),
            status: JobStatus::Cancelled,
            exit_code: Some(130),
            duration_ms,
            error: Some("Execution cancelled".to_string()),
            output: None,
        }
    }
}

impl Job {
    pub fn new(id: impl Into<JobId>, driver: DriverType, payload: serde_json::Value) -> Self {
        Self {
            id: id.into(),
            driver,
            payload,
            cwd: None,
            env: None,
            timeout_ms: default_timeout_ms(),
            created_at: Some(Utc::now()),
        }
    }

    /// Attempt to parse payload into strongly-typed BrowserJobPayload
    pub fn as_browser_payload(&self) -> Result<BrowserJobPayload, serde_json::Error> {
        serde_json::from_value(self.payload.clone())
    }
}

fn default_true() -> bool {
    true
}

fn default_window_width() -> u32 {
    1280
}

fn default_window_height() -> u32 {
    720
}

/// Window dimensions specification
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowSizeConfig {
    #[serde(default = "default_window_width")]
    pub width: u32,
    #[serde(default = "default_window_height")]
    pub height: u32,
}

impl Default for WindowSizeConfig {
    fn default() -> Self {
        Self {
            width: default_window_width(),
            height: default_window_height(),
        }
    }
}

/// Deterministic PRNG hardware fingerprint emulation options for Antidetect Chromium
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FingerprintConfig {
    /// Deterministic 32-bit PRNG seed (--fingerprint=<seed>)
    #[serde(default)]
    pub seed: Option<u32>,
    /// Target OS platform (--fingerprint-platform: windows, macos, linux)
    #[serde(default)]
    pub platform: Option<String>,
    /// Operating system version string (--fingerprint-platform-version: "10.0.0", "15.2.0")
    #[serde(default, alias = "platformVersion")]
    pub platform_version: Option<String>,
    /// Browser brand name (--fingerprint-brand: Chrome, Edge, Opera)
    #[serde(default)]
    pub brand: Option<String>,
    /// Browser brand version string (--fingerprint-brand-version: "148.0.7778.215")
    #[serde(default, alias = "brandVersion")]
    pub brand_version: Option<String>,
    /// CPU core count override (--fingerprint-hardware-concurrency: 8, 16)
    #[serde(default, alias = "hardwareConcurrency")]
    pub hardware_concurrency: Option<u32>,
    /// Timezone override (--timezone: "Asia/Ho_Chi_Minh", "UTC")
    #[serde(default)]
    pub timezone: Option<String>,
    /// UI language locale (--lang: "vi-VN", "en-US")
    #[serde(default)]
    pub lang: Option<String>,
    /// HTTP Accept-Language header (--accept-lang: "vi-VN,vi,en-US,en")
    #[serde(default, alias = "acceptLang")]
    pub accept_lang: Option<String>,
}

/// Proxy network routing options for Bridge & Chromium
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyConfig {
    /// Proxy server address (e.g. "socks5://127.0.0.1:1080" or "http://127.0.0.1:8118")
    pub server: String,
    /// Optional authentication username
    #[serde(default)]
    pub username: Option<String>,
    /// Optional authentication password
    #[serde(default)]
    pub password: Option<String>,
    /// Disable non-proxied UDP to eliminate WebRTC STUN leaks (default: true)
    #[serde(default = "default_true", alias = "disableUdp")]
    pub disable_udp: bool,
}

/// Standard browser engine category (Chromium, Firefox, or extensible Custom)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum BrowserType {
    /// Chromium-based engines (Chromium, Chrome, Antidetect, Edge, Brave) using Chrome DevTools Protocol (CDP)
    #[serde(alias = "chrome", alias = "stealth", alias = "edge", alias = "brave")]
    #[default]
    Chromium,
    /// Firefox / Gecko engines using Marionette or WebDriver BiDi
    #[serde(alias = "gecko", alias = "waterfox")]
    Firefox,
    /// Extensible custom browser binary or engine
    #[serde(untagged)]
    Custom(String),
}

impl std::fmt::Display for BrowserType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BrowserType::Chromium => write!(f, "chromium"),
            BrowserType::Firefox => write!(f, "firefox"),
            BrowserType::Custom(s) => write!(f, "{}", s),
        }
    }
}

impl BrowserType {
    /// Checks if engine is Chromium-based
    pub fn is_chromium(&self) -> bool {
        matches!(self, BrowserType::Chromium)
    }

    /// Checks if engine is Firefox / Gecko-based
    pub fn is_firefox(&self) -> bool {
        matches!(self, BrowserType::Firefox)
    }

    /// Returns the standard headless argument for this engine
    pub fn default_headless_flag(&self) -> &'static str {
        match self {
            BrowserType::Firefox => "--headless",
            _ => "--headless=new",
        }
    }
}

/// Comprehensive browser execution and sandbox environment configuration
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct BrowserConfig {
    /// Standard browser engine category (Chromium, Firefox, or Custom)
    #[serde(default, alias = "type", alias = "browserType")]
    pub browser_type: Option<BrowserType>,
    /// Isolated browser profile identifier (sandbox directory name under ~/.operon/browser/profiles/)
    #[serde(default, alias = "profile", alias = "profileId", alias = "browserId")]
    pub browser_id: Option<String>,
    /// Specific Antidetect Chromium version ("148", "lts", "148.0.7778.215")
    #[serde(default)]
    pub version: Option<String>,
    /// Launch in headless mode (default: true)
    #[serde(default)]
    pub headless: Option<bool>,
    /// Custom user data directory (overrides default ~/.operon/browser/profiles/<id>)
    #[serde(default, alias = "userDataDir")]
    pub user_data_dir: Option<String>,
    /// Chrome DevTools Protocol debugging port
    #[serde(default, alias = "debuggingPort", alias = "port")]
    pub debugging_port: Option<u16>,
    /// Deterministic stealth hardware fingerprint settings
    #[serde(default)]
    pub fingerprint: Option<FingerprintConfig>,
    /// Network proxy configuration (e.g. SOCKS5 1080)
    #[serde(default)]
    pub proxy: Option<ProxyConfig>,
    /// Extension directory paths to unpack and load
    #[serde(default, alias = "extensionPaths", alias = "loadExtensions")]
    pub extensions: Vec<String>,
    /// Custom raw Chromium command-line arguments
    #[serde(default, alias = "args", alias = "customArgs")]
    pub custom_args: Vec<String>,
    /// Window dimensions (width, height)
    #[serde(default, alias = "windowSize")]
    pub window_size: Option<WindowSizeConfig>,
    /// Gracefully close browser process tree upon task completion
    #[serde(default = "default_true", alias = "closeBrowserOnFinish")]
    pub close_browser_on_finish: bool,
}

/// Target action for standalone browser operations
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum BrowserAction {
    /// Launch a persistent or disposable browser profile
    Launch,
    /// Inspect status of installed browser runtimes and active version
    #[default]
    Status,
    /// Delete browser cache and temporary sandboxes to reclaim disk space
    Clean,
    /// Output the absolute executable path of the browser runtime
    Path,
    /// Probe browser capabilities and release manifest
    Probe,
    /// List locally installed runtimes
    List,
}

impl std::fmt::Display for BrowserAction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BrowserAction::Launch => write!(f, "launch"),
            BrowserAction::Status => write!(f, "status"),
            BrowserAction::Clean => write!(f, "clean"),
            BrowserAction::Path => write!(f, "path"),
            BrowserAction::Probe => write!(f, "probe"),
            BrowserAction::List => write!(f, "list"),
        }
    }
}

/// Typed specification for standalone browser jobs
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BrowserJobPayload {
    /// Target browser operation (default: status)
    #[serde(default)]
    pub action: BrowserAction,
    /// Browser environment and antidetect configuration
    #[serde(default)]
    pub browser: BrowserConfig,
    /// Initial URL to navigate upon launch (if action is Launch)
    #[serde(default)]
    pub url: Option<String>,
    /// Target CLI executable ("operon", "browser")
    #[serde(default)]
    pub target: Option<String>,
}

/// Structured outcome payload for completed Browser operations
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BrowserJobOutput {
    pub browser_id: Option<String>,
    pub pid: Option<u32>,
    pub debugging_port: Option<u16>,
    pub ws_endpoint: Option<String>,
    pub user_data_dir: Option<String>,
    pub runtime_version: Option<String>,
    pub executable_path: Option<String>,
    #[serde(default)]
    pub status: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_driver_type_display_and_serde() {
        assert_eq!(DriverType::Browser.to_string(), "browser");

        let json = serde_json::to_string(&DriverType::Browser).unwrap();
        assert_eq!(json, "\"browser\"");

        let parsed: DriverType = serde_json::from_str("\"browser\"").unwrap();
        assert_eq!(parsed, DriverType::Browser);
    }

    #[test]
    fn test_browser_type_standard_and_custom() {
        let c: BrowserType = serde_json::from_str("\"chromium\"").unwrap();
        assert_eq!(c, BrowserType::Chromium);
        assert!(c.is_chromium());
        assert_eq!(c.to_string(), "chromium");

        let f: BrowserType = serde_json::from_str("\"firefox\"").unwrap();
        assert_eq!(f, BrowserType::Firefox);
        assert!(f.is_firefox());
        assert_eq!(f.to_string(), "firefox");

        let custom: BrowserType = serde_json::from_str("\"webkit\"").unwrap();
        assert_eq!(custom, BrowserType::Custom("webkit".to_string()));
        assert_eq!(custom.to_string(), "webkit");
    }

    #[test]
    fn test_browser_payload_action() {
        let json = serde_json::json!({
            "action": "launch",
            "url": "https://iphey.com",
            "browser": {
                "browserId": "stealth_sandbox",
                "headless": false,
                "version": "148"
            }
        });

        let payload: BrowserJobPayload = serde_json::from_value(json).unwrap();
        assert_eq!(payload.action, BrowserAction::Launch);
        assert_eq!(payload.url.as_deref(), Some("https://iphey.com"));
        assert_eq!(
            payload.browser.browser_id.as_deref(),
            Some("stealth_sandbox")
        );
        assert_eq!(payload.browser.version.as_deref(), Some("148"));
    }

    #[test]
    fn test_fixture_browser_standalone() {
        let fixture_str = include_str!("../../fixtures/job_browser_standalone.json");
        let job: Job = serde_json::from_str(fixture_str).unwrap();
        assert_eq!(job.driver, DriverType::Browser);

        let browser_payload = job.as_browser_payload().unwrap();
        assert_eq!(browser_payload.action, BrowserAction::Status);
    }
}
