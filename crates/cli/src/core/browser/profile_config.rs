use crate::core::error::ApiError;
use crate::core::models::id::BrowserId;
use crate::infrastructure::db::{FingerprintConfig, OperonDb};
use std::collections::HashSet;

pub fn is_valid_id(id: &str) -> bool {
    BrowserId::new(id).is_valid()
}

pub fn validate_name(name: &str) -> Result<String, ApiError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(ApiError::BadRequest(
            "Browser profile name cannot be empty".to_string(),
        ));
    }
    if trimmed.chars().count() > 100 {
        return Err(ApiError::BadRequest(
            "Browser profile name must be at most 100 characters".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

pub fn validate_proxy_uri(proxy: Option<&str>) -> Result<Option<String>, ApiError> {
    let Some(raw) = proxy else {
        return Ok(None);
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let lower = trimmed.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("socks5h://")
        .or_else(|| lower.strip_prefix("socks5://"))
        .or_else(|| lower.strip_prefix("https://"))
        .or_else(|| lower.strip_prefix("http://"))
        .ok_or_else(|| {
            ApiError::BadRequest(
                "Invalid proxy scheme (expected http://, https://, socks5://, or socks5h://)"
                    .to_string(),
            )
        })?;
    if rest.is_empty() || rest.starts_with('@') || rest.ends_with('@') {
        return Err(ApiError::BadRequest(
            "Invalid proxy URI: missing host".to_string(),
        ));
    }
    Ok(Some(trimmed.to_string()))
}

pub fn validate_optional_workspace_id(raw: Option<&str>) -> Result<Option<String>, ApiError> {
    match raw.map(str::trim).filter(|s| !s.is_empty()) {
        Some(tid) => {
            if !is_valid_id(tid) {
                return Err(ApiError::BadRequest("Invalid workspaceId".to_string()));
            }
            Ok(Some(tid.to_string()))
        }
        None => Ok(None),
    }
}

pub fn resolve_workspace_id_in_db(db: &OperonDb, raw: Option<&str>) -> Result<String, ApiError> {
    if let Some(tid) = validate_optional_workspace_id(raw)? {
        return Ok(tid);
    }
    db.workspaces()
        .get_active_workspace_id()
        .map_err(|e| ApiError::DatabaseError(e.to_string()))
}

pub fn normalize_tags(tags: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for t in tags {
        let clean = t.trim().to_ascii_lowercase();
        if !clean.is_empty() && seen.insert(clean.clone()) {
            out.push(clean);
            if out.len() >= 20 {
                break;
            }
        }
    }
    out
}

pub fn normalize_extensions(exts: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for ext in exts {
        let clean = ext.trim().to_string();
        if !clean.is_empty() && seen.insert(clean.clone()) {
            out.push(clean);
        }
    }
    out
}

pub fn sanitize_startup_flags(flags: &[String]) -> Result<Vec<String>, ApiError> {
    const BLOCKED_PREFIXES: &[&str] = &[
        "--no-sandbox",
        "--disable-web-security",
        "--user-data-dir",
        "--remote-debugging-port",
        "--load-extension",
    ];
    let mut out = Vec::new();
    for raw in flags {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !trimmed.starts_with('-') {
            return Err(ApiError::BadRequest(format!(
                "Startup flag '{}' must start with '-'",
                trimmed
            )));
        }
        let lower = trimmed.to_ascii_lowercase();
        if BLOCKED_PREFIXES
            .iter()
            .any(|blocked| lower == *blocked || lower.starts_with(&format!("{blocked}=")))
        {
            return Err(ApiError::BadRequest(format!(
                "Startup flag '{}' is blocked for sandbox safety",
                trimmed
            )));
        }
        if !out.contains(&trimmed.to_string()) {
            out.push(trimmed.to_string());
        }
    }
    Ok(out)
}

/// Computes a stable, non-zero 7-digit fingerprint seed from a profile identifier.
pub fn deterministic_seed_for_profile(profile_key: &str) -> u32 {
    let mut hash: u32 = 2_166_136_261;
    for byte in profile_key.as_bytes() {
        hash ^= *byte as u32;
        hash = hash.wrapping_mul(16_777_619);
    }
    (hash % 9_000_000) + 100_000
}

pub fn generate_fingerprint_defaults(
    name: &str,
    input: Option<FingerprintConfig>,
    proxy: Option<&str>,
    timezone: Option<&str>,
) -> FingerprintConfig {
    let provided = input.unwrap_or_default();
    let generated = browser::BrowserProfile::generate(
        name,
        provided.seed.filter(|&s| s > 0),
        provided.os_platform.clone(),
        provided.hardware_concurrency,
        provided.device_memory_gb,
        proxy.map(str::to_string),
        timezone.map(str::to_string),
        provided.lang.clone(),
    );

    FingerprintConfig {
        seed: provided
            .seed
            .filter(|&s| s > 0)
            .or(generated.fingerprint_seed.filter(|&s| s > 0))
            .or_else(|| Some(deterministic_seed_for_profile(name))),
        os_platform: provided.os_platform.or(generated.os_platform),
        os_version: provided.os_version.or(generated.os_version),
        hardware_concurrency: provided
            .hardware_concurrency
            .or(generated.hardware_concurrency),
        device_memory_gb: provided.device_memory_gb.or(generated.device_memory_gb),
        screen_width: provided.screen_width.or(generated.screen_width),
        screen_height: provided.screen_height.or(generated.screen_height),
        device_pixel_ratio: provided.device_pixel_ratio.or(generated.device_pixel_ratio),
        webrtc_mode: provided
            .webrtc_mode
            .or_else(|| Some("proxy_shielded".to_string())),
        noise_level: provided
            .noise_level
            .or_else(|| Some("balanced".to_string())),
        lang: provided.lang.or(generated.lang),
        accept_lang: provided.accept_lang.or(generated.accept_lang),
        brand: provided.brand.or(generated.browser_brand),
        brand_version: provided.brand_version,
        disable_spoofing: provided.disable_spoofing,
    }
}

pub fn apply_preset_config(
    preset_id: Option<&str>,
    user_agent: Option<String>,
    input: Option<FingerprintConfig>,
) -> Result<(Option<String>, Option<FingerprintConfig>), ApiError> {
    let Some(raw) = preset_id.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok((user_agent, input));
    };
    let preset = browser::BrowserPreset::parse_str(raw).ok_or_else(|| {
        ApiError::BadRequest(format!(
            "Unknown browser preset '{}' (supported: win11_chrome_148, win10_chrome_148, macos_arm_chrome_148, linux_x64_chrome_148)",
            raw
        ))
    })?;
    let spec = preset.spec();
    let mut fp = input.unwrap_or_default();
    fp.os_platform = Some(spec.os_platform.to_string());
    fp.os_version = Some(spec.os_version.to_string());
    fp.hardware_concurrency = Some(spec.hardware_concurrency);
    fp.device_memory_gb = Some(spec.device_memory_gb);
    fp.screen_width = Some(spec.screen_width);
    fp.screen_height = Some(spec.screen_height);
    fp.device_pixel_ratio = Some(spec.device_pixel_ratio);
    if fp.brand.is_none() {
        fp.brand = Some(spec.browser_brand.to_string());
    }
    if fp.brand_version.is_none() {
        fp.brand_version = Some(browser::resolver::get_active_version());
    }
    let next_ua = user_agent.or_else(|| Some(spec.user_agent.to_string()));
    Ok((next_ua, Some(fp)))
}

pub fn push_antidetect_args(
    args: &mut Vec<String>,
    fp: &FingerprintConfig,
    has_proxy: bool,
    has_grid: bool,
) {
    if let Some(seed) = fp.seed {
        args.push(format!("--fingerprint={}", seed));
    }
    if let Some(ref platform) = fp.os_platform
        && !platform.trim().is_empty()
    {
        args.push(format!("--fingerprint-platform={}", platform.trim()));
    }
    if let Some(ref ver) = fp.os_version
        && !ver.trim().is_empty()
    {
        args.push(format!("--fingerprint-platform-version={}", ver.trim()));
    }
    if let Some(ref brand) = fp.brand
        && !brand.trim().is_empty()
    {
        args.push(format!("--fingerprint-brand={}", brand.trim()));
    }
    if let Some(ref brand_ver) = fp.brand_version
        && !brand_ver.trim().is_empty()
    {
        args.push(format!("--fingerprint-brand-version={}", brand_ver.trim()));
    }
    if let Some(cores) = fp.hardware_concurrency {
        args.push(format!("--fingerprint-hardware-concurrency={}", cores));
    }
    if let Some(ref targets) = fp.disable_spoofing {
        if !targets.is_empty() {
            args.push(format!("--disable-spoofing={}", targets.join(",")));
        }
    } else if fp.noise_level.as_deref() == Some("off") {
        args.push("--disable-spoofing=font,audio,canvas,clientrects,gpu".to_string());
    }
    if let Some(ref lang) = fp.lang
        && !lang.trim().is_empty()
    {
        args.push(format!("--lang={}", lang.trim()));
    }
    if let Some(ref accept_lang) = fp.accept_lang
        && !accept_lang.trim().is_empty()
    {
        args.push(format!("--accept-lang={}", accept_lang.trim()));
    }
    if !has_grid && let (Some(w), Some(h)) = (fp.screen_width, fp.screen_height) {
        args.push(format!("--window-size={},{}", w, h));
    }
    if let Some(dpr) = fp.device_pixel_ratio {
        args.push(format!("--force-device-scale-factor={:.2}", dpr));
    }
    match fp.webrtc_mode.as_deref() {
        Some("disabled") => {
            args.push("--webrtc-ip-handling-policy=disable_non_proxied_udp".to_string());
            args.push("--enforce-webrtc-ip-permission-check".to_string());
        }
        Some("default") => {}
        _ if has_proxy => {
            args.push("--disable-non-proxied-udp".to_string());
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_startup_flags_blocks_sandbox_escapes() {
        assert!(sanitize_startup_flags(&["--no-sandbox".to_string()]).is_err());
        assert!(sanitize_startup_flags(&["--user-data-dir=/tmp/x".to_string()]).is_err());
        assert!(sanitize_startup_flags(&["badflag".to_string()]).is_err());
        let ok =
            sanitize_startup_flags(&[" --mute-audio ".to_string(), "--mute-audio".to_string()])
                .unwrap();
        assert_eq!(ok, vec!["--mute-audio"]);
    }

    #[test]
    fn push_antidetect_args_respects_grid_and_webrtc() {
        let fp = FingerprintConfig {
            seed: Some(42),
            brand: Some("Chrome".to_string()),
            brand_version: Some("148.0.7778.215".to_string()),
            screen_width: Some(1280),
            screen_height: Some(720),
            webrtc_mode: Some("proxy_shielded".to_string()),
            noise_level: Some("off".to_string()),
            ..Default::default()
        };
        let mut args = Vec::new();
        push_antidetect_args(&mut args, &fp, true, false);
        assert!(args.contains(&"--fingerprint=42".to_string()));
        assert!(args.contains(&"--fingerprint-brand=Chrome".to_string()));
        assert!(args.contains(&"--fingerprint-brand-version=148.0.7778.215".to_string()));
        assert!(args.contains(&"--disable-spoofing=font,audio,canvas,clientrects,gpu".to_string()));
        assert!(
            !args
                .iter()
                .any(|a| a.starts_with("--fingerprint-device-memory="))
        );
        assert!(args.contains(&"--window-size=1280,720".to_string()));
        assert!(args.contains(&"--disable-non-proxied-udp".to_string()));

        let mut grid_args = Vec::new();
        push_antidetect_args(&mut grid_args, &fp, false, true);
        assert!(!grid_args.iter().any(|a| a.starts_with("--window-size=")));
        assert!(!grid_args.contains(&"--disable-non-proxied-udp".to_string()));
    }
}
