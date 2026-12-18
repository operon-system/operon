use crate::core::error::ApiError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::OnceLock;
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

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCapabilityManifest {
    engine: String,
    #[serde(default)]
    option_presets: BTreeMap<String, Vec<DriverFieldOption>>,
    #[serde(default)]
    common_fields: Vec<RawCapabilityField>,
    #[serde(default)]
    field_groups: BTreeMap<String, Vec<RawCapabilityField>>,
    #[serde(default)]
    families: Vec<RawCapabilityFamily>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCapabilityField {
    key: String,
    label: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    legacy_description: Option<String>,
    #[serde(default)]
    cli_flag: Option<String>,
    storage: DriverFieldStorage,
    widget: DriverSchemaWidget,
    group: String,
    #[serde(default)]
    options: Option<Vec<DriverFieldOption>>,
    #[serde(default)]
    options_preset: Option<String>,
    #[serde(default)]
    default_value: Option<Value>,
    #[serde(default)]
    min: Option<f64>,
    #[serde(default)]
    max: Option<f64>,
    #[serde(default)]
    read_only: bool,
    #[serde(default)]
    deprecated: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawCapabilityFamily {
    version_family: String,
    #[serde(default)]
    min_major: Option<u32>,
    #[serde(default)]
    max_major: Option<u32>,
    #[serde(default)]
    notes: Option<String>,
    #[serde(default)]
    field_group: Option<String>,
    #[serde(default)]
    extra_fields: Vec<RawCapabilityField>,
}

fn capability_manifest() -> &'static RawCapabilityManifest {
    static MANIFEST: OnceLock<RawCapabilityManifest> = OnceLock::new();
    MANIFEST.get_or_init(|| {
        serde_json::from_str(browser::DRIVER_CAPABILITIES_JSON)
            .expect("Embedded driver_capabilities.json must be valid JSON")
    })
}

fn materialize_field(
    raw: &RawCapabilityField,
    major: u32,
    presets: &BTreeMap<String, Vec<DriverFieldOption>>,
) -> DriverSchemaField {
    let options = raw.options.clone().or_else(|| {
        raw.options_preset
            .as_deref()
            .and_then(|preset| presets.get(preset).cloned())
    });
    let description = if major <= 143 {
        raw.legacy_description
            .clone()
            .or_else(|| raw.description.clone())
    } else {
        raw.description.clone()
    };

    DriverSchemaField {
        key: raw.key.clone(),
        label: raw.label.clone(),
        description,
        cli_flag: raw.cli_flag.clone(),
        storage: raw.storage,
        widget: raw.widget,
        group: raw.group.clone(),
        options,
        default_value: raw.default_value.clone(),
        min: raw.min,
        max: raw.max,
        read_only: raw.read_only,
        deprecated: raw.deprecated.clone(),
    }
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
    let manifest = capability_manifest();
    let matched_family = manifest.families.iter().find(|fam| {
        fam.min_major.is_none_or(|min| major >= min) && fam.max_major.is_none_or(|max| major <= max)
    });

    let mut fields: Vec<DriverSchemaField> = manifest
        .common_fields
        .iter()
        .map(|f| materialize_field(f, major, &manifest.option_presets))
        .collect();

    if let Some(fam) = matched_family {
        if let Some(group_key) = fam.field_group.as_deref()
            && let Some(group_fields) = manifest.field_groups.get(group_key)
        {
            fields.extend(
                group_fields
                    .iter()
                    .map(|f| materialize_field(f, major, &manifest.option_presets)),
            );
        }
        fields.extend(
            fam.extra_fields
                .iter()
                .map(|f| materialize_field(f, major, &manifest.option_presets)),
        );
    }

    DriverCapabilitySchema {
        version_family: matched_family
            .map(|f| f.version_family.clone())
            .unwrap_or_else(|| "lts-144-148".to_string()),
        engine: manifest.engine.clone(),
        notes: matched_family.and_then(|f| f.notes.clone()),
        fields,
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
    use serde_json::json;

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
