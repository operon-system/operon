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

// === NAMESPACE 3: GRID SYSTEM ===
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct GridSettings {
    pub enabled: bool,
    /// Layout mode: "auto" (fit live window count) or "fixed" (use matrix columns x rows)
    pub mode: String,
    pub matrix: GridMatrix,
    pub display: DisplaySettings,
    pub behavior: GridBehavior,
}

impl Default for GridSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            mode: "auto".to_string(),
            matrix: GridMatrix::default(),
            display: DisplaySettings::default(),
            behavior: GridBehavior::default(),
        }
    }
}

impl GridSettings {
    /// Normalizes mode/margin and validates matrix bounds & scale factor for both settings PATCH and tile endpoints.
    pub fn normalize_and_validate(&mut self) -> Result<(), String> {
        let grid_mode = self.mode.trim().to_ascii_lowercase();
        if !grid_mode.is_empty() && grid_mode != "auto" && grid_mode != "fixed" {
            return Err("grid.mode must be \"auto\" or \"fixed\"".to_string());
        }
        self.mode = if grid_mode == "fixed" {
            "fixed".to_string()
        } else {
            "auto".to_string()
        };
        if !(1..=12).contains(&self.matrix.columns) {
            return Err("grid.matrix.columns must be between 1 and 12".to_string());
        }
        if !(1..=12).contains(&self.matrix.rows) {
            return Err("grid.matrix.rows must be between 1 and 12".to_string());
        }
        self.display.margin = self.display.margin.min(64);
        if !self.behavior.scale_factor.is_finite()
            || !(0.25..=3.0).contains(&self.behavior.scale_factor)
        {
            return Err("grid.behavior.scaleFactor must be between 0.25 and 3.0".to_string());
        }
        Ok(())
    }

    /// Computes effective `(columns, rows)` for `active_count` sessions based on `grid.mode`.
    pub fn calculate_grid_dimensions(&self, active_count: usize) -> (u32, u32) {
        if self.mode.eq_ignore_ascii_case("fixed") {
            return (self.matrix.columns.max(1), self.matrix.rows.max(1));
        }
        let n = active_count.max(1);
        match n {
            1 => (1, 1),
            2 => (2, 1),
            3 | 4 => (2, 2),
            5 | 6 => (3, 2),
            7..=9 => (3, 3),
            _ => {
                let cols = (n as f64).sqrt().ceil() as u32;
                let rows = ((n as f64) / f64::from(cols.max(1))).ceil() as u32;
                (cols.max(1), rows.max(1))
            }
        }
    }

    /// Computes `(left, top, width, height)` for `slot_index` across fixed matrix dimensions
    /// without stacking overflow slots squarely at `(0, 0)` (applies controlled cascade offsets).
    pub fn calculate_slot_bounds(&self, slot_index: u32) -> (i32, i32, u32, u32) {
        let cols = self.matrix.columns.max(1);
        let rows = self.matrix.rows.max(1);
        self.bounds_in_grid(slot_index, cols, rows)
    }

    /// Computes `(left, top, width, height)` for `slot_index` considering `active_count` sessions.
    pub fn calculate_slot_bounds_for_count(
        &self,
        slot_index: u32,
        active_count: usize,
    ) -> (i32, i32, u32, u32) {
        let (cols, rows) = self.calculate_grid_dimensions(active_count);
        self.bounds_in_grid(slot_index, cols, rows)
    }

