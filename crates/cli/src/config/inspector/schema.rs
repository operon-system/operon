use crate::commands::schema::get_config_schema;
use crate::config::registry::ConfigRegistry;
use serde_json::{Map, Value, json};
use std::fmt::Display;
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigOptionDef {
    pub key: String,
    pub current_value: String,
    pub type_or_choices: String,
    pub default_value: String,
    pub description: String,
}

/// Resolved service schema + path metadata loaded once per config operation.
pub(super) struct ServiceConfigContext {
    pub(super) canonical: &'static str,
    pub(super) path: PathBuf,
    pub(super) schema_json: Value,
}

impl ServiceConfigContext {
    pub(super) fn load(service: &str) -> Result<Self, Box<dyn std::error::Error>> {
        let canonical = ConfigRegistry::canonical_service(service)
            .ok_or_else(|| format!("Unknown service '{}'", service))?;
        let schema_raw = get_config_schema(canonical)
            .ok_or_else(|| format!("No schema found for service '{}'", canonical))?;
        let schema_json: Value = serde_json::from_str(schema_raw)?;
        let path = ConfigRegistry::resolve_service_path(canonical)
            .ok_or_else(|| format!("Cannot resolve config path for '{}'", canonical))?;

        Ok(Self {
            canonical,
            path,
            schema_json,
        })
    }

    pub(super) fn load_current_json(&self) -> Value {
        if self.path.exists() {
            fs::read_to_string(&self.path)
                .ok()
                .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                .unwrap_or_else(|| json!({}))
        } else {
            json!({})
        }
    }

    pub(super) fn properties(&self) -> Result<&Map<String, Value>, Box<dyn std::error::Error>> {
        self.schema_json
            .get("properties")
            .and_then(|p| p.as_object())
            .ok_or_else(|| {
                format!("No properties defined in schema for '{}'", self.canonical).into()
            })
    }

    /// Finds an exact or case-insensitive schema property matching `key`.
    pub(super) fn resolve_property<'a>(
        &'a self,
        key: &str,
    ) -> Result<(String, &'a Value), Box<dyn std::error::Error>> {
        let properties = self.properties()?;
        if let Some((actual, def)) = properties.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)) {
            return Ok((actual.clone(), def));
        }

        let available: Vec<&str> = properties
            .keys()
            .filter(|k| *k != "$schema")
            .map(|s| s.as_str())
            .collect();
        Err(format!(
            "Unknown option '{}' for service '{}'. Available options: [{}]",
            key,
            self.canonical,
            available.join(", ")
        )
        .into())
    }

    pub(super) fn persist_value(
        &self,
        key: &str,
        value: Value,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(parent) = self.path.parent() {
            let _ = fs::create_dir_all(parent);
        }

        let mut map: Map<String, Value> = if self.path.exists() {
            fs::read_to_string(&self.path)
                .ok()
                .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                .and_then(|v| v.as_object().cloned())
                .unwrap_or_default()
        } else {
            ConfigRegistry::get_default_json(self.canonical)
                .as_object()
                .cloned()
                .unwrap_or_default()
        };

        let schema_url = ConfigRegistry::schema_url(self.canonical);
        map.insert("$schema".to_string(), Value::String(schema_url));
        map.insert(key.to_string(), value);

        // Keep `$schema` pinned as the first JSON property for readability.
        let mut ordered = Map::new();
        if let Some(schema_val) = map.remove("$schema") {
            ordered.insert("$schema".to_string(), schema_val);
        }
        for (k, v) in map {
            ordered.insert(k, v);
        }

        let serialized = serde_json::to_string_pretty(&Value::Object(ordered))?;
        fs::write(&self.path, serialized)?;
        Ok(())
    }
}

pub(super) fn extract_enum_choices(prop: &Value) -> Option<Vec<String>> {
    let enums = prop.get("enum")?.as_array()?;
    Some(
        enums
            .iter()
            .map(|v| match v {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            })
            .collect(),
    )
}

fn format_schema_type(prop: &Value) -> String {
    if let Some(choices) = extract_enum_choices(prop) {
        return format!("[{}]", choices.join(", "));
    }
    if let Some(t) = prop.get("type").and_then(|t| t.as_str()) {
        if t == "array" {
            if let Some(items_type) = prop
                .get("items")
                .and_then(|i| i.get("type"))
                .and_then(|it| it.as_str())
            {
                return format!("array[{}]", items_type);
            }
            return "array".to_string();
        }
        return t.to_string();
    }
    "any".to_string()
}

pub(super) fn mask_if_sensitive(key: &str, val: &str) -> String {
    if is_sensitive_config_key(key) && val != "—" && !val.is_empty() {
        mask_secret_value(val)
    } else {
        val.to_string()
    }
}

