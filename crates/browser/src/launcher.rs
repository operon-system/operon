use anyhow::{Result, anyhow};
use command_group::{AsyncCommandGroup, AsyncGroupChild};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

#[derive(Debug, Clone)]
pub struct BrowserLauncherOptions {
    pub executable_path: String,
    pub user_data_dir: String,
    pub debugging_port: u16,
    pub extension_paths: Vec<String>,
    pub custom_args: Vec<String>,
    /// Max seconds waiting for the CDP WebSocket endpoint before failing (0 = 30s).
    pub launch_timeout_secs: u64,
    /// Grace window in ms after closing child process before shutdown finishes (0 = 5000ms).
    pub graceful_shutdown_timeout_ms: u64,
}

impl Default for BrowserLauncherOptions {
    fn default() -> Self {
        Self {
            executable_path: String::new(),
            user_data_dir: String::new(),
            debugging_port: 0,
            extension_paths: Vec::new(),
            custom_args: Vec::new(),
            launch_timeout_secs: 30,
            graceful_shutdown_timeout_ms: 5000,
        }
    }
}

pub struct BrowserLauncher {
    options: BrowserLauncherOptions,
    process: Option<AsyncGroupChild>,
    ws_url: Option<String>,
}

fn is_target_url_arg(arg: &str) -> bool {
    arg == "about:blank"
        || arg.starts_with("http://")
        || arg.starts_with("https://")
        || arg.starts_with("about:")
        || arg.starts_with("data:")
        || arg.starts_with("file://")
}

impl BrowserLauncher {
    pub fn new(options: BrowserLauncherOptions) -> Self {
        Self {
            options,
            process: None,
            ws_url: None,
        }
    }

    /// Sinh danh sách tham số dòng lệnh khởi chạy Chromium
    pub fn build_args(&self) -> Vec<String> {
        let is_headless = self
            .options
            .custom_args
            .iter()
            .any(|a| a.starts_with("--headless"));
        let mut args = Vec::new();

        if self.options.debugging_port > 0 {
            args.push(format!(
                "--remote-debugging-port={}",
                self.options.debugging_port
            ));
        }
        args.push(format!("--user-data-dir={}", self.options.user_data_dir));
        args.push("--no-first-run".to_string());
        args.push("--password-store=basic".to_string());
        #[cfg(unix)]
        {
            // In Linux containers or when executing as root (UID 0), Chromium requires --no-sandbox
            let is_root = unsafe { libc::getuid() == 0 };
            if is_root
                || std::env::var(crate::constants::ENV_CHROME_NO_SANDBOX)
                    .map(|v| v == "1" || v == "true")
                    .unwrap_or(false)
            {
                args.push("--no-sandbox".to_string());
                args.push("--disable-setuid-sandbox".to_string());
            }
        }
        args.push("--log-level=3".to_string());
        args.push("--test-type".to_string());
        // Edge Case 7.1: Network guardrails (prevent hanging on extension auto-updates behind SOCKS5 proxy)
        args.push("--disable-component-update".to_string());
        args.push("--disable-domain-reliability".to_string());
        args.push("--disable-blink-features=AutomationControlled".to_string());

        if is_headless {
            args.push("--disable-gpu".to_string());
            args.push("--disable-software-rasterizer".to_string());
            let has_custom_ua = self
                .options
                .custom_args
                .iter()
                .any(|a| a.starts_with("--user-agent"));
            if !has_custom_ua {
                let active_ver = crate::resolver::get_active_version();
                let major_ver = active_ver.split('.').next().unwrap_or("148");
                #[cfg(target_os = "windows")]
                args.push(format!("--user-agent=Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{}.0.0.0 Safari/537.36", major_ver));
                #[cfg(target_os = "macos")]
                args.push(format!("--user-agent=Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{}.0.0.0 Safari/537.36", major_ver));
                #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
                args.push(format!("--user-agent=Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{}.0.0.0 Safari/537.36", major_ver));
            }
        } else {
            let has_custom_window_size = self
                .options
                .custom_args
                .iter()
                .any(|a| a.starts_with("--window-size="));
            if !has_custom_window_size {
                args.push("--window-size=1280,720".to_string());
            }
        }

        // Edge Case 2.1: Filter extension paths that exist on disk and strip verbatim prefixes
        let valid_ext_paths: Vec<String> = self
            .options
            .extension_paths
            .iter()
            .map(|p| {
                let mut s = p.clone();
                if s.starts_with(r"\\?\") {
                    s = s[4..].to_string();
                }
                s
            })
            .filter(|p| std::path::Path::new(p).exists())
            .collect();

        if !valid_ext_paths.is_empty() {
            let exts = valid_ext_paths.join(",");
            args.push(format!("--load-extension={}", exts));
            args.push(format!("--disable-extensions-except={}", exts));
        }

        // Custom args handling + Edge Case 3.1: Enforce --headless=new when extensions are loaded
        for arg in &self.options.custom_args {
            if !valid_ext_paths.is_empty() && (arg == "--headless" || arg == "--headless=true") {
                if !args.contains(&"--headless=new".to_string()) {
                    args.push("--headless=new".to_string());
                }
            } else if !args.contains(arg) {
                args.push(arg.clone());
            }
        }
        if is_headless {
            let mut seen_target = false;
            args.retain(|a| {
                if is_target_url_arg(a) {
                    if seen_target {
                        return false;
                    }
                    seen_target = true;
                }
                true
            });
        }
        if !args.iter().any(|a| is_target_url_arg(a)) {
            args.push("about:blank".to_string());
        }

        args
    }

