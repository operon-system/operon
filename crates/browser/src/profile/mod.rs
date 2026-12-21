mod cli_args;
mod preset;
mod store;

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub use preset::{BrowserPreset, BrowserPresetSpec};
pub use store::calculate_dir_size;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowserProfile {
    pub id: String,
    pub name: String,
    pub user_agent: Option<String>,
    pub proxy: Option<String>,
    pub timezone: Option<String>,
    pub extensions: Option<Vec<String>>,
    pub custom_headers: Option<std::collections::HashMap<String, String>>,

    // --- Deterministic C++ Antidetect Fingerprint Specifications ---
    #[serde(default)]
    pub fingerprint_seed: Option<u32>,
    #[serde(default)]
    pub os_platform: Option<String>,
    #[serde(default)]
    pub os_version: Option<String>,
    #[serde(default)]
    pub browser_brand: Option<String>,
    #[serde(default)]
    pub hardware_concurrency: Option<u32>,
    #[serde(default)]
    pub device_memory_gb: Option<u32>,
    #[serde(default)]
    pub lang: Option<String>,
    #[serde(default)]
    pub accept_lang: Option<String>,
    #[serde(default)]
    pub webrtc_mode: Option<String>,
    #[serde(default)]
    pub storage_path: Option<String>,
    #[serde(default)]
    pub storage_hash: Option<String>,
    #[serde(default)]
    pub storage_size_bytes: Option<u64>,
    #[serde(default)]
    pub cookies_count: Option<u32>,
    #[serde(default)]
    pub created_at: Option<String>,

    // --- Screen Geometry & HiDPI Display ---
    #[serde(default)]
    pub screen_width: Option<u32>,
    #[serde(default)]
    pub screen_height: Option<u32>,
    #[serde(default)]
    pub device_pixel_ratio: Option<f32>,

    // --- Client Hints & Sensors ---
    #[serde(default)]
    pub sec_ch_ua: Option<String>,
    #[serde(default)]
    pub sec_ch_ua_platform: Option<String>,
    #[serde(default)]
    pub sec_ch_ua_mobile: Option<bool>,

    // --- Grouping, Startup URLs & Custom Startup Flags ---
    #[serde(default)]
    pub group_name: Option<String>,
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub startup_flags: Option<Vec<String>>,
    #[serde(default)]
    pub startup_urls: Option<Vec<String>>,
}

pub fn slugify(name: &str) -> String {
    let mut s = String::new();
    let mut last_was_dash = false;
    for c in name.chars() {
        if c.is_alphanumeric() {
            s.push(c.to_ascii_lowercase());
            last_was_dash = false;
        } else if !last_was_dash {
            s.push('-');
            last_was_dash = true;
        }
    }
    s.trim_matches('-').to_string()
}

