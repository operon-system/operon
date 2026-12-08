use crate::config::expander::{EnvExpander, canonical_dir};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SystemConfig {
    #[serde(default = "default_machine_name")]
    pub machine_name: String,
    #[serde(default)]
    pub auto_check_update: bool,
    #[serde(default = "default_channel")]
    pub update_channel: String,
    #[serde(default = "default_env")]
    pub environment: String,
}

fn default_machine_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| "DESKTOP".to_string())
}
fn default_channel() -> String {
    crate::constants::DEFAULT_UPDATE_CHANNEL.to_string()
}
fn default_env() -> String {
    "production".to_string()
}

impl Default for SystemConfig {
    fn default() -> Self {
        Self {
            machine_name: default_machine_name(),
            auto_check_update: false,
            update_channel: default_channel(),
            environment: default_env(),
        }
    }
}

impl SystemConfig {
    /// Returns true only when an existing `system.json` explicitly opts into update checks.
    pub fn should_auto_check_update() -> bool {
        let path = Self::config_path();
        let Ok(content) = fs::read_to_string(&path) else {
            return false;
        };
        let expanded = EnvExpander::expand(&content);
        serde_json::from_str::<Self>(&expanded)
            .map(|cfg| cfg.auto_check_update)
            .unwrap_or(false)
    }
    pub fn config_path() -> PathBuf {
        let dir = canonical_dir().join(crate::constants::PILLAR_SYSTEM);
        let _ = fs::create_dir_all(&dir);
        dir.join(crate::constants::FILE_SYSTEM_JSON)
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if path.exists()
            && let Ok(content) = fs::read_to_string(&path)
        {
            let expanded = EnvExpander::expand(&content);
            if let Ok(cfg) = serde_json::from_str::<Self>(&expanded) {
                return cfg;
            }
        }
        let default = Self::default();
        let _ = default.save();
        default
    }

    pub fn save(&self) -> Result<(), Box<dyn std::error::Error>> {
        let path = Self::config_path();
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let json_str = serde_json::to_string_pretty(self)?;
        fs::write(path, json_str)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_system_config_defaults() {
        let config = SystemConfig::default();
        assert_eq!(config.update_channel, "stable");
        assert!(!config.auto_check_update);
    }
}
