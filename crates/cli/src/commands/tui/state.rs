use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Gateway,
    Browser,
}

impl ActiveTab {
    pub fn next(self) -> Self {
        match self {
            Self::Gateway => Self::Browser,
            Self::Browser => Self::Gateway,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Gateway => Self::Browser,
            Self::Browser => Self::Gateway,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Gateway => "[1] GATEWAY",
            Self::Browser => "[2] BROWSER",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserState {
    pub installed: bool,
    pub version: String,
    pub executable_path: String,
    pub running_pids_count: usize,
    pub profile_count: usize,
}

impl Default for BrowserState {
    fn default() -> Self {
        Self {
            installed: false,
            version: "N/A".to_string(),
            executable_path: "N/A".to_string(),
            running_pids_count: 0,
            profile_count: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunnerState {
    pub gateway_reachable: bool,
    pub port: u16,
    pub db_size_str: String,
}

impl Default for RunnerState {
    fn default() -> Self {
        Self {
            gateway_reachable: false,
            port: 8765,
            db_size_str: "N/A".to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct TuiState {
    pub active_tab: ActiveTab,
    pub browser: BrowserState,
    pub runner: RunnerState,
    pub status_message: String,
    pub last_tick: Instant,
    pub tick_count: u64,
}

impl Default for TuiState {
    fn default() -> Self {
        Self {
            active_tab: ActiveTab::Gateway,
            browser: BrowserState::default(),
            runner: RunnerState::default(),
            status_message: "Ready. Hotkeys: (r) Refresh, (k) Kill Browsers, (q) Quit.".to_string(),
            last_tick: Instant::now(),
            tick_count: 0,
        }
    }
}

impl TuiState {
    pub async fn refresh(&mut self) {
        self.tick_count = self.tick_count.wrapping_add(1);
        self.last_tick = Instant::now();

        // 1. Probe Browser Profile Pool
        let base_dir = crate::core::browser::resolve_data_dir();
        let browser_status = crate::core::browser::resolver::get_runtime_status();
        let sessions = crate::core::browser::pid_tracker::list_sessions(&base_dir, true);
        let profile_count = crate::core::browser::BrowserProfile::list_all(&base_dir)
            .map(|list| list.len())
            .unwrap_or(0);

        self.browser = BrowserState {
            installed: browser_status.installed,
            version: browser_status.pinned_version,
            executable_path: browser_status.executable_path,
            running_pids_count: sessions.len(),
            profile_count,
        };

        // 3. Probe Local Gateway
        let config = crate::config::AppConfig::load();
        let host = std::env::var(crate::constants::ENV_GATEWAY_HOST)
            .unwrap_or_else(|_| crate::constants::DEFAULT_HOST.to_string());
        let port = std::env::var(crate::constants::ENV_GATEWAY_PORT)
            .unwrap_or_else(|_| config.server_port.to_string());
        let port_u16 = port.parse::<u16>().unwrap_or(8765);
        let health_url = format!("http://{}:{}/api/v1/health", host, port);

        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_millis(400))
            .build();
        let gateway_running = match client {
            Ok(c) => match c.get(&health_url).send().await {
                Ok(res) => res.status().is_success(),
                _ => false,
            },
            _ => false,
        };

        let db_path = std::path::PathBuf::from(&config.data_dir)
            .join(crate::constants::DIR_DATA)
            .join(crate::constants::FILE_OPERON_SQLITE);
        let db_size_str = if db_path.exists() {
            std::fs::metadata(&db_path)
                .map(|meta| format!("{:.2} KB", meta.len() as f64 / 1024.0))
                .unwrap_or_else(|_| "Present".to_string())
        } else {
            "Not initialized".to_string()
        };

        self.runner = RunnerState {
            gateway_reachable: gateway_running,
            port: port_u16,
            db_size_str,
        };
    }
}
