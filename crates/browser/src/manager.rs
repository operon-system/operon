use anyhow::Result;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use sysinfo::System;
use tokio::sync::RwLock;

use crate::launcher::{BrowserLauncher, BrowserLauncherOptions};
use crate::proxy_forwarder::{ProxyEndpoint, ProxyForwarder, browser_forwarders};

pub fn epoch_now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Debug, Clone)]
pub struct BrowserSession {
    pub pid: u32,
    pub debugging_port: u16,
    pub ws_url: String,
    pub user_data_dir: String,
    pub proxy_forward_port: Option<u16>,
    pub window_scale_factor: Option<f64>,
    pub last_activity_secs: u64,
}

/// Extracts the effective `--force-device-scale-factor` value from launch CLI args.
pub fn extract_forced_device_scale_factor(args: &[String]) -> Option<f64> {
    args.iter().rev().find_map(|arg| {
        let raw = arg.strip_prefix("--force-device-scale-factor=")?;
        let parsed = raw.trim().parse::<f64>().ok()?;
        (parsed.is_finite() && parsed > 0.1).then_some(parsed)
    })
}

pub async fn touch_session_activity(browser_id: &str) {
    let mut sessions = browser_sessions().write().await;
    if let Some(sess) = sessions.get_mut(browser_id) {
        sess.last_activity_secs = epoch_now_secs();
    }
}

pub fn browser_registry() -> &'static Arc<RwLock<std::collections::HashMap<String, u32>>> {
    static REGISTRY: OnceLock<Arc<RwLock<std::collections::HashMap<String, u32>>>> =
        OnceLock::new();
    REGISTRY.get_or_init(|| Arc::new(RwLock::new(HashMap::new())))
}

pub fn browser_sessions() -> &'static Arc<RwLock<std::collections::HashMap<String, BrowserSession>>>
{
    static SESSIONS: OnceLock<Arc<RwLock<std::collections::HashMap<String, BrowserSession>>>> =
        OnceLock::new();
    SESSIONS.get_or_init(|| Arc::new(RwLock::new(HashMap::new())))
}

pub fn browser_launchers()
-> &'static Arc<RwLock<std::collections::HashMap<String, BrowserLauncher>>> {
    static LAUNCHERS: OnceLock<Arc<RwLock<std::collections::HashMap<String, BrowserLauncher>>>> =
        OnceLock::new();
    LAUNCHERS.get_or_init(|| Arc::new(RwLock::new(HashMap::new())))
}

/// Reaps any tracked browser launchers whose OS process has exited (e.g. closed by user)
/// and returns the IDs that were still marked active in the registry/sessions.
pub async fn reap_exited_browsers() -> Vec<String> {
    let mut candidates = Vec::new();
    {
        let mut launchers = browser_launchers().write().await;
        launchers.retain(|id, launcher| {
            if launcher.has_exited() {
                candidates.push(id.clone());
                false
            } else {
                true
            }
        });
    }
    if candidates.is_empty() {
        return candidates;
    }
    let mut reaped = Vec::new();
    let mut registry = browser_registry().write().await;
    let mut sessions = browser_sessions().write().await;
    for id in candidates {
        let was_tracked = registry.remove(&id).is_some() | sessions.remove(&id).is_some();
        if let Some(fwd) = browser_forwarders().write().await.remove(&id) {
            fwd.shutdown();
        }
        if was_tracked {
            reaped.push(id);
        }
    }
    reaped
}

#[derive(Debug, Clone)]
pub struct BrowserManagerOptions {
    pub default_browser: String,
    pub runtime_version: Option<String>,
    pub browser_id: String,
    pub headless: bool,
    pub extension_paths: Vec<String>,
    pub custom_args: Vec<String>,
    pub user_data_dir: Option<String>,
    pub launch_timeout_secs: u64,
    pub graceful_shutdown_timeout_ms: u64,
    pub window_bounds: Option<(i32, i32, u32, u32)>,
}

impl Default for BrowserManagerOptions {
    fn default() -> Self {
        Self {
            default_browser: "chromium".to_string(),
            runtime_version: None,
            browser_id: String::new(),
            headless: false,
            extension_paths: Vec::new(),
            custom_args: Vec::new(),
            user_data_dir: None,
            launch_timeout_secs: 30,
            graceful_shutdown_timeout_ms: 5000,
            window_bounds: None,
        }
    }
}

pub struct BrowserManager {
    options: BrowserManagerOptions,
    resolved_user_data_dir: Option<String>,
    is_ephemeral: bool,
    pid: Option<u32>,
}

