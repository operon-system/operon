use crate::core::error::ApiError;
use crate::infrastructure::db::FingerprintConfig;
use rand::Rng;

pub const SPOOFING_TARGETS: &[&str] = &["font", "audio", "canvas", "clientrects", "gpu"];
pub const SUPPORTED_BRANDS: &[&str] = &["Chrome", "Edge", "Opera", "Vivaldi"];

struct LocaleProfile {
    lang: &'static str,
    accept_lang: &'static str,
    timezones: &'static [&'static str],
}

const LOCALE_POOL: &[LocaleProfile] = &[
    LocaleProfile {
        lang: "en-US",
        accept_lang: "en-US,en;q=0.9",
        timezones: &[
            "America/New_York",
            "America/Chicago",
            "America/Los_Angeles",
            "America/Denver",
        ],
    },
    LocaleProfile {
        lang: "en-GB",
        accept_lang: "en-GB,en-US;q=0.9,en;q=0.8",
        timezones: &["Europe/London"],
    },
    LocaleProfile {
        lang: "vi-VN",
        accept_lang: "vi-VN,vi;q=0.9,en-US;q=0.8,en;q=0.7",
        timezones: &["Asia/Ho_Chi_Minh"],
    },
    LocaleProfile {
        lang: "de-DE",
        accept_lang: "de-DE,de;q=0.9,en-US;q=0.8,en;q=0.7",
        timezones: &["Europe/Berlin"],
    },
    LocaleProfile {
        lang: "ja-JP",
        accept_lang: "ja-JP,ja;q=0.9,en-US;q=0.8,en;q=0.7",
        timezones: &["Asia/Tokyo"],
    },
];

const WIN_VERSIONS: &[&str] = &["15.0.0", "15.0.0", "14.0.0", "10.0.0"];
const MAC_VERSIONS: &[&str] = &["15.3.0", "15.2.0", "14.7.0", "14.6.0"];
const LINUX_VERSIONS: &[&str] = &["6.8.0", "6.11.0", "6.6.0"];

const WIN_LINUX_HW: &[(u32, u32)] = &[
    (4, 8),
    (6, 16),
    (8, 16),
    (8, 32),
    (12, 16),
    (12, 32),
    (16, 32),
];
const MAC_HW: &[(u32, u32)] = &[(8, 8), (8, 16), (10, 16), (10, 24), (12, 32)];

const WIN_SCREENS: &[(u32, u32, f32)] = &[
    (1366, 768, 1.0),
    (1536, 864, 1.25),
    (1600, 900, 1.0),
    (1920, 1080, 1.0),
    (1920, 1080, 1.25),
    (2560, 1440, 1.0),
];
const MAC_SCREENS: &[(u32, u32, f32)] = &[
    (1440, 900, 2.0),
    (1512, 982, 2.0),
    (1728, 1117, 2.0),
    (2560, 1600, 2.0),
];
const LINUX_SCREENS: &[(u32, u32, f32)] = &[(1600, 900, 1.0), (1920, 1080, 1.0), (2560, 1440, 1.0)];

#[derive(Debug, Clone)]
pub struct RandomizedProfile {
    pub fingerprint: FingerprintConfig,
    pub user_agent: String,
    pub timezone: String,
}

#[derive(Debug, Default, Clone)]
pub struct RandomizeInput {
    pub os_platform: Option<String>,
    pub user_agent: Option<String>,
    pub timezone: Option<String>,
    pub webrtc_mode: Option<String>,
    pub overrides: Option<FingerprintConfig>,
}

pub fn generate_random_seed() -> u32 {
    rand::rngs::OsRng.gen_range(100_000..10_000_000)
}

pub fn normalize_os_platform(raw: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let lower = val.to_ascii_lowercase();
    match lower.as_str() {
        "auto" => Ok(None),
        "windows" | "macos" | "linux" => Ok(Some(lower)),
        _ => Err(ApiError::BadRequest(format!(
            "Unsupported osPlatform '{}' (expected auto, windows, macos, or linux)",
            val
        ))),
    }
}

pub fn normalize_brand(raw: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(val) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(None);
    };
    let matched = SUPPORTED_BRANDS
        .iter()
        .find(|candidate| candidate.eq_ignore_ascii_case(val))
        .copied();
    matched.map(|s| Some(s.to_string())).ok_or_else(|| {
        ApiError::BadRequest(format!(
            "Unsupported fingerprint brand '{}' (expected Chrome, Edge, Opera, or Vivaldi)",
            val
        ))
    })
}

