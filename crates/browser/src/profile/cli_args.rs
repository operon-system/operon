use std::path::Path;

use super::BrowserProfile;

impl BrowserProfile {
    pub fn build_cli_args(&self, base_dir: &Path) -> Vec<String> {
        let sandbox_dir = self.get_sandbox_dir(base_dir);
        let mut args = vec![
            format!("--user-data-dir={}", sandbox_dir.display()),
            "--no-first-run".to_string(),
            "--no-default-browser-check".to_string(),
        ];

        if let Some(seed) = self.fingerprint_seed {
            args.push(format!("--fingerprint={}", seed));
        }
        if let Some(ref platform) = self.os_platform {
            args.push(format!("--fingerprint-platform={}", platform));
        }
        if let Some(ref os_ver) = self.os_version {
            args.push(format!("--fingerprint-platform-version={}", os_ver));
        }
        if let Some(ref brand) = self.browser_brand {
            args.push(format!("--fingerprint-brand={}", brand));
        }
        if let Some(cores) = self.hardware_concurrency {
            args.push(format!("--fingerprint-hardware-concurrency={}", cores));
        }
        if let Some(ref tz) = self.timezone {
            args.push(format!("--timezone={}", tz));
        }
        if let Some(ref lang) = self.lang {
            args.push(format!("--lang={}", lang));
        }
        if let Some(ref accept_lang) = self.accept_lang {
            args.push(format!("--accept-lang={}", accept_lang));
        }
        if let Some(ref ua) = self.user_agent {
            args.push(format!("--user-agent={}", ua));
        }
        if let Some(ref proxy) = self.proxy
            && !proxy.trim().is_empty()
        {
            args.push(format!("--proxy-server={}", proxy.trim()));
        }

        match self.webrtc_mode.as_deref() {
            Some("disabled") => {
                args.push("--webrtc-ip-handling-policy=disable_non_proxied_udp".to_string());
                args.push("--enforce-webrtc-ip-permission-check".to_string());
            }
            Some("default") => {}
            _ if self.proxy.as_deref().is_some_and(|p| !p.trim().is_empty()) => {
                args.push("--disable-non-proxied-udp".to_string());
            }
            _ => {}
        }

        if let (Some(w), Some(h)) = (self.screen_width, self.screen_height) {
            args.push(format!("--window-size={},{}", w, h));
        }
        if let Some(dpr) = self.device_pixel_ratio {
            args.push(format!("--force-device-scale-factor={:.2}", dpr));
        }
        if let Some(ref extra_flags) = self.startup_flags {
            for flag in extra_flags {
                if !args.contains(flag) {
                    args.push(flag.clone());
                }
            }
        }
        if let Some(ref urls) = self.startup_urls {
            for url in urls {
                let clean = url.trim();
                if !clean.is_empty() && !args.iter().any(|a| a == clean) {
                    args.push(clean.to_string());
                }
            }
        }

        args
    }
}