impl BrowserManager {
    pub fn new(options: BrowserManagerOptions) -> Self {
        Self {
            options,
            resolved_user_data_dir: None,
            is_ephemeral: false,
            pid: None,
        }
    }

    pub async fn launch(&mut self) -> Result<String> {
        let executable_path = crate::resolver::resolve_runtime_executable_path(
            self.options.runtime_version.as_deref(),
        )
        .await?;

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let debugging_port = listener.local_addr()?.port();
        drop(listener); // Free the port

        let (user_data_dir, is_ephemeral) = match self.options.user_data_dir.clone() {
            Some(dir) => (dir, false),
            None => (
                get_temp_dir()
                    .join(format!(
                        "operon_browser_{}_{}",
                        self.options.browser_id,
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .unwrap_or_default()
                            .as_millis()
                    ))
                    .to_string_lossy()
                    .to_string(),
                true,
            ),
        };
        self.resolved_user_data_dir = Some(user_data_dir.clone());
        self.is_ephemeral = is_ephemeral;

        let mut custom_args = self.options.custom_args.clone();
        custom_args.push("--enable-logging".to_string());
        custom_args.push("--v=1".to_string());

        if self.options.headless && !custom_args.contains(&"--headless=new".to_string()) {
            custom_args.push("--headless=new".to_string());
        }

        // --- USER EXTENSION RESOLUTION ---
        let mut final_ext_paths = vec![];
        for ext_path_str in &self.options.extension_paths {
            let mut cleaned = ext_path_str.clone();
            if cleaned.starts_with(r"\\?\") {
                cleaned = cleaned[4..].to_string();
            }
            let original_ext_path = std::path::Path::new(&cleaned);
            if original_ext_path.exists() && original_ext_path.is_dir() {
                final_ext_paths.push(cleaned);
            } else {
                tracing::warn!(
                    "[BrowserManager] Extension path '{}' does not exist on disk. Omitted from launch flags.",
                    cleaned
                );
            }
        }

        // Replace authenticated --proxy-server= with session-scoped local forwarder
        let mut active_forwarder: Option<std::sync::Arc<ProxyForwarder>> = None;
        let mut proxy_forward_port: Option<u16> = None;
        for arg in &mut custom_args {
            if let Some(raw_proxy) = arg.strip_prefix("--proxy-server=")
                && let Ok(ep) = ProxyEndpoint::parse(raw_proxy)
                && ep.has_credentials()
            {
                let fwd = std::sync::Arc::new(ProxyForwarder::start(raw_proxy).await?);
                let local_url = fwd.local_proxy_url();
                proxy_forward_port = Some(fwd.local_port());
                *arg = format!("--proxy-server={}", local_url);
                active_forwarder = Some(fwd);
                break;
            }
        }

        let window_scale_factor = extract_forced_device_scale_factor(&self.options.custom_args);

        let mut launcher = BrowserLauncher::new(BrowserLauncherOptions {
            executable_path,
            user_data_dir: user_data_dir.clone(),
            debugging_port,
            extension_paths: final_ext_paths,
            custom_args,
            launch_timeout_secs: self.options.launch_timeout_secs,
            graceful_shutdown_timeout_ms: self.options.graceful_shutdown_timeout_ms,
        });

        let ws_url = launcher.launch().await?;
        let pid_opt = launcher.get_pid();
        self.pid = pid_opt;

        if let Some(fwd) = active_forwarder {
            let mut forwarders = browser_forwarders().write().await;
            if let Some(old_fwd) = forwarders.remove(&self.options.browser_id) {
                old_fwd.shutdown();
            }
            forwarders.insert(self.options.browser_id.clone(), fwd);
        }

        if let Some(pid) = pid_opt {
            let mut registry = browser_registry().write().await;
            registry.insert(self.options.browser_id.clone(), pid);

            let mut sessions = browser_sessions().write().await;
            sessions.insert(
                self.options.browser_id.clone(),
                BrowserSession {
                    pid,
                    debugging_port,
                    ws_url: ws_url.clone(),
                    user_data_dir,
                    proxy_forward_port,
                    window_scale_factor,
                    last_activity_secs: epoch_now_secs(),
                },
            );
        }

        // Store active launcher in registry so that it can be closed cleanly via command-group
        {
            let mut launchers = browser_launchers().write().await;
            if let Some(mut old) = launchers.remove(&self.options.browser_id) {
                let _ = old.close().await;
            }
            launchers.insert(self.options.browser_id.clone(), launcher);
        }

        if let Some((left, top, width, height)) = self.options.window_bounds
            && let Err(err) = crate::cdp::teleport_browser_window_with_pid(
                &ws_url,
                left,
                top,
                width,
                height,
                pid_opt,
                window_scale_factor,
            )
            .await
        {
            tracing::warn!(
                "[BrowserManager] Initial CDP window bounds clamped/skipped for {}: {}",
                self.options.browser_id,
                err
            );
        }

        Ok(ws_url)
    }

