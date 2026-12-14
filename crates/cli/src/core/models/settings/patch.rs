use super::BrowsersSettings;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use utoipa::ToSchema;

macro_rules! apply_opt_fields {
    ($dst:expr, $src:expr, $($field:ident),+ $(,)?) => {
        $(
            if let Some(v) = $src.$field {
                $dst.$field = v;
            }
        )+
    };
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
            apply_opt_fields!(
                self.engine,
                e,
                engine_type,
                runtime_version,
                headless,
                start_url,
                user_agent,
                extra_flags
            );
        }

        if let Some(r) = patch.resources {
            apply_opt_fields!(
                self.resources,
                r,
                cpu_threads,
                max_concurrent_sessions,
                min_free_memory_mb,
                max_cpu_percent,
                launch_stagger_ms,
                js_heap_limit_mb
            );
        }

        if let Some(grid_patch) = patch.grid {
            apply_opt_fields!(self.grid, grid_patch, enabled, mode);
            if let Some(m) = grid_patch.matrix {
                apply_opt_fields!(self.grid.matrix, m, columns, rows);
            }
            if let Some(d) = grid_patch.display {
                apply_opt_fields!(
                    self.grid.display,
                    d,
                    screen_width,
                    screen_height,
                    offset_x,
                    offset_y,
                    margin,
                    monitor_index
                );
            }
            if let Some(b) = grid_patch.behavior {
                apply_opt_fields!(
                    self.grid.behavior,
                    b,
                    auto_recycle_slots,
                    enforce_cdp_bounds,
                    scale_factor
                );
            }
        }

        if let Some(opt) = patch.optimization {
            apply_opt_fields!(
                self.optimization,
                opt,
                mute_audio,
                disable_dev_shm_usage,
                disk_cache_size_mb,
                block_images,
                disable_gpu
            );
        }

        if let Some(net) = patch.network {
            apply_opt_fields!(
                self.network,
                net,
                proxy_fail_closed,
                proxy_probe_timeout_secs,
                webrtc_mode,
                bypass_list
            );
        }

        if let Some(lc) = patch.lifecycle {
            apply_opt_fields!(
                self.lifecycle,
                lc,
                launch_timeout_secs,
                graceful_shutdown_timeout_secs,
                idle_session_timeout_secs,
                auto_clear_cache_on_stop
            );
        }

        if let Some(wd) = patch.workspace_defaults {
            self.workspace_defaults.extend(wd);
        }
    }
}