impl BrowserProfile {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            user_agent: None,
            proxy: None,
            timezone: None,
            extensions: Some(Vec::new()),
            custom_headers: None,
            fingerprint_seed: None,
            os_platform: Some("windows".to_string()),
            os_version: Some("10.0.0".to_string()),
            browser_brand: Some("Chrome".to_string()),
            hardware_concurrency: Some(8),
            device_memory_gb: Some(16),
            lang: Some("vi-VN".to_string()),
            accept_lang: Some("vi-VN,vi,en-US,en".to_string()),
            webrtc_mode: Some("proxy_shielded".to_string()),
            storage_path: None,
            storage_hash: None,
            storage_size_bytes: None,
            cookies_count: None,
            created_at: None,
            screen_width: Some(1920),
            screen_height: Some(1080),
            device_pixel_ratio: Some(1.0),
            sec_ch_ua: Some(
                "\"Chromium\";v=\"148\", \"Not A(Brand\";v=\"24\", \"Google Chrome\";v=\"148\""
                    .to_string(),
            ),
            sec_ch_ua_platform: Some("\"Windows\"".to_string()),
            sec_ch_ua_mobile: Some(false),
            group_name: Some("default".to_string()),
            tags: Some(Vec::new()),
            startup_flags: Some(Vec::new()),
            startup_urls: Some(Vec::new()),
        }
    }

    /// Resolves canonical default root directory for browser profiles: ~/.operon/browser/profiles.
    pub fn default_profiles_dir() -> PathBuf {
        crate::resolver::canonical_ssot_dir()
            .join("browser")
            .join("profiles")
    }

    /// Generates a realistic deterministic profile with pseudo-random hardware fingerprint.
    #[allow(clippy::too_many_arguments)]
    pub fn generate(
        name: impl Into<String>,
        seed_opt: Option<u32>,
        os_opt: Option<String>,
        cores_opt: Option<u32>,
        ram_opt: Option<u32>,
        proxy_opt: Option<String>,
        timezone_opt: Option<String>,
        locale_opt: Option<String>,
    ) -> Self {
        let name_str = name.into();
        let seed = seed_opt.unwrap_or_else(|| {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos();
            let low = (now & 0xFFFFFFFF) as u32;
            let high = ((now >> 32) & 0xFFFFFFFF) as u32;
            low ^ high
        });

        let slug = slugify(&name_str);
        let id = if slug.is_empty() {
            format!("prf_{:08x}", seed)
        } else {
            format!("{}-{:06x}", slug, seed & 0xFFFFFF)
        };

        let os_platform = os_opt.unwrap_or_else(|| "windows".to_string());
        let cores = cores_opt.unwrap_or(match seed % 3 {
            0 => 8,
            1 => 12,
            _ => 16,
        });
        let ram = ram_opt.unwrap_or(match seed % 3 {
            0 => 16,
            1 => 32,
            _ => 16,
        });
        let lang = locale_opt.unwrap_or_else(|| "vi-VN".to_string());
        let primary_lang = lang.split('-').next().unwrap_or("vi");
        let accept_lang = format!("{},{},en-US,en", lang, primary_lang);
        let timezone = timezone_opt.unwrap_or_else(|| "Asia/Ho_Chi_Minh".to_string());

        let now_str = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs().to_string())
            .unwrap_or_default();

        Self {
            id,
            name: name_str,
            user_agent: None,
            proxy: proxy_opt,
            timezone: Some(timezone),
            extensions: Some(Vec::new()),
            custom_headers: None,
            fingerprint_seed: Some(seed),
            os_platform: Some(os_platform.clone()),
            os_version: Some("10.0.0".to_string()),
            browser_brand: Some("Chrome".to_string()),
            hardware_concurrency: Some(cores),
            device_memory_gb: Some(ram),
            lang: Some(lang),
            accept_lang: Some(accept_lang),
            webrtc_mode: Some("proxy_shielded".to_string()),
            storage_path: None,
            storage_hash: None,
            storage_size_bytes: None,
            cookies_count: None,
            created_at: Some(now_str),
            screen_width: Some(if os_platform == "macos" { 2560 } else { 1920 }),
            screen_height: Some(if os_platform == "macos" { 1440 } else { 1080 }),
            device_pixel_ratio: Some(if os_platform == "macos" { 2.0 } else { 1.0 }),
            sec_ch_ua: Some(
                "\"Chromium\";v=\"148\", \"Not A(Brand\";v=\"24\", \"Google Chrome\";v=\"148\""
                    .to_string(),
            ),
            sec_ch_ua_platform: Some(if os_platform == "macos" {
                "\"macOS\"".to_string()
            } else {
                "\"Windows\"".to_string()
            }),
            sec_ch_ua_mobile: Some(false),
            group_name: Some("default".to_string()),
            tags: Some(Vec::new()),
            startup_flags: Some(Vec::new()),
            startup_urls: Some(Vec::new()),
        }
    }

    pub fn apply_preset(&mut self, preset: BrowserPreset) {
        let spec = preset.spec();
        self.os_platform = Some(spec.os_platform.to_string());
        self.os_version = Some(spec.os_version.to_string());
        self.browser_brand = Some(spec.browser_brand.to_string());
        self.hardware_concurrency = Some(spec.hardware_concurrency);
        self.device_memory_gb = Some(spec.device_memory_gb);
        self.screen_width = Some(spec.screen_width);
        self.screen_height = Some(spec.screen_height);
        self.device_pixel_ratio = Some(spec.device_pixel_ratio);
        self.user_agent = Some(spec.user_agent.to_string());
        self.sec_ch_ua = Some(spec.sec_ch_ua.to_string());
        self.sec_ch_ua_platform = Some(spec.sec_ch_ua_platform.to_string());
        self.sec_ch_ua_mobile = Some(spec.sec_ch_ua_mobile);
    }

    /// Resolves effective extension IDs configured for this browser profile.
    pub fn get_effective_extensions(&self) -> Vec<String> {
        self.extensions.clone().unwrap_or_default()
    }

    /// Harmonizes Sec-CH-UA and platform client hints with user_agent string.
    pub fn align_client_hints(&mut self) {
        if let Some(ref ua) = self.user_agent {
            let mut major_ver = "148".to_string();
            if let Some(pos) = ua.find("Chrome/") {
                let rest = &ua[pos + 7..];
                if let Some(end) = rest.find('.') {
                    major_ver = rest[..end].to_string();
                }
            }

            let platform = if ua.contains("Macintosh") || ua.contains("Mac OS X") {
                "\"macOS\""
            } else if ua.contains("Linux") && !ua.contains("Android") {
                "\"Linux\""
            } else {
                "\"Windows\""
            };

            let is_mobile = ua.contains("Mobile") || ua.contains("Android");

            self.sec_ch_ua = Some(format!(
                "\"Chromium\";v=\"{0}\", \"Not A(Brand\";v=\"24\", \"Google Chrome\";v=\"{0}\"",
                major_ver
            ));
            self.sec_ch_ua_platform = Some(platform.to_string());
            self.sec_ch_ua_mobile = Some(is_mobile);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::store::validate_profile_id;
    use super::*;
    use std::path::Path;

    #[test]
    fn test_profile_generate_and_persistence_lifecycle() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let temp_dir = std::env::temp_dir().join(format!("operon_profile_life_{now}"));
        let profile = BrowserProfile::generate(
            "Shop US 01",
            Some(133742),
            Some("windows".to_string()),
            Some(8),
            Some(16),
            Some("socks5://127.0.0.1:1080".to_string()),
            Some("America/New_York".to_string()),
            Some("en-US".to_string()),
        );
        profile.save(&temp_dir).expect("Save failed");

        let loaded_by_id = BrowserProfile::load(&profile.id, &temp_dir).expect("Load id failed");
        assert_eq!(loaded_by_id.name, "Shop US 01");
        let loaded_by_name =
            BrowserProfile::load("Shop US 01", &temp_dir).expect("Load name failed");
        assert_eq!(loaded_by_name.id, profile.id);

        let all = BrowserProfile::list_all(&temp_dir).expect("List failed");
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, profile.id);

        let args = profile.build_cli_args(&temp_dir);
        assert!(args.iter().any(|a| a.starts_with("--fingerprint=133742")));
        assert!(
            args.iter()
                .any(|a| a.starts_with("--proxy-server=socks5://127.0.0.1:1080"))
        );
        assert!(args.iter().any(|a| a == "--disable-non-proxied-udp"));
        assert!(args.iter().any(|a| a == "--window-size=1920,1080"));
        assert!(args.iter().any(|a| a == "--force-device-scale-factor=1.00"));

        let deleted = BrowserProfile::delete(&profile.id, &temp_dir).expect("Delete failed");
        assert!(deleted);
        assert_eq!(BrowserProfile::list_all(&temp_dir).unwrap().len(), 0);

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_preset_coherence_and_disabled_webrtc_args() {
        let mut p = BrowserProfile::new("p1", "Mac Profile");
        p.apply_preset(BrowserPreset::MacosArmChrome148);
        assert_eq!(p.os_platform.as_deref(), Some("macos"));
        assert_eq!(p.device_pixel_ratio, Some(2.0));
        assert_eq!(p.sec_ch_ua_platform.as_deref(), Some("\"macOS\""));

        p.webrtc_mode = Some("disabled".to_string());
        p.startup_flags = Some(vec![
            "--no-first-run".to_string(),
            "--lang=en-US".to_string(),
        ]);
        p.startup_urls = Some(vec![
            "https://example.com".to_string(),
            " https://example.com ".to_string(),
        ]);
        let args = p.build_cli_args(Path::new("/tmp"));
        assert!(args.contains(&"--webrtc-ip-handling-policy=disable_non_proxied_udp".to_string()));
        assert!(args.contains(&"--enforce-webrtc-ip-permission-check".to_string()));
        assert_eq!(
            args.iter().filter(|a| *a == "--no-first-run").count(),
            1,
            "startup_flags must deduplicate existing flags"
        );
        assert_eq!(
            args.iter().filter(|a| *a == "https://example.com").count(),
            1,
            "startup_urls must deduplicate trimmed URLs"
        );
    }

    #[test]
    fn validate_profile_id_rejects_traversal_and_unpack_archive_refuses_bad_id() {
        assert!(validate_profile_id("").is_err());
        assert!(validate_profile_id(".").is_err());
        assert!(validate_profile_id("..").is_err());
        assert!(validate_profile_id("../escape").is_err());
        assert!(validate_profile_id("a\\b").is_err());
        assert!(validate_profile_id("valid-id_1").is_ok());

        let root = std::env::temp_dir().join(format!(
            "operon_profile_trav_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let src = root.join("src");
        let base = root.join("base");
        let archive = root.join("bad.tar.zst");
        std::fs::create_dir_all(&src).unwrap();
        let bad = BrowserProfile::new("../../escape", "Bad");
        std::fs::write(
            src.join("profile.json"),
            serde_json::to_string(&bad).unwrap(),
        )
        .unwrap();
        crate::packer::ProfilePacker::pack(&src, &archive, Some(1)).unwrap();

        let err = BrowserProfile::unpack_archive(&archive, &base, None).unwrap_err();
        assert!(err.to_string().contains("Invalid browser profile id"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn unpack_archive_replaces_existing_profile_safely() {
        let root = std::env::temp_dir().join(format!(
            "operon_profile_replace_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let base = root.join("base");
        let existing = BrowserProfile::new("p-replace", "Old Name");
        let old_dir = existing.get_sandbox_dir(&base);
        existing.save(&base).unwrap();
        std::fs::write(old_dir.join("stale.txt"), "old").unwrap();

        let src = root.join("src");
        std::fs::create_dir_all(&src).unwrap();
        let updated = BrowserProfile::new("p-replace", "New Name");
        std::fs::write(
            src.join("profile.json"),
            serde_json::to_string(&updated).unwrap(),
        )
        .unwrap();
        std::fs::write(src.join("fresh.txt"), "new").unwrap();
        let archive = root.join("new.tar.zst");
        crate::packer::ProfilePacker::pack(&src, &archive, Some(1)).unwrap();

        let restored = BrowserProfile::unpack_archive(&archive, &base, None).unwrap();
        assert_eq!(restored.name, "New Name");
        assert!(old_dir.join("fresh.txt").exists());
        assert!(!old_dir.join("stale.txt").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