    /// Khởi chạy trình duyệt dưới dạng tiến trình độc lập
    pub async fn launch(&mut self) -> Result<String> {
        let args = self.build_args();
        let logged_args: Vec<String> = args
            .iter()
            .map(|a| {
                if let Some(val) = a.strip_prefix("--proxy-server=") {
                    format!(
                        "--proxy-server={}",
                        crate::proxy_forwarder::redact_proxy_url(val)
                    )
                } else {
                    a.clone()
                }
            })
            .collect();
        tracing::info!(
            "[BrowserLauncher] Launching: {} {}",
            self.options.executable_path,
            logged_args.join(" ")
        );

        #[allow(unused_mut)]
        let mut cmd = Command::new(&self.options.executable_path);
        cmd.args(&args).stdout(Stdio::null()).stderr(Stdio::null());

        #[cfg(target_os = "windows")]
        {
            if args.iter().any(|a| a.starts_with("--headless")) {
                // CREATE_NO_WINDOW (0x08000000)
                cmd.creation_flags(0x08000000);
            }
        }

        let child = cmd
            .group_spawn()
            .map_err(|e| anyhow!("Failed to spawn browser process: {}", e))?;

        tracing::info!("[BrowserLauncher] Browser running at PID: {:?}", child.id());

        self.process = Some(child);

        if self.options.debugging_port > 0 {
            let ws_url = self.wait_for_ws_url().await?;
            self.ws_url = Some(ws_url.clone());
            Ok(ws_url)
        } else {
            self.ws_url = None;
            Ok("zero-port (extension mode)".to_string())
        }
    }

