pub mod browser;
pub mod expander;
pub mod inspector;
pub mod registry;
pub mod runner;
pub mod system;

pub use browser::BrowserConfig;
pub use expander::{EnvExpander, canonical_dir, canonical_ssot_dir};
pub use inspector::{ConfigController, ConfigOptionDef};
pub use registry::ConfigRegistry;
pub use runner::RunnerConfig;
pub use system::SystemConfig;

use serde::Deserialize;
use std::env;

#[derive(Debug, Clone, Deserialize)]
pub struct AppConfig {
    pub server_host: String,
    pub server_port: u16,
    pub environment: String,
    pub log_level: String,
    pub data_dir: String,
}

fn resolve_data_dir_from_env(env_value: Option<&str>) -> String {
    if let Some(raw) = env_value {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    canonical_ssot_dir()
        .join(crate::constants::DIR_DATA)
        .to_string_lossy()
        .to_string()
}

impl AppConfig {
    pub fn load() -> Self {
        let mut server_host = env::var(crate::constants::ENV_GATEWAY_HOST)
            .unwrap_or_else(|_| crate::constants::DEFAULT_HOST.to_string());

        let mut server_port = env::var(crate::constants::ENV_GATEWAY_PORT)
            .unwrap_or_else(|_| crate::constants::DEFAULT_GATEWAY_PORT.to_string())
            .parse()
            .unwrap_or(crate::constants::DEFAULT_GATEWAY_PORT);

        // Check command line arguments for --port / -p, --host / -H
        let args: Vec<String> = env::args().collect();
        for i in 0..args.len() {
            if (args[i] == "--port" || args[i] == "-p")
                && i + 1 < args.len()
                && let Ok(p) = args[i + 1].parse::<u16>()
            {
                server_port = p;
            }
            if (args[i] == "--host" || args[i] == "-H") && i + 1 < args.len() {
                server_host = args[i + 1].clone();
            }
        }

        let environment =
            env::var(crate::constants::ENV_APP_ENV).unwrap_or_else(|_| "development".to_string());

        let log_level =
            env::var(crate::constants::ENV_RUST_LOG).unwrap_or_else(|_| "info".to_string());

        let env_data_dir = env::var(crate::constants::ENV_DATA_DIR).ok();
        let data_dir = resolve_data_dir_from_env(env_data_dir.as_deref());

        Self {
            server_host,
            server_port,
            environment,
            log_level,
            data_dir,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_data_dir_ignores_empty_and_whitespace_env_values() {
        let expected_default = canonical_ssot_dir()
            .join(crate::constants::DIR_DATA)
            .to_string_lossy()
            .to_string();
        assert_eq!(resolve_data_dir_from_env(None), expected_default);
        assert_eq!(resolve_data_dir_from_env(Some("")), expected_default);
        assert_eq!(resolve_data_dir_from_env(Some("   \t ")), expected_default);
        assert_eq!(
            resolve_data_dir_from_env(Some("  /custom/operon  ")),
            "/custom/operon"
        );
    }
}
