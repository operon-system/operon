pub mod grid;
pub mod patch;

pub use grid::*;
pub use patch::*;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Default)]
#[serde(rename_all = "camelCase", default)]
#[schema(example = json!({
    "engine": {
        "type": "chromium",
        "runtimeVersion": null,
        "headless": false,
        "startUrl": "https://www.google.com",
        "userAgent": null,
        "extraFlags": []
    },
    "resources": {
        "cpuThreads": 0,
        "maxConcurrentSessions": 0,
        "minFreeMemoryMb": 1024,
        "maxCpuPercent": 90,
        "launchStaggerMs": 500,
        "jsHeapLimitMb": 0
    },
    "grid": {
        "enabled": true,
        "matrix": { "columns": 3, "rows": 2 },
        "display": { "screenWidth": 1920, "screenHeight": 1080, "offsetX": 0, "offsetY": 0, "margin": 8, "monitorIndex": 0 },
        "behavior": { "autoRecycleSlots": true, "enforceCdpBounds": true, "scaleFactor": 1.0 }
    },
    "optimization": {
        "muteAudio": false,
        "disableDevShmUsage": true,
        "diskCacheSizeMb": 0,
        "blockImages": false,
        "disableGpu": false
    },
    "network": {
        "proxyFailClosed": true,
        "proxyProbeTimeoutSecs": 10,
        "webrtcMode": "proxy_shielded",
        "bypassList": null
    },
    "lifecycle": {
        "launchTimeoutSecs": 30,
        "gracefulShutdownTimeoutSecs": 5,
        "idleSessionTimeoutSecs": 0,
        "autoClearCacheOnStop": true
    },
    "workspaceDefaults": {}
}))]
pub struct BrowsersSettings {
    pub engine: EngineSettings,
    pub resources: ResourceSettings,
    pub grid: GridSettings,
    pub optimization: OptimizationSettings,
    pub network: NetworkSettings,
    pub lifecycle: LifecycleSettings,
    pub workspace_defaults: HashMap<String, String>,
}

// === NAMESPACE 1: ANTIDETECT ENGINE ===
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct EngineSettings {
    /// Locked antidetect engine identifier ("chromium")
    #[serde(rename = "type")]
    pub engine_type: String,
    /// Optional installed antidetect runtime version under ~/.operon/browser/runtimes/
    pub runtime_version: Option<String>,
    pub headless: bool,
    /// Optional default URL opened when starting profiles that do not define startup URLs
    pub start_url: Option<String>,
    pub user_agent: Option<String>,
    pub extra_flags: Vec<String>,
}

impl Default for EngineSettings {
    fn default() -> Self {
        Self {
            engine_type: "chromium".to_string(),
            runtime_version: None,
            headless: false,
            start_url: None,
            user_agent: None,
            extra_flags: Vec::new(),
        }
    }
}

// === NAMESPACE 2: HARDWARE & CONCURRENCY GUARDRAILS ===
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct ResourceSettings {
    /// Renderer thread/process ceiling per browser (0 = auto)
    pub cpu_threads: u32,
    /// Max active browser sessions allowed concurrently (0 = auto)
    pub max_concurrent_sessions: u32,
    /// Refuse new sessions when host free RAM drops below this MB floor (0 = disable guard)
    pub min_free_memory_mb: u32,
    /// Refuse new sessions while host CPU load stays at or above this percentage (0 = disable guard)
    pub max_cpu_percent: u8,
    /// Minimum delay in ms between sequential Chromium launches (0..=10000)
    pub launch_stagger_ms: u32,
    /// Optional V8 old-space heap limit in MB per renderer (0 = Chromium default)
    pub js_heap_limit_mb: u32,
}

impl Default for ResourceSettings {
    fn default() -> Self {
        Self {
            cpu_threads: 0,
            max_concurrent_sessions: 0,
            min_free_memory_mb: 1024,
            max_cpu_percent: 90,
            launch_stagger_ms: 500,
            js_heap_limit_mb: 0,
        }
    }
}

impl ResourceSettings {
    /// Resolves effective Chromium `--renderer-process-limit` clamped to host logical threads.
    pub fn effective_cpu_threads(&self, host_logical_threads: usize) -> u32 {
        let max_threads = host_logical_threads.max(1) as u32;
        if self.cpu_threads == 0 {
            (max_threads / 2).clamp(1, 4)
        } else {
            self.cpu_threads.clamp(1, max_threads)
        }
    }

    /// Resolves effective concurrent session cap from host RAM and logical threads when auto (0).
    pub fn effective_max_sessions(
        &self,
        host_logical_threads: usize,
        total_memory_bytes: u64,
    ) -> u32 {
        if self.max_concurrent_sessions > 0 {
            return self.max_concurrent_sessions;
        }
        let total_mb = total_memory_bytes / (1024 * 1024);
        let mem_cap = (total_mb.saturating_sub(2048) / 450) as u32;
        let cpu_cap = (host_logical_threads.max(1) * 2) as u32;
        mem_cap.min(cpu_cap).max(1)
    }
}