    /// Lấy WebSocket Debugger URL bằng cách polling
    async fn wait_for_ws_url(&mut self) -> Result<String> {
        static LAUNCHER_HTTP_CLIENT: std::sync::OnceLock<reqwest::Client> =
            std::sync::OnceLock::new();
        let url = format!(
            "http://127.0.0.1:{}/json/version",
            self.options.debugging_port
        );
        let client = LAUNCHER_HTTP_CLIENT.get_or_init(|| {
            reqwest::Client::builder()
                .no_proxy()
                .build()
                .unwrap_or_else(|_| reqwest::Client::new())
        });

        let timeout_secs = if self.options.launch_timeout_secs == 0 {
            30
        } else {
            self.options.launch_timeout_secs.clamp(10, 120)
        };
        let max_attempts = (timeout_secs * 2) as usize;

        for _ in 0..max_attempts {
            if let Some(child) = self.process.as_mut()
                && let Ok(Some(status)) = child.try_wait()
            {
                return Err(anyhow!(
                    "Chrome process exited unexpectedly ({}) before opening debugger port. Browser might be locked.",
                    status
                ));
            }
            if let Ok(resp) = client.get(&url).send().await
                && let Ok(json) = resp.json::<serde_json::Value>().await
                && let Some(ws) = json.get("webSocketDebuggerUrl").and_then(|v| v.as_str())
            {
                return Ok(ws.to_string());
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }

        Err(anyhow!(
            "Timeout ({}s): Unable to connect to Chrome CDP endpoint.",
            timeout_secs
        ))
    }

    /// Đóng trình duyệt (Kill tiến trình chính và toàn bộ tiến trình con thông qua command-group)
    pub async fn close(&mut self) -> Result<()> {
        if let Some(mut child) = self.process.take() {
            let _ = child.kill().await;
            let _ = tokio::time::timeout(Duration::from_millis(2000), child.wait()).await;
        }
        Ok(())
    }

    /// Attempts graceful shutdown via CDP `Browser.close` (and `SIGTERM` on Unix) for up to `timeout_ms`
    /// before falling back to hard process termination.
    pub async fn close_gracefully(&mut self, timeout_ms: u64) -> Result<()> {
        let wait_ms = if timeout_ms == 0 {
            self.options.graceful_shutdown_timeout_ms
        } else {
            timeout_ms
        }
        .clamp(500, 30_000);

        if let Some(ws_url) = self.ws_url.clone()
            && let Ok(Ok(cdp)) = tokio::time::timeout(
                Duration::from_millis(1500),
                crate::cdp::CdpConnection::connect(&ws_url),
            )
            .await
        {
            let _ = cdp
                .send_command("Browser.close", serde_json::json!({}))
                .await;
        }

        if let Some(mut child) = self.process.take() {
            #[cfg(not(windows))]
            if let Some(pid) = child.id() {
                let _ = tokio::process::Command::new("kill")
                    .args(["-15", &pid.to_string()])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null())
                    .status()
                    .await;
            }

            match tokio::time::timeout(Duration::from_millis(wait_ms), child.wait()).await {
                Ok(_) => return Ok(()),
                Err(_) => {
                    let _ = child.kill().await;
                    let _ = tokio::time::timeout(Duration::from_millis(2000), child.wait()).await;
                }
            }
        }
        Ok(())
    }

    pub fn get_pid(&self) -> Option<u32> {
        self.process.as_ref().and_then(|c| c.id())
    }

    pub fn get_ws_url(&self) -> Option<&str> {
        self.ws_url.as_deref()
    }

    /// Returns `true` if the underlying browser process has exited.
    pub fn has_exited(&mut self) -> bool {
        match self.process.as_mut() {
            Some(child) => matches!(child.try_wait(), Ok(Some(_))),
            None => true,
        }
    }
}

