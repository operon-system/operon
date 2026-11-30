use serde::{Deserialize, Serialize};

/// Authentication health status reported by the agent during probe
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentAuthStatus {
    pub valid: bool,
    pub email: String,
    pub provider: String,
}

/// Capability manifest returned by an AI agent during handshake discovery
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentManifest {
    pub protocol: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub engine: String,
    pub auth: AgentAuthStatus,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub models: Vec<String>,
    #[serde(default)]
    pub proxy_ready: bool,
}

impl AgentManifest {
    /// Validates whether the agent matches operon.agent.v1 protocol specifications
    pub fn is_compatible(&self) -> bool {
        self.protocol
            .starts_with(crate::constants::PROTOCOL_PREFIX_AGENT)
    }
}

use std::collections::HashMap;

/// Capability manifest returned by CLI browser antidetect engine
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserManifest {
    pub protocol: String,
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub engine: String,
    #[serde(default)]
    pub status: String,
    #[serde(default, alias = "activeVersion")]
    pub active_version: String,
    #[serde(default, alias = "executablePath")]
    pub executable_path: Option<String>,
    #[serde(default)]
    pub capabilities: Vec<String>,
    #[serde(default)]
    pub channels: HashMap<String, String>,
}

impl BrowserManifest {
    /// Validates whether the browser engine matches operon.browser.v1 protocol specifications
    pub fn is_compatible(&self) -> bool {
        self.protocol
            .starts_with(crate::constants::PROTOCOL_PREFIX_BROWSER)
    }
}