    fn bounds_in_grid(&self, slot_index: u32, cols: u32, rows: u32) -> (i32, i32, u32, u32) {
        let total_slots = (cols * rows).max(1);
        let layer = slot_index / total_slots;
        let in_page_index = slot_index % total_slots;

        let col = in_page_index % cols;
        let row = in_page_index / cols;

        let margin = self.display.margin;
        let total_margin_x = margin * (cols + 1);
        let total_margin_y = margin * (rows + 1);

        let available_w = self.display.screen_width.saturating_sub(total_margin_x);
        let available_h = self.display.screen_height.saturating_sub(total_margin_y);

        let (slot_w, slot_h, base_x, base_y) =
            if margin == 0 && available_w >= cols * 200 && available_h >= rows * 150 {
                let x0 = (col * available_w) / cols;
                let x1 = ((col + 1) * available_w) / cols;
                let y0 = (row * available_h) / rows;
                let y1 = ((row + 1) * available_h) / rows;
                (
                    x1 - x0,
                    y1 - y0,
                    self.display.offset_x + x0 as i32,
                    self.display.offset_y + y0 as i32,
                )
            } else {
                let raw_w = available_w / cols;
                let raw_h = available_h / rows;
                let slot_w = if available_w > 0 && available_w < cols * 200 {
                    raw_w.max(1)
                } else {
                    raw_w.max(200)
                };
                let slot_h = if available_h > 0 && available_h < rows * 150 {
                    raw_h.max(1)
                } else {
                    raw_h.max(150)
                };
                (
                    slot_w,
                    slot_h,
                    self.display.offset_x + (margin + col * (slot_w + margin)) as i32,
                    self.display.offset_y + (margin + row * (slot_h + margin)) as i32,
                )
            };

        // Cascade overflowing windows (+32px) while clamping strictly inside the region boundary.
        let cascade_offset = (layer as i32).saturating_mul(32);
        let region_right =
            self.display.offset_x + self.display.screen_width.saturating_sub(margin) as i32;
        let region_bottom =
            self.display.offset_y + self.display.screen_height.saturating_sub(margin) as i32;
        let max_cascade_x = region_right
            .saturating_sub(base_x.saturating_add(slot_w as i32))
            .max(0);
        let max_cascade_y = region_bottom
            .saturating_sub(base_y.saturating_add(slot_h as i32))
            .max(0);

        let pos_x = base_x + cascade_offset.min(max_cascade_x);
        let pos_y = base_y + cascade_offset.min(max_cascade_y);

        (pos_x, pos_y, slot_w, slot_h)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct GridMatrix {
    pub columns: u32,
    pub rows: u32,
}

impl Default for GridMatrix {
    fn default() -> Self {
        Self {
            columns: 3,
            rows: 2,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct DisplaySettings {
    pub screen_width: u32,
    pub screen_height: u32,
    pub offset_x: i32,
    pub offset_y: i32,
    pub margin: u32,
    pub monitor_index: u32,
}

impl Default for DisplaySettings {
    fn default() -> Self {
        Self {
            screen_width: 1920,
            screen_height: 1080,
            offset_x: 0,
            offset_y: 0,
            margin: 0,
            monitor_index: 0,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct GridBehavior {
    pub auto_recycle_slots: bool,
    pub enforce_cdp_bounds: bool,
    pub scale_factor: f64,
}

impl Default for GridBehavior {
    fn default() -> Self {
        Self {
            auto_recycle_slots: true,
            enforce_cdp_bounds: true,
            scale_factor: 1.0,
        }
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

// === PARTIAL UPDATE REQUEST DTOs (For PATCH) ===
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateBrowsersSettingsRequest {
    pub engine: Option<UpdateEngineSettingsRequest>,
    pub resources: Option<UpdateResourceSettingsRequest>,
    pub grid: Option<UpdateGridSettingsRequest>,
    pub optimization: Option<UpdateOptimizationSettingsRequest>,
    pub network: Option<UpdateNetworkSettingsRequest>,
    pub lifecycle: Option<UpdateLifecycleSettingsRequest>,
    pub workspace_defaults: Option<HashMap<String, String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateEngineSettingsRequest {
    #[serde(rename = "type")]
    pub engine_type: Option<String>,
    pub runtime_version: Option<Option<String>>,
    pub headless: Option<bool>,
    pub start_url: Option<Option<String>>,
    pub user_agent: Option<Option<String>>,
    pub extra_flags: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateResourceSettingsRequest {
    pub cpu_threads: Option<u32>,
    pub max_concurrent_sessions: Option<u32>,
    pub min_free_memory_mb: Option<u32>,
    pub max_cpu_percent: Option<u8>,
    pub launch_stagger_ms: Option<u32>,
    pub js_heap_limit_mb: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateGridSettingsRequest {
    pub enabled: Option<bool>,
    pub mode: Option<String>,
    pub matrix: Option<UpdateGridMatrixRequest>,
    pub display: Option<UpdateDisplaySettingsRequest>,
    pub behavior: Option<UpdateGridBehaviorRequest>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateGridMatrixRequest {
    pub columns: Option<u32>,
    pub rows: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDisplaySettingsRequest {
    pub screen_width: Option<u32>,
    pub screen_height: Option<u32>,
    pub offset_x: Option<i32>,
    pub offset_y: Option<i32>,
    pub margin: Option<u32>,
    pub monitor_index: Option<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateGridBehaviorRequest {
    pub auto_recycle_slots: Option<bool>,
    pub enforce_cdp_bounds: Option<bool>,
    pub scale_factor: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateOptimizationSettingsRequest {
    pub mute_audio: Option<bool>,
    pub disable_dev_shm_usage: Option<bool>,
    pub disk_cache_size_mb: Option<u32>,
    pub block_images: Option<bool>,
    pub disable_gpu: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateNetworkSettingsRequest {
    pub proxy_fail_closed: Option<bool>,
    pub proxy_probe_timeout_secs: Option<u32>,
    pub webrtc_mode: Option<String>,
    pub bypass_list: Option<Option<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct UpdateLifecycleSettingsRequest {
    pub launch_timeout_secs: Option<u32>,
    pub graceful_shutdown_timeout_secs: Option<u32>,
    pub idle_session_timeout_secs: Option<u32>,
    pub auto_clear_cache_on_stop: Option<bool>,
}

impl BrowsersSettings {
    pub fn apply_patch(&mut self, patch: UpdateBrowsersSettingsRequest) {
        if let Some(e) = patch.engine {
            if let Some(t) = e.engine_type {
                self.engine.engine_type = t;
            }
            if let Some(rv) = e.runtime_version {
                self.engine.runtime_version = rv;
            }
            if let Some(hl) = e.headless {
                self.engine.headless = hl;
            }
            if let Some(su) = e.start_url {
                self.engine.start_url = su;
            }
            if let Some(ua) = e.user_agent {
                self.engine.user_agent = ua;
            }
            if let Some(flags) = e.extra_flags {
                self.engine.extra_flags = flags;
            }
        }

        if let Some(r) = patch.resources {
            if let Some(v) = r.cpu_threads {
                self.resources.cpu_threads = v;
            }
            if let Some(v) = r.max_concurrent_sessions {
                self.resources.max_concurrent_sessions = v;
            }
            if let Some(v) = r.min_free_memory_mb {
                self.resources.min_free_memory_mb = v;
            }
            if let Some(v) = r.max_cpu_percent {
                self.resources.max_cpu_percent = v;
            }
            if let Some(v) = r.launch_stagger_ms {
                self.resources.launch_stagger_ms = v;
            }
            if let Some(v) = r.js_heap_limit_mb {
                self.resources.js_heap_limit_mb = v;
            }
        }

        if let Some(grid_patch) = patch.grid {
            if let Some(val) = grid_patch.enabled {
                self.grid.enabled = val;
            }
            if let Some(m) = grid_patch.mode {
                self.grid.mode = m;
            }
            if let Some(m) = grid_patch.matrix {
                if let Some(cols) = m.columns {
                    self.grid.matrix.columns = cols;
                }
                if let Some(rows) = m.rows {
                    self.grid.matrix.rows = rows;
                }
            }
            if let Some(d) = grid_patch.display {
                if let Some(w) = d.screen_width {
                    self.grid.display.screen_width = w;
                }
                if let Some(h) = d.screen_height {
                    self.grid.display.screen_height = h;
                }
                if let Some(ox) = d.offset_x {
                    self.grid.display.offset_x = ox;
                }
                if let Some(oy) = d.offset_y {
                    self.grid.display.offset_y = oy;
                }
                if let Some(m) = d.margin {
                    self.grid.display.margin = m;
                }
                if let Some(idx) = d.monitor_index {
                    self.grid.display.monitor_index = idx;
                }
            }
            if let Some(b) = grid_patch.behavior {
                if let Some(val) = b.auto_recycle_slots {
                    self.grid.behavior.auto_recycle_slots = val;
                }
                if let Some(val) = b.enforce_cdp_bounds {
                    self.grid.behavior.enforce_cdp_bounds = val;
                }
                if let Some(val) = b.scale_factor {
                    self.grid.behavior.scale_factor = val;
                }
            }
        }

        if let Some(opt) = patch.optimization {
            if let Some(v) = opt.mute_audio {
                self.optimization.mute_audio = v;
            }
            if let Some(v) = opt.disable_dev_shm_usage {
                self.optimization.disable_dev_shm_usage = v;
            }
            if let Some(v) = opt.disk_cache_size_mb {
                self.optimization.disk_cache_size_mb = v;
            }
            if let Some(v) = opt.block_images {
                self.optimization.block_images = v;
            }
            if let Some(v) = opt.disable_gpu {
                self.optimization.disable_gpu = v;
            }
        }

        if let Some(net) = patch.network {
            if let Some(v) = net.proxy_fail_closed {
                self.network.proxy_fail_closed = v;
            }
            if let Some(v) = net.proxy_probe_timeout_secs {
                self.network.proxy_probe_timeout_secs = v;
            }
            if let Some(v) = net.webrtc_mode {
                self.network.webrtc_mode = v;
            }
            if let Some(v) = net.bypass_list {
                self.network.bypass_list = v;
            }
        }

        if let Some(lc) = patch.lifecycle {
            if let Some(v) = lc.launch_timeout_secs {
                self.lifecycle.launch_timeout_secs = v;
            }
            if let Some(v) = lc.graceful_shutdown_timeout_secs {
                self.lifecycle.graceful_shutdown_timeout_secs = v;
            }
            if let Some(v) = lc.idle_session_timeout_secs {
                self.lifecycle.idle_session_timeout_secs = v;
            }
            if let Some(v) = lc.auto_clear_cache_on_stop {
                self.lifecycle.auto_clear_cache_on_stop = v;
            }
        }

        if let Some(wd) = patch.workspace_defaults {
            self.workspace_defaults.extend(wd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_calculate_slot_bounds() {
        let grid = GridSettings {
            enabled: true,
            mode: "fixed".to_string(),
            matrix: GridMatrix {
                columns: 3,
                rows: 2,
            },
            display: DisplaySettings {
                screen_width: 1920,
                screen_height: 1080,
                offset_x: 0,
                offset_y: 0,
                margin: 8,
                monitor_index: 0,
            },
            behavior: GridBehavior {
                auto_recycle_slots: true,
                enforce_cdp_bounds: true,
                scale_factor: 1.0,
            },
        };

        let (x0, y0, w0, h0) = grid.calculate_slot_bounds(0);
        assert_eq!(x0, 8);
        assert_eq!(y0, 8);
        assert_eq!(w0, 629);
        assert_eq!(h0, 528);

        let (x1, y1, w1, h1) = grid.calculate_slot_bounds(1);
        assert_eq!(x1, 8 + 629 + 8);
        assert_eq!(y1, 8);
        assert_eq!(w1, 629);
        assert_eq!(h1, 528);

        let (x3, y3, w3, h3) = grid.calculate_slot_bounds(3);
        assert_eq!(x3, 8);
        assert_eq!(y3, 8 + 528 + 8);
        assert_eq!(w3, 629);
        assert_eq!(h3, 528);

        // Overflow slots cascade +32px instead of stacking identically onto slot 0
        let (x6, y6, _, _) = grid.calculate_slot_bounds(6);
        assert_eq!(x6, x0 + 32);
        assert_eq!(y6, y0 + 32);
    }

    #[test]
    fn test_auto_fit_grid_dimensions_scale_with_window_count() {
        let grid = GridSettings::default();
        assert_eq!(grid.calculate_grid_dimensions(1), (1, 1));
        assert_eq!(grid.calculate_grid_dimensions(2), (2, 1));
        assert_eq!(grid.calculate_grid_dimensions(4), (2, 2));
        assert_eq!(grid.calculate_grid_dimensions(6), (3, 2));
        assert_eq!(grid.calculate_grid_dimensions(8), (3, 3));
    }

    #[test]
    fn test_calculate_slot_bounds_zero_dimensions_no_panic() {
        let grid = GridSettings {
            enabled: true,
            mode: "fixed".to_string(),
            matrix: GridMatrix {
                columns: 0,
                rows: 0,
            },
            display: DisplaySettings {
                screen_width: 0,
                screen_height: 0,
                offset_x: -10,
                offset_y: -20,
                margin: 50,
                monitor_index: 0,
            },
            behavior: GridBehavior {
                auto_recycle_slots: true,
                enforce_cdp_bounds: true,
                scale_factor: 1.0,
            },
        };

        let (x, y, w, h) = grid.calculate_slot_bounds(999);
        assert!(w >= 200);
        assert!(h >= 150);
        assert_eq!(x, -10 + 50);
        assert_eq!(y, -20 + 50);
    }

    #[test]
    fn test_calculate_slot_bounds_overflow_cascades_deterministically() {
        let grid = GridSettings {
            enabled: true,
            mode: "fixed".to_string(),
            matrix: GridMatrix {
                columns: 2,
                rows: 2,
            },
            display: DisplaySettings::default(),
            behavior: GridBehavior {
                auto_recycle_slots: false,
                enforce_cdp_bounds: true,
                scale_factor: 1.0,
            },
        };

        let (x0, y0, w0, h0) = grid.calculate_slot_bounds(0);
        let (x4, y4, w4, h4) = grid.calculate_slot_bounds(4);
        assert_eq!(w0, w4);
        assert_eq!(h0, h4);
        assert!(x4 > x0);
        assert!(y4 > y0);
    }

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
    fn test_bounds_in_grid_never_overflows_compact_region() {
        let mut grid = GridSettings {
            mode: "fixed".to_string(),
            matrix: GridMatrix {
                columns: 4,
                rows: 3,
            },
            ..Default::default()
        };
        grid.display.offset_x = 100;
        grid.display.offset_y = 50;
        grid.display.screen_width = 600;
        grid.display.screen_height = 360;
        grid.display.margin = 10;

        for slot in 0..12 {
            let (x, y, w, h) = grid.calculate_slot_bounds(slot);
            assert!(x >= 100, "slot {slot} x={x} out of left bound");
            assert!(y >= 50, "slot {slot} y={y} out of top bound");
            assert!(
                x + w as i32 <= 700,
                "slot {slot} right={} exceeded 700",
                x + w as i32
            );
            assert!(
                y + h as i32 <= 410,
                "slot {slot} bottom={} exceeded 410",
                y + h as i32
            );
        }
    }

    #[test]
    fn test_bounds_in_grid_zero_margin_distributes_remainder_pixels() {
        let mut grid = GridSettings {
            mode: "fixed".to_string(),
            matrix: GridMatrix {
                columns: 3,
                rows: 3,
            },
            ..Default::default()
        };
        grid.display.screen_width = 1366;
        grid.display.screen_height = 769;
        grid.display.margin = 0;

        let widths: Vec<u32> = (0..3)
            .map(|col| grid.calculate_slot_bounds(col).2)
            .collect();
        assert_eq!(widths.iter().sum::<u32>(), 1366);
        assert_eq!(grid.calculate_slot_bounds(2).0 + widths[2] as i32, 1366);

        let heights: Vec<u32> = (0..3)
            .map(|row| grid.calculate_slot_bounds(row * 3).3)
            .collect();
        assert_eq!(heights.iter().sum::<u32>(), 769);
        assert_eq!(grid.calculate_slot_bounds(6).1 + heights[2] as i32, 769);
    }

    #[test]
    fn test_overflow_layers_never_exit_region_bounds() {
        let mut grid = GridSettings {
            mode: "fixed".to_string(),
            matrix: GridMatrix {
                columns: 2,
                rows: 2,
            },
            ..Default::default()
        };
        grid.display.offset_x = 1920;
        grid.display.offset_y = 0;
        grid.display.screen_width = 1920;
        grid.display.screen_height = 1032;
        grid.display.margin = 0;

        for slot in 0..16 {
            let (x, y, w, h) = grid.calculate_slot_bounds(slot);
            assert!(x >= 1920, "slot {slot} x={x} < 1920");
            assert!(y >= 0, "slot {slot} y={y} < 0");
            assert!(
                x + w as i32 <= 3840,
                "slot {slot} right={} exceeded 3840",
                x + w as i32
            );
            assert!(
                y + h as i32 <= 1032,
                "slot {slot} bottom={} exceeded 1032",
                y + h as i32
            );
        }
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