impl Drop for BrowserLauncher {
    fn drop(&mut self) {
        if let Some(mut child) = self.process.take() {
            let _ = child.start_kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_browser_launcher_drop_when_not_started() {
        let options = BrowserLauncherOptions {
            executable_path: "dummy".to_string(),
            user_data_dir: "dummy_dir".to_string(),
            debugging_port: 9222,
            ..Default::default()
        };
        let launcher = BrowserLauncher::new(options);
        drop(launcher);
    }

    #[tokio::test]
    async fn test_browser_launcher_close_when_not_started() {
        let options = BrowserLauncherOptions {
            executable_path: "dummy".to_string(),
            user_data_dir: "dummy_dir".to_string(),
            debugging_port: 9222,
            ..Default::default()
        };
        let mut launcher = BrowserLauncher::new(options);
        assert!(launcher.close().await.is_ok());
    }

    #[test]
    fn test_launcher_build_args_driver_mode() {
        let options = BrowserLauncherOptions {
            executable_path: "chrome.exe".to_string(),
            user_data_dir: "data_dir".to_string(),
            debugging_port: 9222,
            ..Default::default()
        };
        let launcher = BrowserLauncher::new(options);
        let args = launcher.build_args();
        assert!(args.contains(&"--remote-debugging-port=9222".to_string()));
        assert!(args.contains(&"--disable-blink-features=AutomationControlled".to_string()));
    }

    #[test]
    fn test_launcher_build_args_extension_mode() {
        let options = BrowserLauncherOptions {
            executable_path: "chrome.exe".to_string(),
            user_data_dir: "data_dir".to_string(),
            debugging_port: 0, // Zero-Port Ultra-Stealth
            ..Default::default()
        };
        let launcher = BrowserLauncher::new(options);
        let args = launcher.build_args();
        assert!(
            !args
                .iter()
                .any(|a| a.starts_with("--remote-debugging-port"))
        );
        assert!(args.contains(&"--disable-blink-features=AutomationControlled".to_string()));
    }

    #[test]
    fn test_launcher_headless_user_agent_synchronized() {
        let options = BrowserLauncherOptions {
            executable_path: "chrome.exe".to_string(),
            user_data_dir: "data_dir".to_string(),
            debugging_port: 9222,
            custom_args: vec!["--headless=new".to_string()],
            ..Default::default()
        };
        let launcher = BrowserLauncher::new(options);
        let args = launcher.build_args();
        let ua_arg = args
            .iter()
            .find(|a| a.starts_with("--user-agent="))
            .expect("Headless mode should inject default UA");
        let active_ver = crate::resolver::get_active_version();
        let major = active_ver.split('.').next().unwrap_or("148");
        assert!(ua_arg.contains(&format!("Chrome/{}.0.0.0", major)));
    }

    #[test]
    fn test_launcher_custom_window_size_avoids_duplicate_flag() {
        let options = BrowserLauncherOptions {
            executable_path: "chrome.exe".to_string(),
            user_data_dir: "data_dir".to_string(),
            debugging_port: 9222,
            custom_args: vec!["--window-size=1920,1080".to_string()],
            ..Default::default()
        };
        let launcher = BrowserLauncher::new(options);
        let args = launcher.build_args();
        let window_size_args: Vec<&String> = args
            .iter()
            .filter(|a| a.starts_with("--window-size="))
            .collect();
        assert_eq!(window_size_args, vec!["--window-size=1920,1080"]);
    }

    #[test]
    fn test_launcher_headless_avoids_duplicate_about_blank_and_multiple_targets() {
        let options = BrowserLauncherOptions {
            executable_path: "chrome.exe".to_string(),
            user_data_dir: "data_dir".to_string(),
            debugging_port: 9222,
            custom_args: vec!["--headless=new".to_string(), "about:blank".to_string()],
            ..Default::default()
        };
        let args = BrowserLauncher::new(options).build_args();
        let blanks: Vec<&String> = args.iter().filter(|a| *a == "about:blank").collect();
        assert_eq!(blanks, vec!["about:blank"]);

        let multi_opts = BrowserLauncherOptions {
            executable_path: "chrome.exe".to_string(),
            user_data_dir: "data_dir".to_string(),
            debugging_port: 9222,
            custom_args: vec![
                "--headless=new".to_string(),
                "https://example.com".to_string(),
                "about:blank".to_string(),
            ],
            ..Default::default()
        };
        let multi_args = BrowserLauncher::new(multi_opts).build_args();
        let targets: Vec<&String> = multi_args.iter().filter(|a| is_target_url_arg(a)).collect();
        assert_eq!(targets, vec!["https://example.com"]);
    }
}