pub fn normalize_disable_spoofing(
    targets: Option<Vec<String>>,
) -> Result<Option<Vec<String>>, ApiError> {
    let Some(list) = targets else {
        return Ok(None);
    };
    let mut out = Vec::new();
    for raw in list {
        let lower = raw.trim().to_ascii_lowercase();
        if lower.is_empty() {
            continue;
        }
        if !SPOOFING_TARGETS.contains(&lower.as_str()) {
            return Err(ApiError::BadRequest(format!(
                "Unsupported spoofing target '{}' (expected font, audio, canvas, clientrects, or gpu)",
                raw.trim()
            )));
        }
        if !out.contains(&lower) {
            out.push(lower);
        }
    }
    Ok(Some(out))
}

pub fn build_user_agent(os_platform: &str, brand: &str, major_ver: &str) -> String {
    let os_token = match os_platform {
        "macos" => "Macintosh; Intel Mac OS X 10_15_7",
        "linux" => "X11; Linux x86_64",
        _ => "Windows NT 10.0; Win64; x64",
    };
    let base = format!(
        "Mozilla/5.0 ({os_token}) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/{major_ver}.0.0.0 Safari/537.36"
    );
    match brand {
        "Edge" => format!("{base} Edg/{major_ver}.0.0.0"),
        "Opera" => format!("{base} OPR/{major_ver}.0.0.0"),
        _ => base,
    }
}

pub fn infer_locale_for_timezone(tz: &str) -> Option<(&'static str, &'static str)> {
    let clean = tz.trim();
    if let Some(lp) = LOCALE_POOL
        .iter()
        .find(|lp| lp.timezones.iter().any(|candidate| candidate == &clean))
    {
        return Some((lp.lang, lp.accept_lang));
    }
    match clean {
        "Asia/Saigon" => Some(("vi-VN", "vi-VN,vi;q=0.9,en-US;q=0.8,en;q=0.7")),
        "Asia/Seoul" => Some(("ko-KR", "ko-KR,ko;q=0.9,en-US;q=0.8,en;q=0.7")),
        "Asia/Shanghai" => Some(("zh-CN", "zh-CN,zh;q=0.9,en-US;q=0.8,en;q=0.7")),
        "Asia/Singapore" | "America/Toronto" | "Australia/Sydney" => {
            Some(("en-US", "en-US,en;q=0.9"))
        }
        "Europe/Paris" => Some(("fr-FR", "fr-FR,fr;q=0.9,en-US;q=0.8,en;q=0.7")),
        "Europe/Madrid" => Some(("es-ES", "es-ES,es;q=0.9,en-US;q=0.8,en;q=0.7")),
        "America/Sao_Paulo" => Some(("pt-BR", "pt-BR,pt;q=0.9,en-US;q=0.8,en;q=0.7")),
        _ if clean.starts_with("America/") => Some(("en-US", "en-US,en;q=0.9")),
        _ if clean.starts_with("Australia/") => Some(("en-US", "en-US,en;q=0.9")),
        _ => None,
    }
}

fn infer_locale_for_lang(lang: &str) -> Option<&'static LocaleProfile> {
    LOCALE_POOL
        .iter()
        .find(|lp| lp.lang.eq_ignore_ascii_case(lang))
}