    pub fn get_pid(&self) -> Option<u32> {
        self.pid
    }

    pub async fn cleanup(&mut self) -> Result<()> {
        let launcher = {
            let mut launchers = browser_launchers().write().await;
            launchers.remove(&self.options.browser_id)
        };

        if let Some(mut launcher) = launcher {
            launcher.close().await?;
        }

        {
            let mut registry = browser_registry().write().await;
            registry.remove(&self.options.browser_id);

            let mut sessions = browser_sessions().write().await;
            sessions.remove(&self.options.browser_id);
        }

        if let Some(fwd) = browser_forwarders()
            .write()
            .await
            .remove(&self.options.browser_id)
        {
            fwd.shutdown();
        }

        self.pid = None;

        // Clean up only ephemeral temp directories created by BrowserManager::launch
        if self.is_ephemeral
            && let Some(ref dir) = self.resolved_user_data_dir
        {
            let p = std::path::Path::new(dir);
            if p.exists() {
                let _ = tokio::fs::remove_dir_all(p).await;
            }
        }
        self.resolved_user_data_dir = None;
        self.is_ephemeral = false;

        Ok(())
    }

    pub async fn destroy_all() {
        // 1. Close all active command-group launchers
        {
            let mut launchers = browser_launchers().write().await;
            for (_, mut launcher) in launchers.drain() {
                let _ = launcher.close().await;
            }
        }

        // 1b. Shutdown all active session proxy forwarders
        {
            let mut forwarders = browser_forwarders().write().await;
            for (_, fwd) in forwarders.drain() {
                fwd.shutdown();
            }
        }

        let registry = browser_registry().read().await.clone();
        let mut pids_to_kill = std::collections::HashSet::new();
        for (_, pid) in registry {
            pids_to_kill.insert(pid);
        }

        // 2. Sysinfo sweeps orphaned leftover processes at startup or after crash on the blocking pool
        let _ = tokio::task::spawn_blocking(move || {
            let Ok(mut sys) = System::new() else {
                tracing::warn!("Failed to initialize sysinfo::System for orphan process sweep");
                return;
            };
            sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
            for (pid, process) in sys.processes() {
                let p_name = process.name().to_string_lossy().to_lowercase();
                if p_name.contains("chrome")
                    || p_name.contains("chromium")
                    || p_name.contains("edge")
                    || p_name.contains("brave")
                {
                    let cmd_line = process
                        .cmd()
                        .iter()
                        .map(|s| s.to_string_lossy())
                        .collect::<Vec<_>>()
                        .join(" ");
                    let is_child_of_target = process
                        .parent()
                        .map(|ppid| pids_to_kill.contains(&ppid.as_u32()))
                        .unwrap_or(false);
                    let is_operon_orphan = cmd_line.contains("--remote-debugging-port")
                        && cmd_line.contains("operon_browser_");
                    if is_operon_orphan
                        || pids_to_kill.contains(&pid.as_u32())
                        || is_child_of_target
                    {
                        let _ = process.kill();
                    }
                }
            }
        })
        .await;

        browser_registry().write().await.clear();
        browser_sessions().write().await.clear();

        #[cfg(target_os = "windows")]
        tokio::time::sleep(tokio::time::Duration::from_millis(250)).await;

        // Clean up ephemeral temp folders (operon_browser_*)
        let temp_dir = get_temp_dir();
        if let Ok(mut entries) = tokio::fs::read_dir(&temp_dir).await {
            while let Ok(Some(entry)) = entries.next_entry().await {
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with("operon_browser_") {
                    let p = entry.path();
                    remove_dir_all_with_retry(&p).await;
                }
            }
        }
    }
}

async fn remove_dir_all_with_retry(path: &std::path::Path) {
    for _ in 0..5 {
        if tokio::fs::remove_dir_all(path).await.is_ok() {
            return;
        }
        tokio::time::sleep(tokio::time::Duration::from_millis(150)).await;
    }
}

fn get_temp_dir() -> std::path::PathBuf {
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let temp = std::path::PathBuf::from(local_app_data).join("Temp");
        if temp.exists() {
            return temp;
        }
    }
    std::env::temp_dir()
}