// === NAMESPACE 4: OPTIMIZATION & RENDER FLAGS ===
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct OptimizationSettings {
    /// Safe antidetect flag: mute audio output (--mute-audio)
    pub mute_audio: bool,
    /// Safe antidetect flag on Linux/Docker: use /tmp instead of 64MB /dev/shm
    pub disable_dev_shm_usage: bool,
    /// Optional per-profile disk cache cap in MB (0 = Chromium default)
    pub disk_cache_size_mb: u32,
    /// Scraping/headless flag (alters fingerprint): disable image loading
    pub block_images: bool,
    /// Headless/scraping flag (alters Canvas/WebGL fingerprint): disable GPU compositing
    pub disable_gpu: bool,
}

impl Default for OptimizationSettings {
    fn default() -> Self {
        Self {
            mute_audio: false,
            disable_dev_shm_usage: true,
            disk_cache_size_mb: 0,
            block_images: false,
            disable_gpu: false,
        }
    }
}

// === NAMESPACE 5: NETWORK & LEAK PROTECTION ===
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct NetworkSettings {
    /// Never fall back to direct egress if profile proxy fails probe or bind
    pub proxy_fail_closed: bool,
    /// Pre-launch proxy probe timeout in seconds (2..=60)
    pub proxy_probe_timeout_secs: u32,
    /// Default WebRTC policy: "proxy_shielded" | "disabled" | "default"
    pub webrtc_mode: String,
    /// Optional proxy bypass hosts merged cleanly while preserving loopback exemptions
    pub bypass_list: Option<String>,
}

impl Default for NetworkSettings {
    fn default() -> Self {
        Self {
            proxy_fail_closed: true,
            proxy_probe_timeout_secs: 10,
            webrtc_mode: "proxy_shielded".to_string(),
            bypass_list: None,
        }
    }
}

// === NAMESPACE 6: LIFECYCLE & CACHE HYGIENE ===
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct LifecycleSettings {
    /// Max seconds waiting for Chromium CDP endpoint readiness (10..=120)
    pub launch_timeout_secs: u32,
    /// Wait seconds on graceful close so cookies flush before killing tree (1..=30)
    pub graceful_shutdown_timeout_secs: u32,
    /// Auto-stop idle sessions after N seconds with no CDP/job activity (0 = disabled)
    pub idle_session_timeout_secs: u32,
    /// Purge volatile Cache/Code Cache/GPUCache on graceful stop (preserves cookies)
    pub auto_clear_cache_on_stop: bool,
}

impl Default for LifecycleSettings {
    fn default() -> Self {
        Self {
            launch_timeout_secs: 30,
            graceful_shutdown_timeout_secs: 5,
            idle_session_timeout_secs: 0,
            auto_clear_cache_on_stop: true,
        }
    }
}

