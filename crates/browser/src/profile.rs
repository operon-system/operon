#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowserPreset {
    Win11Chrome148,
    Win10Chrome148,
    MacosArmChrome148,
    LinuxX64Chrome148,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserPresetSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub os_platform: &'static str,
    pub os_version: &'static str,
    pub browser_brand: &'static str,
    pub hardware_concurrency: u32,
    pub device_memory_gb: u32,
    pub screen_width: u32,
    pub screen_height: u32,
    pub device_pixel_ratio: f32,
    pub user_agent: &'static str,
    pub sec_ch_ua: &'static str,
    pub sec_ch_ua_platform: &'static str,
    pub sec_ch_ua_mobile: bool,
}

impl BrowserPreset {
    pub fn parse_str(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "win11_chrome_148" | "win11" => Some(Self::Win11Chrome148),
            "win10_chrome_148" | "win10" | "windows" => Some(Self::Win10Chrome148),
            "macos_arm_chrome_148" | "macos" | "macos_arm" => Some(Self::MacosArmChrome148),
            "linux_x64_chrome_148" | "linux" | "linux_x64" => Some(Self::LinuxX64Chrome148),
            _ => None,
        }
    }

    pub fn spec(self) -> BrowserPresetSpec {
        match self {
            Self::Win11Chrome148 => BrowserPresetSpec {
                id: "win11_chrome_148",
                label: "Windows 11 · Chrome 148 (8c / 16GB · 1080p)",
                os_platform: "windows",
                os_version: "15.0.0",
                browser_brand: "Chrome",
                hardware_concurrency: 8,
                device_memory_gb: 16,
                screen_width: 1920,
                screen_height: 1080,
                device_pixel_ratio: 1.0,
                user_agent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/148.0.0.0 Safari/537.36",
                sec_ch_ua: "\"Chromium\";v=\"148\", \"Not A(Brand\";v=\"24\", \"Google Chrome\";v=\"148\"",
                sec_ch_ua_platform: "\"Windows\"",
                sec_ch_ua_mobile: false,
            },
            Self::Win10Chrome148 => BrowserPresetSpec {
                id: "win10_chrome_148",
                label: "Windows 10 · Chrome 148 (8c / 16GB · 1080p)",
                os_platform: "windows",
                os_version: "10.0.0",
                browser_brand: "Chrome",
                hardware_concurrency: 8,
                device_memory_gb: 16,
                screen_width: 1920,
                screen_height: 1080,
                device_pixel_ratio: 1.0,
                user_agent: "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/148.0.0.0 Safari/537.36",
                sec_ch_ua: "\"Chromium\";v=\"148\", \"Not A(Brand\";v=\"24\", \"Google Chrome\";v=\"148\"",
                sec_ch_ua_platform: "\"Windows\"",
                sec_ch_ua_mobile: false,
            },
            Self::MacosArmChrome148 => BrowserPresetSpec {
                id: "macos_arm_chrome_148",
                label: "macOS Apple Silicon · Chrome 148 (10c / 16GB · Retina)",
                os_platform: "macos",
                os_version: "15.3.0",
                browser_brand: "Chrome",
                hardware_concurrency: 10,
                device_memory_gb: 16,
                screen_width: 1440,
                screen_height: 900,
                device_pixel_ratio: 2.0,
                user_agent: "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/148.0.0.0 Safari/537.36",
                sec_ch_ua: "\"Chromium\";v=\"148\", \"Not A(Brand\";v=\"24\", \"Google Chrome\";v=\"148\"",
                sec_ch_ua_platform: "\"macOS\"",
                sec_ch_ua_mobile: false,
            },
            Self::LinuxX64Chrome148 => BrowserPresetSpec {
                id: "linux_x64_chrome_148",
                label: "Linux x64 · Chrome 148 (8c / 16GB · 1080p)",
                os_platform: "linux",
                os_version: "6.8.0",
                browser_brand: "Chrome",
                hardware_concurrency: 8,
                device_memory_gb: 16,
                screen_width: 1920,
                screen_height: 1080,
                device_pixel_ratio: 1.0,
                user_agent: "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/148.0.0.0 Safari/537.36",
                sec_ch_ua: "\"Chromium\";v=\"148\", \"Not A(Brand\";v=\"24\", \"Google Chrome\";v=\"148\"",
                sec_ch_ua_platform: "\"Linux\"",
                sec_ch_ua_mobile: false,
            },
        }
    }

    pub fn catalog() -> Vec<BrowserPresetSpec> {
        vec![
            Self::Win11Chrome148.spec(),
            Self::Win10Chrome148.spec(),
            Self::MacosArmChrome148.spec(),
            Self::LinuxX64Chrome148.spec(),
        ]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FingerprintNoiseLevel {
    Off,
    Subtle,
    #[default]
    Balanced,
    Aggressive,
}

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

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

    // --- Supabase Cloud Sync & Remote Lease Attributes ---
    #[serde(default)]
    pub cloud_id: Option<String>,
    #[serde(default)]
    pub cloud_synced_at: Option<String>,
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

pub fn calculate_dir_size(dir: &Path) -> u64 {
    let mut size = 0;
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                if let Ok(meta) = entry.metadata() {
                    size += meta.len();
                }
            } else if path.is_dir() {
                size += calculate_dir_size(&path);
            }
        }
    }
    size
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
            cloud_id: None,
            cloud_synced_at: None,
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

    /// Resolves canonical default root directory for browser profiles: ~/.operon/browser/profiles
    pub fn default_profiles_dir() -> PathBuf {
        crate::resolver::canonical_ssot_dir()
            .join("browser")
            .join("profiles")
    }

    /// Generates a realistic deterministic profile with pseudo-random hardware fingerprint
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
            cloud_id: None,
            cloud_synced_at: None,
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

    pub fn get_sandbox_dir(&self, base_dir: &Path) -> PathBuf {
        base_dir.join("profiles").join(&self.id)
    }

    /// Persists profile metadata to ~/.operon/browser/profiles/<id>/profile.json
    pub fn save(&self, base_dir: &Path) -> anyhow::Result<PathBuf> {
        let dir = self.get_sandbox_dir(base_dir);
        std::fs::create_dir_all(&dir)?;
        let meta_path = dir.join("profile.json");
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(&meta_path, json)?;
        Ok(meta_path)
    }

    /// Loads a profile by ID, ID-prefix, or Name from ~/.operon/browser/profiles/
    pub fn load(id_or_name: &str, base_dir: &Path) -> anyhow::Result<Self> {
        let target = id_or_name.trim();
        let profiles_dir = base_dir.join("profiles");

        // 1. Direct path check: profiles/<target>/profile.json
        let direct_path = profiles_dir.join(target).join("profile.json");
        if direct_path.exists() {
            let content = std::fs::read_to_string(&direct_path)?;
            let profile = serde_json::from_str::<BrowserProfile>(&content)?;
            return Ok(profile);
        }

        // 2. Scan all profiles and match by exact ID, prefix, or Name
        let all = Self::list_all(base_dir)?;
        if let Some(matched) = all.iter().find(|p| {
            p.id.eq_ignore_ascii_case(target)
                || p.name.eq_ignore_ascii_case(target)
                || p.id.starts_with(target)
        }) {
            return Ok(matched.clone());
        }

        anyhow::bail!(
            "Browser profile '{}' not found in {}",
            target,
            profiles_dir.display()
        )
    }

    /// Scans and returns all stored browser profiles
    pub fn list_all(base_dir: &Path) -> anyhow::Result<Vec<Self>> {
        let profiles_dir = base_dir.join("profiles");
        if !profiles_dir.exists() {
            return Ok(vec![]);
        }

        let mut profiles = Vec::new();
        if let Ok(entries) = std::fs::read_dir(&profiles_dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    let meta_file = path.join("profile.json");
                    let profile_opt = std::fs::read_to_string(&meta_file)
                        .ok()
                        .and_then(|c| serde_json::from_str::<BrowserProfile>(&c).ok());
                    if let Some(profile) = profile_opt {
                        profiles.push(profile);
                    }
                }
            }
        }
        profiles.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(profiles)
    }

    /// Deletes a browser profile and cleans up its sandbox directory
    pub fn delete(id_or_name: &str, base_dir: &Path) -> anyhow::Result<bool> {
        let profile = Self::load(id_or_name, base_dir)?;
        let sandbox_dir = profile.get_sandbox_dir(base_dir);
        if sandbox_dir.exists() {
            std::fs::remove_dir_all(&sandbox_dir)?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Calculates total disk footprint in bytes for this profile's sandbox
    pub fn calculate_disk_size(&self, base_dir: &Path) -> u64 {
        calculate_dir_size(&self.get_sandbox_dir(base_dir))
    }

    /// Packs this profile's sandbox into a compressed .tar.zst archive, stripping cache bloat
    pub fn pack(
        &self,
        base_dir: &Path,
        output_archive: Option<&Path>,
    ) -> anyhow::Result<crate::packer::PackReport> {
        let sandbox_dir = self.get_sandbox_dir(base_dir);
        let default_out = sandbox_dir.with_extension("tar.zst");
        let target_out = output_archive.unwrap_or(&default_out);
        crate::packer::ProfilePacker::pack(&sandbox_dir, target_out, Some(3))
    }

    /// Restores a profile from a .tar.zst archive into the SSOT sandbox directory
    pub fn unpack_archive(
        archive_path: &Path,
        base_dir: &Path,
        expected_hash: Option<&str>,
    ) -> anyhow::Result<Self> {
        let temp_dir = std::env::temp_dir().join(format!(
            "unpack_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let report = crate::packer::ProfilePacker::unpack(archive_path, &temp_dir, expected_hash)?;

        let meta_file = temp_dir.join("profile.json");
        if !meta_file.exists() {
            let _ = std::fs::remove_dir_all(&temp_dir);
            return Err(anyhow::anyhow!(
                "Archive does not contain a valid profile.json metadata file"
            ));
        }

        let content = std::fs::read_to_string(&meta_file)?;
        let mut profile = serde_json::from_str::<BrowserProfile>(&content)?;
        profile.storage_hash = Some(report.sha256_hash);
        profile.storage_size_bytes = Some(archive_path.metadata().map(|m| m.len()).unwrap_or(0));

        let final_dir = profile.get_sandbox_dir(base_dir);
        if final_dir.exists() {
            std::fs::remove_dir_all(&final_dir)?;
        }
        std::fs::rename(&temp_dir, &final_dir)?;
        let _ = profile.save(base_dir);
        Ok(profile)
    }

    /// Resolves effective extension IDs configured for this browser profile.
    pub fn get_effective_extensions(&self) -> Vec<String> {
        self.extensions.clone().unwrap_or_default()
    }

    /// Harmonizes Sec-CH-UA and platform client hints with user_agent string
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

    pub fn build_cli_args(&self, base_dir: &Path) -> Vec<String> {
        let sandbox_dir = self.get_sandbox_dir(base_dir);
        let mut args = vec![
            format!("--user-data-dir={}", sandbox_dir.display()),
            "--no-first-run".to_string(),
            "--no-default-browser-check".to_string(),
        ];

        // 1. Core Deterministic PRNG Seed
        if let Some(seed) = self.fingerprint_seed {
            args.push(format!("--fingerprint={}", seed));
        }

        // 2. Platform & OS Spoffing
        if let Some(ref platform) = self.os_platform {
            args.push(format!("--fingerprint-platform={}", platform));
        }
        if let Some(ref os_ver) = self.os_version {
            args.push(format!("--fingerprint-platform-version={}", os_ver));
        }

        // 3. Browser Brand & Version
        if let Some(ref brand) = self.browser_brand {
            args.push(format!("--fingerprint-brand={}", brand));
        }

        // 4. Hardware Concurrency (CPU Cores)
        if let Some(cores) = self.hardware_concurrency {
            args.push(format!("--fingerprint-hardware-concurrency={}", cores));
        }

        // 5. Timezone & Locale
        if let Some(ref tz) = self.timezone {
            args.push(format!("--timezone={}", tz));
        }
        if let Some(ref lang) = self.lang {
            args.push(format!("--lang={}", lang));
        }
        if let Some(ref accept_lang) = self.accept_lang {
            args.push(format!("--accept-lang={}", accept_lang));
        }

        // 6. User-Agent
        if let Some(ref ua) = self.user_agent {
            args.push(format!("--user-agent={}", ua));
        }

        // 7. Proxy Server & WebRTC STUN Protection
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

        // 8. Screen Geometry & HiDPI Scaling
        if let (Some(w), Some(h)) = (self.screen_width, self.screen_height) {
            args.push(format!("--window-size={},{}", w, h));
        }
        if let Some(dpr) = self.device_pixel_ratio {
            args.push(format!("--force-device-scale-factor={:.2}", dpr));
        }

        // 9. Extra Startup Flags
        if let Some(ref extra_flags) = self.startup_flags {
            for flag in extra_flags {
                if !args.contains(flag) {
                    args.push(flag.clone());
                }
            }
        }

        // 10. Startup URLs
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_profile_generate_and_persistence_lifecycle() {
        let temp_dir = std::env::temp_dir().join(format!(
            "prof_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&temp_dir);

        // 1. Generate deterministic profile
        let profile = BrowserProfile::generate(
            "Test-Facebook-Ad",
            Some(133742),
            Some("windows".to_string()),
            Some(8),
            Some(16),
            Some("socks5://127.0.0.1:1080".to_string()),
            Some("Asia/Ho_Chi_Minh".to_string()),
            Some("vi-VN".to_string()),
        );

        assert_eq!(profile.name, "Test-Facebook-Ad");
        assert_eq!(profile.fingerprint_seed, Some(133742));
        assert_eq!(profile.hardware_concurrency, Some(8));
        assert_eq!(profile.device_memory_gb, Some(16));
        assert_eq!(profile.proxy, Some("socks5://127.0.0.1:1080".to_string()));

        // 2. Save profile
        let meta_path = profile.save(&temp_dir).expect("Failed to save profile");
        assert!(meta_path.exists());

        // 3. Load profile by ID and by Name
        let loaded_by_id = BrowserProfile::load(&profile.id, &temp_dir).expect("Load by ID failed");
        assert_eq!(loaded_by_id.name, "Test-Facebook-Ad");

        let loaded_by_name =
            BrowserProfile::load("test-facebook-ad", &temp_dir).expect("Load by name failed");
        assert_eq!(loaded_by_name.id, profile.id);

        // 4. List profiles
        let all = BrowserProfile::list_all(&temp_dir).expect("List failed");
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, profile.id);

        // 5. Build CLI args
        let args = profile.build_cli_args(&temp_dir);
        assert!(args.iter().any(|a| a.starts_with("--fingerprint=133742")));
        assert!(
            args.iter()
                .any(|a| a.starts_with("--proxy-server=socks5://127.0.0.1:1080"))
        );
        assert!(args.iter().any(|a| a == "--disable-non-proxied-udp"));
        assert!(args.iter().any(|a| a == "--window-size=1920,1080"));
        assert!(args.iter().any(|a| a == "--force-device-scale-factor=1.00"));

        // 6. Delete profile
        let deleted = BrowserProfile::delete(&profile.id, &temp_dir).expect("Delete failed");
        assert!(deleted);

        let all_after = BrowserProfile::list_all(&temp_dir).expect("List failed");
        assert_eq!(all_after.len(), 0);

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
        p.startup_urls = Some(vec!["https://iphey.com".to_string()]);
        let args = p.build_cli_args(Path::new("/tmp"));
        assert!(args.contains(&"--webrtc-ip-handling-policy=disable_non_proxied_udp".to_string()));
        assert!(args.contains(&"--enforce-webrtc-ip-permission-check".to_string()));
        assert!(args.contains(&"https://iphey.com".to_string()));
    }
}