pub async fn kill_browser_processes(browser_id: &str, _direct_pid: Option<u32>) {
    let launcher = {
        let mut launchers = browser_launchers().write().await;
        launchers.remove(browser_id)
    };

    if let Some(mut launcher) = launcher {
        let _ = launcher.close().await;
    }

    if let Some(fwd) = browser_forwarders().write().await.remove(browser_id) {
        fwd.shutdown();
    }

    {
        let mut registry = browser_registry().write().await;
        registry.remove(browser_id);

        let mut sessions = browser_sessions().write().await;
        sessions.remove(browser_id);
    }
}

pub async fn graceful_stop_browser(browser_id: &str, direct_pid: Option<u32>) {
    graceful_stop_browser_with_timeout(browser_id, direct_pid, 5000).await;
}

pub async fn graceful_stop_browser_with_timeout(
    browser_id: &str,
    _direct_pid: Option<u32>,
    timeout_ms: u64,
) {
    let launcher = {
        let mut launchers = browser_launchers().write().await;
        launchers.remove(browser_id)
    };

    if let Some(mut launcher) = launcher {
        let _ = launcher.close_gracefully(timeout_ms).await;
    } else {
        let ws_url = {
            browser_sessions()
                .read()
                .await
                .get(browser_id)
                .map(|s| s.ws_url.clone())
        };
        if let Some(ws) = ws_url
            && let Ok(Ok(cdp)) = tokio::time::timeout(
                std::time::Duration::from_millis(1500),
                crate::cdp::CdpConnection::connect(&ws),
            )
            .await
        {
            let _ = cdp
                .send_command("Browser.close", serde_json::json!({}))
                .await;
            tokio::time::sleep(std::time::Duration::from_millis(
                timeout_ms.clamp(500, 30_000),
            ))
            .await;
        }
    }

    kill_browser_processes(browser_id, _direct_pid).await;
}

pub async fn sanitize_browser_profile(user_data_dir: &std::path::Path, is_force: bool) {
    if !user_data_dir.exists() {
        return;
    }

    // Always clean lock files to ensure profile is not locked on next startup
    let lock_files = [
        "SingletonLock",
        "SingletonCookie",
        "SingletonSocket",
        "lockfile",
        "parent.lock",
    ];
    for lock in &lock_files {
        let lock_path = user_data_dir.join(lock);
        if lock_path.exists() {
            let _ = tokio::fs::remove_file(&lock_path).await;
        }
    }

    if !is_force {
        let volatile_cache_dirs = [
            "Cache",
            "Code Cache",
            "GPUCache",
            "DawnCache",
            "ShaderCache",
            "GrShaderCache",
            "Crashpad",
            "Default/Cache",
            "Default/Code Cache",
            "Default/GPUCache",
            "Default/DawnCache",
            "Default/ShaderCache",
            "Default/GrShaderCache",
        ];

        for cache_rel in &volatile_cache_dirs {
            let cache_path = user_data_dir.join(cache_rel);
            if cache_path.exists() {
                let _ = tokio::fs::remove_dir_all(&cache_path).await;
            }
        }

        // Clean any crash dumps (*.dmp) in Crashpad or root
        if let Ok(mut entries) = tokio::fs::read_dir(user_data_dir).await {
            while let Ok(Some(entry)) = entries.next_entry().await {
                if let Some(ext) = entry.path().extension()
                    && ext == "dmp"
                {
                    let _ = tokio::fs::remove_file(entry.path()).await;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn cleanup_preserves_persistent_dir_containing_operon_browser_marker() {
        let root = std::env::temp_dir().join(format!(
            "operon_browser_persistent_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let persistent = root.join("p1");
        std::fs::create_dir_all(&persistent).unwrap();

        let mut mgr = BrowserManager::new(BrowserManagerOptions {
            browser_id: "persistent-test".to_string(),
            user_data_dir: Some(persistent.to_string_lossy().to_string()),
            ..Default::default()
        });
        mgr.resolved_user_data_dir = Some(persistent.to_string_lossy().to_string());
        mgr.is_ephemeral = false;
        mgr.cleanup().await.unwrap();
        assert!(
            persistent.exists(),
            "persistent profile dir must survive cleanup"
        );

        let ephemeral = root.join("eph");
        std::fs::create_dir_all(&ephemeral).unwrap();
        mgr.resolved_user_data_dir = Some(ephemeral.to_string_lossy().to_string());
        mgr.is_ephemeral = true;
        mgr.cleanup().await.unwrap();
        assert!(
            !ephemeral.exists(),
            "ephemeral temp dir must be deleted on cleanup"
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
