//! Enterprise Constants for CLI Ecosystem
//! Single Source of Truth (SSOT) Architecture

pub mod ports {
    /// Default port for Local Gateway HTTP and WebSocket API server
    pub const DEFAULT_GATEWAY_PORT: u16 = 8765;
    /// Default SOCKS5 proxy port
    pub const DEFAULT_SOCKS5_PORT: u16 = 1080;
    /// Default HTTP gateway proxy port
    pub const DEFAULT_HTTP_GATEWAY_PORT: u16 = 8118;
    /// Default Chrome DevTools Protocol (CDP) port
    pub const DEFAULT_CDP_PORT: u16 = 9222;
    /// Default local SSH tunnel port
    pub const DEFAULT_SSH_TUNNEL_PORT: u16 = 2222;
}

pub mod protocols {
    /// Protocol identifier for dedicated browser runtime v1
    pub const PROTOCOL_BROWSER_V1: &str = "operon.browser.v1";
    /// Protocol identifier for local run agent v1
    pub const PROTOCOL_AGENT_V1: &str = "operon.agent.v1";
}

pub mod pillars {
    pub const PILLAR_GATEWAY: &str = "gateway";
    pub const PILLAR_BROWSER: &str = "browser";
    pub const PILLAR_GATEWAY: &str = "gateway";
    pub const PILLAR_SYSTEM: &str = "system";

    pub const ALL_PILLARS: &[&str] =
        &[PILLAR_GATEWAY, PILLAR_BROWSER, PILLAR_GATEWAY, PILLAR_SYSTEM];
}

pub mod envs {
    // Canonical OperonEcosystem Environment Variables (SSOT) — techstack naming (plan 011).
    // No brand prefixes (TQ_/OPERON_/OPERON_/AUTOMA_ are banned). One name per variable,
    // no fallback chains — missing required values fail fast at the call site.
    pub const ENV_DATA_DIR: &str = "DATA_DIR";
    pub const ENV_APP_ENV: &str = "APP_ENV";
    pub const ENV_GATEWAY_HOST: &str = "GATEWAY_HOST";
    pub const ENV_GATEWAY_PORT: &str = "GATEWAY_PORT";
    pub const ENV_GATEWAY_TOKEN: &str = "OPERON_GATEWAY_TOKEN";
    pub const ENV_RUST_LOG: &str = "RUST_LOG";
    pub const ENV_CHROME_NO_SANDBOX: &str = "CHROME_NO_SANDBOX";
    pub const ENV_EXTENSION_PATH: &str = "EXTENSION_PATH";

    pub const ENV_ALL_PROXY: &str = "ALL_PROXY";
    pub const ENV_HTTP_PROXY: &str = "HTTP_PROXY";
}

pub mod endpoints {
    pub const DEFAULT_HOST: &str = "127.0.0.1";
    pub const DEFAULT_DOCS_URL: &str = "https://tuquet.com";
    pub const DEFAULT_UPDATE_CHANNEL: &str = "stable";
    pub const GITHUB_REPO: &str = "operon-system/operon";
}

pub mod paths {
    pub const DEFAULT_SSOT_ROOT_DIR: &str = ".operon";

    pub const FILE_OPERON_SQLITE: &str = "operon.sqlite";
    pub const FILE_GATEWAY_JSON: &str = "gateway.json";
    pub const FILE_BROWSER_JSON: &str = "browser.json";
    pub const FILE_WORKER_JSON: &str = "gateway.json";
    pub const FILE_SYSTEM_JSON: &str = "system.json";
    pub const FILE_IDENTITY_JSON: &str = ".identity.json";
    pub const FILE_ENVIRONMENTS_JSON: &str = "environments.json";
    pub const FILE_WORKER_PID: &str = "gateway.pid";
    pub const FILE_WORKER_LOG: &str = "gateway.log";
    pub const FILE_WORKER_TOKEN: &str = "gateway.token";

    pub const DIR_DATA: &str = "data";
    pub const DIR_WORKER: &str = "gateway";
    pub const DIR_RUNTIMES: &str = "runtimes";
    pub const DIR_PROFILES: &str = "profiles";
    pub const DIR_EXTENSIONS: &str = "extensions";
    pub const DIR_STEALTH: &str = "stealth";
    pub const DIR_PIDS: &str = "pids";
    pub const DIR_LOGS: &str = "logs";
    pub const DIR_CONFIG: &str = "config";
    pub const DIR_SYSTEM: &str = "system";
}

pub mod tools {
    pub const DEFAULT_SSH_KEY_NAME: &str = "id_ed25519";
    pub const DEFAULT_SSH_ALIVE_INTERVAL: u32 = 15;
    pub const DEFAULT_SSH_ALIVE_COUNT_MAX: u32 = 3;
    pub const DEFAULT_HEARTBEAT_INTERVAL_SECS: u64 = 30;
    pub const DEFAULT_TIMEOUT_SECS: u64 = 300;
    pub const DEFAULT_BROWSER_NAME: &str = "chromium";
    pub const DEFAULT_VIEWPORT_WIDTH: u32 = 1280;
    pub const DEFAULT_VIEWPORT_HEIGHT: u32 = 800;
    pub const DEFAULT_MAX_CONCURRENT_JOBS: usize = 2;
    pub const PINNED_CHROMIUM_REVISION: &str = "134.0.6998.35";
}

pub mod messages;

// Flat re-exports of common constants for ergonomics
pub use endpoints::*;
pub use envs::*;
pub use messages::*;
pub use paths::*;
pub use pillars::*;
pub use ports::*;
pub use protocols::*;
pub use tools::*;