/// Normalizes and validates a global or per-launch browser start URL.
/// Bare domains like `google.com` default to `https://google.com`, while flags and unsafe schemes fail.
pub fn normalize_engine_start_url(raw: Option<&str>) -> Result<Option<String>, String> {
    let Some(trimmed) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    if trimmed.starts_with('-') {
        return Err(format!(
            "Invalid startup URL '{}': cannot start with '-'",
            trimmed
        ));
    }
    if trimmed.chars().any(char::is_whitespace) {
        return Err(format!(
            "Invalid startup URL '{}': cannot contain whitespace",
            trimmed
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    if let Some(rest) = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .or_else(|| lower.strip_prefix("about:"))
    {
        if rest.is_empty() {
            return Err(format!("Invalid startup URL '{}': empty target", trimmed));
        }
        return Ok(Some(trimmed.to_string()));
    }
    if lower.contains("://") || lower.contains(':') && !lower.starts_with("localhost:") {
        return Err(format!(
            "Invalid startup URL '{}': expected http://, https://, or about: scheme",
            trimmed
        ));
    }
    Ok(Some(format!("https://{trimmed}")))
}

impl BrowsersSettings {
    /// Resolves default browser profile ID for `workspace_id`.
    pub fn get_default_profile_for(&self, workspace_id: &str) -> Option<&str> {
        self.workspace_defaults
            .get(workspace_id)
            .map(String::as_str)
    }

    /// Sets or clears default browser profile ID for `workspace_id`.
    pub fn set_default_profile_for(&mut self, workspace_id: &str, profile_id: Option<String>) {
        let tid = workspace_id.trim();
        if tid.is_empty() {
            return;
        }
        match profile_id {
            Some(ref id) => {
                self.workspace_defaults.insert(tid.to_string(), id.clone());
            }
            None => {
                self.workspace_defaults.remove(tid);
            }
        }
    }

    /// Validates invariants, locks antidetect engine type, and normalizes bounded inputs.
    pub fn normalize_and_validate(&mut self) -> Result<(), String> {
        let et = self.engine.engine_type.trim().to_ascii_lowercase();
        if !et.is_empty() && et != "chromium" {
            return Err("engine.type is locked to \"chromium\" (Antidetect Engine)".to_string());
        }
        self.engine.engine_type = "chromium".to_string();
        self.engine.runtime_version = self
            .engine
            .runtime_version
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        self.engine.user_agent = self
            .engine
            .user_agent
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        self.engine.start_url = normalize_engine_start_url(self.engine.start_url.as_deref())?;

        if self.resources.max_cpu_percent > 100 {
            return Err("resources.maxCpuPercent must be between 0 and 100".to_string());
        }
        self.resources.launch_stagger_ms = self.resources.launch_stagger_ms.min(10_000);

        self.grid.normalize_and_validate()?;

        self.network.proxy_probe_timeout_secs = self.network.proxy_probe_timeout_secs.clamp(2, 60);
        match self.network.webrtc_mode.trim() {
            "proxy_shielded" | "disabled" | "default" => {
                self.network.webrtc_mode = self.network.webrtc_mode.trim().to_string();
            }
            _ => {
                return Err(
                    "network.webrtcMode must be one of proxy_shielded, disabled, default"
                        .to_string(),
                );
            }
        }
        self.network.bypass_list = self
            .network
            .bypass_list
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);

        self.lifecycle.launch_timeout_secs = self.lifecycle.launch_timeout_secs.clamp(10, 120);
        self.lifecycle.graceful_shutdown_timeout_secs =
            self.lifecycle.graceful_shutdown_timeout_secs.clamp(1, 30);

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resource_effective_calculations_and_clamping() {
        let auto = ResourceSettings::default();
        assert_eq!(auto.effective_cpu_threads(2), 1);
        assert_eq!(auto.effective_cpu_threads(8), 4);
        assert_eq!(auto.effective_cpu_threads(32), 4);
        assert_eq!(auto.effective_max_sessions(8, 8 * 1024 * 1024 * 1024), 13);
        assert_eq!(auto.effective_max_sessions(2, 2 * 1024 * 1024 * 1024), 1);

        let manual = ResourceSettings {
            cpu_threads: 99,
            max_concurrent_sessions: 3,
            ..Default::default()
        };
        assert_eq!(manual.effective_cpu_threads(12), 12);
        assert_eq!(
            manual.effective_max_sessions(12, 32 * 1024 * 1024 * 1024),
            3
        );
    }

    #[test]
    fn test_validate_locks_engine_type_and_rejects_bad_limits() {
        let mut s = BrowsersSettings::default();
        s.engine.engine_type = "edge".to_string();
        assert!(s.normalize_and_validate().is_err());

        s.engine.engine_type = "chromium".to_string();
        s.resources.max_cpu_percent = 105;
        assert!(s.normalize_and_validate().is_err());

        s.resources.max_cpu_percent = 85;
        s.network.webrtc_mode = "invalid".to_string();
        assert!(s.normalize_and_validate().is_err());

        s.network.webrtc_mode = "disabled".to_string();
        s.lifecycle.launch_timeout_secs = 2;
        s.engine.start_url = Some("google.com".to_string());
        assert!(s.normalize_and_validate().is_ok());
        assert_eq!(s.lifecycle.launch_timeout_secs, 10);
        assert_eq!(s.engine.start_url.as_deref(), Some("https://google.com"));

        s.engine.start_url = Some("javascript:alert(1)".to_string());
        assert!(s.normalize_and_validate().is_err());
    }

    #[test]
    fn test_grid_normalize_and_validate_enforces_matrix_and_scale_bounds() {
        let mut s = BrowsersSettings::default();
        s.grid.matrix.columns = 0;
        assert!(s.normalize_and_validate().is_err());

        s.grid.matrix.columns = 3;
        s.grid.matrix.rows = 13;
        assert!(s.normalize_and_validate().is_err());

        s.grid.matrix.rows = 3;
        s.grid.behavior.scale_factor = 0.0;
        assert!(s.normalize_and_validate().is_err());

        s.grid.behavior.scale_factor = f64::NAN;
        assert!(s.normalize_and_validate().is_err());

        s.grid.behavior.scale_factor = 1.25;
        s.grid.display.margin = 120;
        s.grid.mode = "FIXED".to_string();
        assert!(s.normalize_and_validate().is_ok());
        assert_eq!(s.grid.mode, "fixed");
        assert_eq!(s.grid.display.margin, 64);
    }
}