/// Extracts sorted UI-ready option definitions from a schema and current JSON document.
pub fn extract_schema_options(schema: &Value, current_json: &Value) -> Vec<ConfigOptionDef> {
    let mut result = Vec::new();
    let Some(properties) = schema.get("properties").and_then(|p| p.as_object()) else {
        return result;
    };

    for (key, prop) in properties {
        if key == "$schema" {
            continue;
        }

        let desc = prop
            .get("description")
            .and_then(|d| d.as_str())
            .unwrap_or("")
            .to_string();
        let type_or_choices = format_schema_type(prop);
        let default_val = prop
            .get("default")
            .map(format_json_value)
            .unwrap_or_else(|| "—".to_string());
        let raw_current_val = current_json
            .get(key)
            .or_else(|| prop.get("default"))
            .map(format_json_value)
            .unwrap_or_else(|| "—".to_string());

        result.push(ConfigOptionDef {
            key: key.clone(),
            current_value: mask_if_sensitive(key, &raw_current_val),
            type_or_choices,
            default_value: default_val,
            description: desc,
        });
    }

    result.sort_by(|a, b| a.key.cmp(&b.key));
    result
}

pub fn is_sensitive_config_key(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    lower.contains("secret")
        || lower.contains("token")
        || lower.contains("password")
        || lower.ends_with("_key")
        || lower == "api_key"
}

pub fn mask_secret_value(val: &str) -> String {
    let chars: Vec<char> = val.chars().collect();
    if chars.len() <= 6 {
        "••••••••".to_string()
    } else {
        let prefix: String = chars[..3].iter().collect();
        let suffix: String = chars[chars.len() - 2..].iter().collect();
        format!("{}••••{}", prefix, suffix)
    }
}

fn check_numeric_bounds<T: PartialOrd + Display>(
    value: T,
    min: Option<T>,
    max: Option<T>,
    key: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(min_val) = min
        && value < min_val
    {
        return Err(format!(
            "Value {} for '{}' is below minimum allowed ({})",
            value, key, min_val
        )
        .into());
    }
    if let Some(max_val) = max
        && value > max_val
    {
        return Err(format!(
            "Value {} for '{}' exceeds maximum allowed ({})",
            value, key, max_val
        )
        .into());
    }
    Ok(())
}

pub fn convert_and_validate(
    prop_def: &Value,
    raw_val: &str,
    key: &str,
) -> Result<Value, Box<dyn std::error::Error>> {
    let trimmed = raw_val.trim();

    if let Some(valid_choices) = extract_enum_choices(prop_def) {
        if let Some(matched) = valid_choices
            .iter()
            .find(|c| c.eq_ignore_ascii_case(trimmed))
        {
            return Ok(Value::String(matched.clone()));
        }
        return Err(format!(
            "Invalid value '{}' for option '{}'. Allowed choices: [{}]",
            raw_val,
            key,
            valid_choices.join(", ")
        )
        .into());
    }

    let prop_type = prop_def
        .get("type")
        .and_then(|t| t.as_str())
        .unwrap_or("string");
    match prop_type {
        "boolean" => match trimmed.to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Ok(Value::Bool(true)),
            "false" | "0" | "no" | "off" => Ok(Value::Bool(false)),
            _ => Err(format!(
                "Invalid boolean value '{}' for '{}'. Expected 'true' or 'false'",
                raw_val, key
            )
            .into()),
        },
        "integer" => {
            let n = trimmed.parse::<i64>().map_err(|_| {
                format!(
                    "Invalid integer value '{}' for '{}'. Expected whole number",
                    raw_val, key
                )
            })?;
            check_numeric_bounds(
                n,
                prop_def.get("minimum").and_then(|m| m.as_i64()),
                prop_def.get("maximum").and_then(|m| m.as_i64()),
                key,
            )?;
            if key.ends_with("port") && !(1..=65535).contains(&n) {
                return Err(format!(
                    "Port number {} for '{}' must be between 1 and 65535",
                    n, key
                )
                .into());
            }
            Ok(json!(n))
        }
        "number" => {
            let n = trimmed.parse::<f64>().map_err(|_| {
                format!(
                    "Invalid numeric value '{}' for '{}'. Expected number",
                    raw_val, key
                )
            })?;
            check_numeric_bounds(
                n,
                prop_def.get("minimum").and_then(|m| m.as_f64()),
                prop_def.get("maximum").and_then(|m| m.as_f64()),
                key,
            )?;
            Ok(json!(n))
        }
        "array" => {
            if trimmed.starts_with('[') && trimmed.ends_with(']') {
                serde_json::from_str::<Value>(trimmed).map_err(|e| {
                    format!("Invalid JSON array '{}' for '{}': {}", raw_val, key, e).into()
                })
            } else {
                let parts: Vec<Value> = trimmed
                    .split(',')
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .map(|s| Value::String(s.to_string()))
                    .collect();
                Ok(Value::Array(parts))
            }
        }
        _ => Ok(Value::String(trimmed.to_string())),
    }
}

pub fn format_json_value(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::Array(arr) => {
            if arr.iter().all(|item| item.is_string()) {
                let items: Vec<String> = arr
                    .iter()
                    .filter_map(|i| i.as_str())
                    .map(|s| format!("\"{}\"", s))
                    .collect();
                format!("[{}]", items.join(", "))
            } else {
                serde_json::to_string(val).unwrap_or_else(|_| "[]".to_string())
            }
        }
        Value::Object(obj) => format!("({} keys)", obj.len()),
        Value::Null => "null".to_string(),
    }
}