pub fn randomize_profile(input: RandomizeInput) -> Result<RandomizedProfile, ApiError> {
    let mut rng = rand::rngs::OsRng;
    let overrides = input.overrides.unwrap_or_default();

    let requested_os = normalize_os_platform(
        overrides
            .os_platform
            .as_deref()
            .or(input.os_platform.as_deref()),
    )?;
    let os_platform = requested_os.unwrap_or_else(|| {
        let roll: u8 = rng.gen_range(0..100);
        if roll < 65 {
            "windows".to_string()
        } else if roll < 90 {
            "macos".to_string()
        } else {
            "linux".to_string()
        }
    });

    let os_version = overrides.os_version.clone().unwrap_or_else(|| {
        let pool = match os_platform.as_str() {
            "macos" => MAC_VERSIONS,
            "linux" => LINUX_VERSIONS,
            _ => WIN_VERSIONS,
        };
        pool[rng.gen_range(0..pool.len())].to_string()
    });

    let hw_pool = if os_platform == "macos" {
        MAC_HW
    } else {
        WIN_LINUX_HW
    };
    let (default_cores, default_ram) = hw_pool[rng.gen_range(0..hw_pool.len())];
    let hardware_concurrency = overrides.hardware_concurrency.unwrap_or(default_cores);
    let device_memory_gb = overrides.device_memory_gb.unwrap_or(default_ram);

    let screen_pool = match os_platform.as_str() {
        "macos" => MAC_SCREENS,
        "linux" => LINUX_SCREENS,
        _ => WIN_SCREENS,
    };
    let (default_w, default_h, default_dpr) = screen_pool[rng.gen_range(0..screen_pool.len())];
    let screen_width = overrides.screen_width.unwrap_or(default_w);
    let screen_height = overrides.screen_height.unwrap_or(default_h);
    let device_pixel_ratio = overrides.device_pixel_ratio.unwrap_or(default_dpr);

    let active_ver = browser::resolver::get_active_version();
    let major_ver = active_ver.split('.').next().unwrap_or("148");

    let brand =
        normalize_brand(overrides.brand.as_deref())?.unwrap_or_else(|| "Chrome".to_string());
    let brand_version = overrides
        .brand_version
        .clone()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(active_ver.clone());

    let disable_spoofing = normalize_disable_spoofing(overrides.disable_spoofing)?;

    let user_agent = input
        .user_agent
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| build_user_agent(&os_platform, &brand, major_ver));

    // Resolve coherent (lang, accept_lang, timezone)
    let explicit_tz = input
        .timezone
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    let explicit_lang = overrides
        .lang
        .clone()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let random_locale = &LOCALE_POOL[rng.gen_range(0..LOCALE_POOL.len())];
    let matched_by_lang = explicit_lang.as_deref().and_then(infer_locale_for_lang);

    // Keep auto language as None unless explicitly specified; launcher infers from proxy timezone.
    let lang = explicit_lang;

    let accept_lang = overrides
        .accept_lang
        .clone()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            lang.as_deref().map(|code| {
                infer_locale_for_lang(code)
                    .map(|lp| lp.accept_lang.to_string())
                    .unwrap_or_else(|| {
                        let primary = code.split('-').next().unwrap_or("en");
                        format!("{code},{primary};q=0.9,en-US;q=0.8,en;q=0.7")
                    })
            })
        });

    let timezone = explicit_tz
        .or_else(|| {
            matched_by_lang.map(|lp| lp.timezones[rng.gen_range(0..lp.timezones.len())].to_string())
        })
        .unwrap_or_else(|| {
            random_locale.timezones[rng.gen_range(0..random_locale.timezones.len())].to_string()
        });

    let seed = overrides
        .seed
        .filter(|&s| s > 0)
        .unwrap_or_else(generate_random_seed);

    let webrtc_mode = overrides
        .webrtc_mode
        .or(input.webrtc_mode)
        .unwrap_or_else(|| "proxy_shielded".to_string());
    let noise_level = overrides
        .noise_level
        .unwrap_or_else(|| "balanced".to_string());
    let custom_params =
        super::driver_schema::sanitize_and_merge_custom_params(None, overrides.custom_params)?;

    Ok(RandomizedProfile {
        fingerprint: FingerprintConfig {
            seed: Some(seed),
            os_platform: Some(os_platform),
            os_version: Some(os_version),
            hardware_concurrency: Some(hardware_concurrency),
            device_memory_gb: Some(device_memory_gb),
            screen_width: Some(screen_width),
            screen_height: Some(screen_height),
            device_pixel_ratio: Some(device_pixel_ratio),
            webrtc_mode: Some(webrtc_mode),
            noise_level: Some(noise_level),
            lang,
            accept_lang,
            brand: Some(brand),
            brand_version: Some(brand_version),
            disable_spoofing,
            custom_params,
        },
        user_agent,
        timezone,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn randomize_profile_builds_coherent_macos_specs_and_distinct_seeds() {
        let mut seeds = std::collections::HashSet::new();
        for _ in 0..15 {
            let generated = randomize_profile(RandomizeInput {
                os_platform: Some("macos".to_string()),
                ..Default::default()
            })
            .unwrap();
            let fp = &generated.fingerprint;
            assert_eq!(fp.os_platform.as_deref(), Some("macos"));
            assert_eq!(fp.device_pixel_ratio, Some(2.0));
            assert_eq!(fp.lang, None);
            assert_eq!(fp.accept_lang, None);
            assert!(generated.user_agent.contains("Macintosh"));
            assert!(!generated.timezone.is_empty());
            seeds.insert(fp.seed.unwrap());
        }
        assert!(seeds.len() >= 10, "expected unique CSPRNG seeds");
        assert_eq!(
            infer_locale_for_timezone("Asia/Tokyo"),
            Some(("ja-JP", "ja-JP,ja;q=0.9,en-US;q=0.8,en;q=0.7"))
        );
        assert_eq!(
            infer_locale_for_timezone("Asia/Ho_Chi_Minh"),
            Some(("vi-VN", "vi-VN,vi;q=0.9,en-US;q=0.8,en;q=0.7"))
        );
    }

    #[test]
    fn normalize_rejects_invalid_targets_and_os() {
        assert!(normalize_os_platform(Some("solaris")).is_err());
        assert!(normalize_brand(Some("Firefox")).is_err());
        assert!(normalize_disable_spoofing(Some(vec!["webgl2".to_string()])).is_err());
        assert_eq!(
            normalize_disable_spoofing(Some(vec![" GPU ".into(), "font".into(), "gpu".into()]))
                .unwrap(),
            Some(vec!["gpu".to_string(), "font".to_string()])
        );
    }
}
