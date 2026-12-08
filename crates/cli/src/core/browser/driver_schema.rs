use crate::core::error::ApiError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DriverSchemaWidget {
    Text,
    Number,
    Select,
    MultiToggle,
    Switch,
    Readonly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DriverFieldStorage {
    Typed,
    CustomParam,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DriverFieldOption {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DriverSchemaField {
    pub key: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cli_flag: Option<String>,
    pub storage: DriverFieldStorage,
    pub widget: DriverSchemaWidget,
    pub group: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<DriverFieldOption>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<serde_json::Value>)]
    pub default_value: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    pub read_only: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deprecated: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DriverCapabilitySchema {
    pub version_family: String,
    pub engine: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    pub fields: Vec<DriverSchemaField>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct DriverSchemaRegistryResponse {
    pub active_version: String,
    pub schema: DriverCapabilitySchema,
    pub schemas: BTreeMap<String, DriverCapabilitySchema>,
}

fn locale_options() -> Vec<DriverFieldOption> {
    vec![
        opt("English (US) · en-US", "en-US"),
        opt("English (UK) · en-GB", "en-GB"),
        opt("Tiếng Việt · vi-VN", "vi-VN"),
        opt("日本語 · ja-JP", "ja-JP"),
        opt("한국어 · ko-KR", "ko-KR"),
        opt("Deutsch · de-DE", "de-DE"),
        opt("Français · fr-FR", "fr-FR"),
        opt("Español · es-ES", "es-ES"),
        opt("简体中文 · zh-CN", "zh-CN"),
        opt("Português (BR) · pt-BR", "pt-BR"),
    ]
}

fn accept_lang_options() -> Vec<DriverFieldOption> {
    vec![
        opt("en-US,en;q=0.9", "en-US,en;q=0.9"),
        opt("en-GB,en-US;q=0.9,en;q=0.8", "en-GB,en-US;q=0.9,en;q=0.8"),
        opt(
            "vi-VN,vi;q=0.9,en-US;q=0.8,en;q=0.7",
            "vi-VN,vi;q=0.9,en-US;q=0.8,en;q=0.7",
        ),
        opt(
            "ja-JP,ja;q=0.9,en-US;q=0.8,en;q=0.7",
            "ja-JP,ja;q=0.9,en-US;q=0.8,en;q=0.7",
        ),
        opt(
            "ko-KR,ko;q=0.9,en-US;q=0.8,en;q=0.7",
            "ko-KR,ko;q=0.9,en-US;q=0.8,en;q=0.7",
        ),
        opt(
            "de-DE,de;q=0.9,en-US;q=0.8,en;q=0.7",
            "de-DE,de;q=0.9,en-US;q=0.8,en;q=0.7",
        ),
        opt(
            "fr-FR,fr;q=0.9,en-US;q=0.8,en;q=0.7",
            "fr-FR,fr;q=0.9,en-US;q=0.8,en;q=0.7",
        ),
        opt(
            "zh-CN,zh;q=0.9,en-US;q=0.8,en;q=0.7",
            "zh-CN,zh;q=0.9,en-US;q=0.8,en;q=0.7",
        ),
    ]
}

fn os_version_options() -> Vec<DriverFieldOption> {
    vec![
        opt("15.0.0 (Windows 11 24H2)", "15.0.0"),
        opt("14.0.0 (Windows 11 23H2)", "14.0.0"),
        opt("10.0.0 (Windows 10)", "10.0.0"),
        opt("15.3.0 (macOS Sequoia)", "15.3.0"),
        opt("15.2.0 (macOS Sequoia)", "15.2.0"),
        opt("14.7.0 (macOS Sonoma)", "14.7.0"),
        opt("6.8.0 (Linux Ubuntu LTS)", "6.8.0"),
        opt("6.11.0 (Linux Kernel)", "6.11.0"),
        opt("6.6.0 (Linux LTS)", "6.6.0"),
    ]
}

fn opt(label: &str, value: &str) -> DriverFieldOption {
    DriverFieldOption {
        label: label.to_string(),
        value: value.to_string(),
    }
}

fn common_base_fields(major: u32) -> Vec<DriverSchemaField> {
    let cores_options = vec![
        opt("4", "4"),
        opt("6", "6"),
        opt("8", "8"),
        opt("10", "10"),
        opt("12", "12"),
        opt("16", "16"),
    ];
    let webrtc_options = vec![
        opt("Proxy Shielded", "proxy_shielded"),
        opt("Disabled", "disabled"),
        opt("Default", "default"),
    ];
    let os_options = vec![
        opt("Windows", "windows"),
        opt("macOS", "macos"),
        opt("Linux", "linux"),
    ];

    let mut fields = vec![
        DriverSchemaField {
            key: "osPlatform".to_string(),
            label: "OS platform".to_string(),
            description: None,
            cli_flag: Some("--fingerprint-platform".to_string()),
            storage: DriverFieldStorage::Typed,
            widget: DriverSchemaWidget::Select,
            group: "core".to_string(),
            options: Some(os_options),
            default_value: Some(json!("windows")),
            min: None,
            max: None,
            read_only: false,
            deprecated: None,
        },
        DriverSchemaField {
            key: "webrtcMode".to_string(),
            label: "WebRTC mode".to_string(),
            description: None,
            cli_flag: None,
            storage: DriverFieldStorage::Typed,
            widget: DriverSchemaWidget::Select,
            group: "core".to_string(),
            options: Some(webrtc_options),
            default_value: Some(json!("proxy_shielded")),
            min: None,
            max: None,
            read_only: false,
            deprecated: None,
        },
        DriverSchemaField {
            key: "hardwareConcurrency".to_string(),
            label: "CPU cores".to_string(),
            description: None,
            cli_flag: Some("--fingerprint-hardware-concurrency".to_string()),
            storage: DriverFieldStorage::Typed,
            widget: DriverSchemaWidget::Select,
            group: "core".to_string(),
            options: Some(cores_options),
            default_value: Some(json!("8")),
            min: Some(1.0),
            max: Some(64.0),
            read_only: false,
            deprecated: None,
        },
        DriverSchemaField {
            key: "screenWidth".to_string(),
            label: "Screen width".to_string(),
            description: None,
            cli_flag: Some("--window-size".to_string()),
            storage: DriverFieldStorage::Typed,
            widget: DriverSchemaWidget::Number,
            group: "core".to_string(),
            options: None,
            default_value: None,
            min: Some(320.0),
            max: Some(7680.0),
            read_only: false,
            deprecated: None,
        },
        DriverSchemaField {
            key: "screenHeight".to_string(),
            label: "Screen height".to_string(),
            description: None,
            cli_flag: Some("--window-size".to_string()),
            storage: DriverFieldStorage::Typed,
            widget: DriverSchemaWidget::Number,
            group: "core".to_string(),
            options: None,
            default_value: None,
            min: Some(320.0),
            max: Some(4320.0),
            read_only: false,
            deprecated: None,
        },
        DriverSchemaField {
            key: "lang".to_string(),
            label: "Language".to_string(),
            description: None,
            cli_flag: Some("--lang".to_string()),
            storage: DriverFieldStorage::Typed,
            widget: DriverSchemaWidget::Select,
            group: "locale".to_string(),
            options: Some(locale_options()),
            default_value: None,
            min: None,
            max: None,
            read_only: false,
            deprecated: None,
        },
        DriverSchemaField {
            key: "seed".to_string(),
            label: "PRNG seed".to_string(),
            description: None,
            cli_flag: Some("--fingerprint".to_string()),
            storage: DriverFieldStorage::Typed,
            widget: DriverSchemaWidget::Number,
            group: "advanced".to_string(),
            options: None,
            default_value: None,
            min: Some(1.0),
            max: None,
            read_only: false,
            deprecated: None,
        },
        DriverSchemaField {
            key: "deviceMemoryGb".to_string(),
            label: "Memory (GB)".to_string(),
            description: Some(if major >= 144 {
                "Auto-derived (8/16/32 GB) from seed".to_string()
            } else {
                "Derived by runtime seed".to_string()
            }),
            cli_flag: None,
            storage: DriverFieldStorage::Typed,
            widget: DriverSchemaWidget::Readonly,
            group: "advanced".to_string(),
            options: None,
            default_value: None,
            min: None,
            max: None,
            read_only: true,
            deprecated: None,
        },
    ];

    if major <= 143 {
        fields.push(DriverSchemaField {
            key: "gpuVendor".to_string(),
            label: "GPU vendor (v142)".to_string(),
            description: Some("Legacy override supported on Chromium <=142.".to_string()),
            cli_flag: Some("--fingerprint-gpu-vendor".to_string()),
            storage: DriverFieldStorage::CustomParam,
            widget: DriverSchemaWidget::Select,
            group: "advanced".to_string(),
            options: Some(vec![
                opt("Google Inc. (NVIDIA)", "Google Inc. (NVIDIA)"),
                opt("Google Inc. (Intel)", "Google Inc. (Intel)"),
                opt("Google Inc. (AMD)", "Google Inc. (AMD)"),
                opt("Google Inc. (Apple)", "Google Inc. (Apple)"),
            ]),
            default_value: None,
            min: None,
            max: None,
            read_only: false,
            deprecated: Some(
                "Deprecated in Chromium 144+; WebGL is derived from seed.".to_string(),
            ),
        });
        fields.push(DriverSchemaField {
            key: "gpuRenderer".to_string(),
            label: "GPU renderer (v142)".to_string(),
            description: Some("Legacy override supported on Chromium <=142.".to_string()),
            cli_flag: Some("--fingerprint-gpu-renderer".to_string()),
            storage: DriverFieldStorage::CustomParam,
            widget: DriverSchemaWidget::Select,
            group: "advanced".to_string(),
            options: Some(vec![
                opt(
                    "NVIDIA GeForce RTX 4060 (D3D11)",
                    "ANGLE (NVIDIA, NVIDIA GeForce RTX 4060 Direct3D11 vs_5_0 ps_5_0, D3D11)",
                ),
                opt(
                    "NVIDIA GeForce RTX 3060 (D3D11)",
                    "ANGLE (NVIDIA, NVIDIA GeForce RTX 3060 Direct3D11 vs_5_0 ps_5_0, D3D11)",
                ),
                opt(
                    "Intel UHD Graphics 630 (D3D11)",
                    "ANGLE (Intel, Intel(R) UHD Graphics 630 Direct3D11 vs_5_0 ps_5_0, D3D11)",
                ),
                opt(
                    "AMD Radeon RX 6700 XT (D3D11)",
                    "ANGLE (AMD, AMD Radeon RX 6700 XT Direct3D11 vs_5_0 ps_5_0, D3D11)",
                ),
                opt(
                    "Apple M2 Pro (OpenGL)",
                    "ANGLE (Apple, Apple M2 Pro, OpenGL 4.1)",
                ),
            ]),
            default_value: None,
            min: None,
            max: None,
            read_only: false,
            deprecated: Some("Deprecated in Chromium 144+.".to_string()),
        });
        return fields;
    }

    fields.push(DriverSchemaField {
        key: "brand".to_string(),
        label: "Browser brand".to_string(),
        description: None,
        cli_flag: Some("--fingerprint-brand".to_string()),
        storage: DriverFieldStorage::Typed,
        widget: DriverSchemaWidget::Select,
        group: "core".to_string(),
        options: Some(vec![
            opt("Chrome", "Chrome"),
            opt("Edge", "Edge"),
            opt("Opera", "Opera"),
            opt("Vivaldi", "Vivaldi"),
        ]),
        default_value: Some(json!("Chrome")),
        min: None,
        max: None,
        read_only: false,
        deprecated: None,
    });
    fields.push(DriverSchemaField {
        key: "osVersion".to_string(),
        label: "OS version".to_string(),
        description: None,
        cli_flag: Some("--fingerprint-platform-version".to_string()),
        storage: DriverFieldStorage::Typed,
        widget: DriverSchemaWidget::Select,
        group: "advanced".to_string(),
        options: Some(os_version_options()),
        default_value: None,
        min: None,
        max: None,
        read_only: false,
        deprecated: None,
    });
    fields.push(DriverSchemaField {
        key: "devicePixelRatio".to_string(),
        label: "Display scale (DPR)".to_string(),
        description: None,
        cli_flag: Some("--force-device-scale-factor".to_string()),
        storage: DriverFieldStorage::Typed,
        widget: DriverSchemaWidget::Select,
        group: "advanced".to_string(),
        options: Some(vec![
            opt("1x", "1"),
            opt("1.25x", "1.25"),
            opt("1.5x", "1.5"),
            opt("2x (Retina)", "2"),
        ]),
        default_value: Some(json!("1")),
        min: None,
        max: None,
        read_only: false,
        deprecated: None,
    });
    fields.push(DriverSchemaField {
        key: "acceptLang".to_string(),
        label: "Accept-Language".to_string(),
        description: None,
        cli_flag: Some("--accept-lang".to_string()),
        storage: DriverFieldStorage::Typed,
        widget: DriverSchemaWidget::Select,
        group: "locale".to_string(),
        options: Some(accept_lang_options()),
        default_value: None,
        min: None,
        max: None,
        read_only: false,
        deprecated: None,
    });
    fields.push(DriverSchemaField {
        key: "disableSpoofing".to_string(),
        label: "Disable spoofing targets".to_string(),
        description: None,
        cli_flag: Some("--disable-spoofing".to_string()),
        storage: DriverFieldStorage::Typed,
        widget: DriverSchemaWidget::MultiToggle,
        group: "spoofing".to_string(),
        options: Some(vec![
            opt("Font", "font"),
            opt("Audio", "audio"),
            opt("Canvas", "canvas"),
            opt("ClientRects", "clientrects"),
            opt("GPU", "gpu"),
        ]),
        default_value: Some(json!([])),
        min: None,
        max: None,
        read_only: false,
        deprecated: None,
    });
    fields
}

pub fn parse_driver_major(version: Option<&str>) -> u32 {
    let raw = version
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(browser::resolver::get_active_version);
    let stripped = raw.strip_prefix('v').unwrap_or(&raw);
    stripped
        .split('.')
        .next()
        .and_then(|seg| seg.parse::<u32>().ok())
        .unwrap_or(148)
}

pub fn resolve_driver_schema(version: Option<&str>) -> DriverCapabilitySchema {
    let major = parse_driver_major(version);
    let (version_family, notes) = if major <= 143 {
        (
            "legacy-142".to_string(),
            Some("Legacy Chromium 142 family: supports --fingerprint-gpu-vendor / renderer; lacks brand and OS version spoofing.".to_string()),
        )
    } else if major >= 150 {
        (
            "latest-150".to_string(),
            Some("Chromium 150+ upstream note: disable canvas spoofing if WebGL readPixels triggers instability.".to_string()),
        )
    } else {
        ("lts-144-148".to_string(), None)
    };

    DriverCapabilitySchema {
        version_family,
        engine: "chromium".to_string(),
        notes,
        fields: common_base_fields(major),
    }
}

pub fn validate_custom_param_key(key: &str) -> Result<String, ApiError> {
    let clean = key.trim();
    if clean.is_empty()
        || clean.len() > 64
        || !clean
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(ApiError::BadRequest(format!(
            "Invalid customParams key '{}'",
            key
        )));
    }
    const BLOCKED_KEYS: &[&str] = &[
        "no-sandbox",
        "no_sandbox",
        "disable-web-security",
        "disable_web_security",
        "user-data-dir",
        "user_data_dir",
        "remote-debugging-port",
        "remote_debugging_port",
        "load-extension",
        "load_extension",
        "disable-extensions-except",
        "proxy-server",
        "headless",
    ];
    let lower = clean.to_ascii_lowercase();
    if BLOCKED_KEYS.iter().any(|b| lower == *b) {
        return Err(ApiError::BadRequest(format!(
            "Custom parameter '{}' is blocked for sandbox safety",
            clean
        )));
    }
    Ok(clean.to_string())
}

pub fn sanitize_and_merge_custom_params(
    existing: Option<&BTreeMap<String, Value>>,
    patch: Option<BTreeMap<String, Value>>,
) -> Result<Option<BTreeMap<String, Value>>, ApiError> {
    let mut merged = existing.cloned().unwrap_or_default();
    if let Some(incoming) = patch {
        for (raw_key, val) in incoming {
            let clean_key = validate_custom_param_key(&raw_key)?;
            match val {
                Value::Null => {
                    merged.remove(&clean_key);
                }
                Value::String(s) => {
                    let trimmed = s.trim();
                    if trimmed.is_empty() {
                        merged.remove(&clean_key);
                    } else if trimmed.contains('\n') || trimmed.contains('\r') {
                        return Err(ApiError::BadRequest(format!(
                            "Invalid control character in customParams '{}'",
                            clean_key
                        )));
                    } else {
                        merged.insert(clean_key, Value::String(trimmed.to_string()));
                    }
                }
                Value::Number(_) | Value::Bool(_) => {
                    merged.insert(clean_key, val);
                }
                _ => {
                    return Err(ApiError::BadRequest(format!(
                        "customParams '{}' must be a string, number, boolean, or null",
                        clean_key
                    )));
                }
            }
        }
    }
    if merged.is_empty() {
        Ok(None)
    } else {
        Ok(Some(merged))
    }
}

pub fn push_schema_custom_param_args(
    args: &mut Vec<String>,
    custom_params: Option<&BTreeMap<String, Value>>,
    schema: &DriverCapabilitySchema,
) {
    let Some(map) = custom_params else {
        return;
    };
    for field in &schema.fields {
        if field.storage != DriverFieldStorage::CustomParam {
            continue;
        }
        let Some(ref flag) = field.cli_flag else {
            continue;
        };
        let Some(val) = map.get(&field.key) else {
            continue;
        };
        match val {
            Value::String(s) if !s.trim().is_empty() => {
                args.push(format!("{flag}={}", s.trim()));
            }
            Value::Number(n) => {
                args.push(format!("{flag}={n}"));
            }
            Value::Bool(true) => {
                args.push(flag.clone());
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_driver_schema_separates_legacy_142_from_148_and_150() {
        let s142 = resolve_driver_schema(Some("142.0.7444.175"));
        assert_eq!(s142.version_family, "legacy-142");
        assert!(s142.fields.iter().any(|f| f.key == "gpuVendor"));
        assert!(!s142.fields.iter().any(|f| f.key == "brand"));

        let s148 = resolve_driver_schema(Some("148.0.7778.215"));
        assert_eq!(s148.version_family, "lts-144-148");
        assert!(s148.fields.iter().any(|f| f.key == "brand"));
        assert!(s148.fields.iter().any(|f| f.key == "disableSpoofing"));
        assert!(!s148.fields.iter().any(|f| f.key == "gpuVendor"));

        let s150 = resolve_driver_schema(Some("150.0.7871.186"));
        assert_eq!(s150.version_family, "latest-150");
        assert!(s150.notes.as_deref().unwrap_or("").contains("canvas"));
    }

    #[test]
    fn custom_params_merge_blocks_unsafe_keys_and_filters_by_driver_schema() {
        assert!(validate_custom_param_key("user-data-dir").is_err());
        assert!(validate_custom_param_key("bad key").is_err());

        let mut existing = BTreeMap::new();
        existing.insert("gpuVendor".to_string(), json!("NVIDIA"));
        existing.insert("gpuRenderer".to_string(), json!("RTX 4070"));

        let mut patch = BTreeMap::new();
        patch.insert("gpuRenderer".to_string(), Value::Null);
        let merged = sanitize_and_merge_custom_params(Some(&existing), Some(patch))
            .unwrap()
            .unwrap();
        assert_eq!(merged.get("gpuVendor"), Some(&json!("NVIDIA")));
        assert!(!merged.contains_key("gpuRenderer"));

        let mut args_142 = Vec::new();
        push_schema_custom_param_args(
            &mut args_142,
            Some(&merged),
            &resolve_driver_schema(Some("142.0.7444.175")),
        );
        assert_eq!(args_142, vec!["--fingerprint-gpu-vendor=NVIDIA"]);

        let mut args_148 = Vec::new();
        push_schema_custom_param_args(
            &mut args_148,
            Some(&merged),
            &resolve_driver_schema(Some("148.0.7778.215")),
        );
        assert!(args_148.is_empty());
    }
}
