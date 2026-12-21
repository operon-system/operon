use serde::{Deserialize, Serialize};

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
