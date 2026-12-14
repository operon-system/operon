mod schema;

use crate::config::registry::ConfigRegistry;
use crate::ui::{
    Card, ClackOption, Column, Table, badge_ready, clack_cancel, clack_intro, clack_outro,
    clack_password, clack_select, clack_step_ok, clack_step_warn, clack_text, colors,
    is_interactive_tty,
};
use serde_json::Value;
use std::io::IsTerminal;

pub use schema::{
    ConfigOptionDef, convert_and_validate, format_json_value, is_sensitive_config_key,
    mask_secret_value,
};
use schema::{
    ServiceConfigContext, extract_enum_choices, extract_schema_options, mask_if_sensitive,
};

pub struct ConfigController;

impl ConfigController {
    /// Render the options table for a given service on the Clack timeline
    pub fn render_options_table(service: &str) -> Result<(), Box<dyn std::error::Error>> {
        let ctx = ServiceConfigContext::load(service)?;
        let current_json = ctx.load_current_json();
        let options = Self::extract_options(&ctx.schema_json, &current_json);

        let title = format!("{} CONFIGURATION & OPTIONS", ctx.canonical.to_uppercase());
        let mut card = Card::new(title);
        card.with_badge(badge_ready("SSOT READY"));
        card.with_min_width(74);

        card.add_kv("Config File", ctx.path.display().to_string());
        card.add_kv(
            "Schema",
            format!(
                "schema/config/{}.schema.json (Draft 2020-12)",
                ctx.canonical
            ),
        );
        card.with_footer(format!(
            "Tip: 'opn config {} <option> <value>' to modify, or '--edit' to open editor",
            ctx.canonical
        ));
        card.print();

        let cols = vec![
            Column {
                title: "OPTION".to_string(),
                min_width: 18,
                align_right: false,
            },
            Column {
                title: "CURRENT VALUE".to_string(),
                min_width: 16,
                align_right: false,
            },
            Column {
                title: "TYPE / CHOICES".to_string(),
                min_width: 22,
                align_right: false,
            },
            Column {
                title: "DEFAULT".to_string(),
                min_width: 12,
                align_right: false,
            },
            Column {
                title: "DESCRIPTION".to_string(),
                min_width: 36,
                align_right: false,
            },
        ];

        let mut table = Table::new(cols);
        for opt in &options {
            table.add_row(vec![
                format!("{}{}{}", colors::BOLD_WHITE, opt.key, colors::RESET),
                format!("{}{}{}", colors::CYAN, opt.current_value, colors::RESET),
                format!("{}{}{}", colors::PURPLE, opt.type_or_choices, colors::RESET),
                format!("{}{}{}", colors::MUTED, opt.default_value, colors::RESET),
                format!("{}{}", opt.description, colors::RESET),
            ]);
        }

        let footer = format!(
            "{} options declared in schema • Pass '--edit' to launch editor with IntelliSense",
            options.len()
        );
        table.with_footer(footer).print();

        Ok(())
    }

    /// Extract options list from schema and current JSON
    pub fn extract_options(schema: &Value, current_json: &Value) -> Vec<ConfigOptionDef> {
        extract_schema_options(schema, current_json)
    }

    /// Read a specific config key
    pub fn get_key(service: &str, key: &str) -> Result<String, Box<dyn std::error::Error>> {
        let ctx = ServiceConfigContext::load(service)?;
        let (actual_key, prop_def) = ctx.resolve_property(key)?;
        let current_json = ctx.load_current_json();

        let val_str = current_json
            .get(&actual_key)
            .or_else(|| prop_def.get("default"))
            .map(format_json_value)
            .unwrap_or_else(|| "—".to_string());

        if std::io::stdout().is_terminal() {
            let display_val = mask_if_sensitive(&actual_key, &val_str);
            clack_intro(
                &format!("opn config {}", ctx.canonical),
                &format!("Inspect Option: {}", actual_key),
            );
            let mut card = Card::new(format!("{}: {}", ctx.canonical.to_uppercase(), actual_key));
            card.with_badge(badge_ready("OPTION"));
            card.with_min_width(64);
            card.add_kv("Option", &actual_key);
            card.add_kv("Value", &display_val);
            if let Some(desc) = prop_def.get("description").and_then(|d| d.as_str()) {
                card.add_kv("Description", desc);
            }
            card.with_footer(format!(
                "To update: opn config {} {} <new_value>",
                ctx.canonical, actual_key
            ));
            card.print();
            clack_outro("Option inspected.");
        } else {
            println!("{}", val_str);
        }

        Ok(val_str)
    }

    /// Set a specific config key with type & enum validation
    pub fn set_key(
        service: &str,
        key: &str,
        raw_value: &str,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let ctx = ServiceConfigContext::load(service)?;
        let (actual_key, prop_def) = ctx.resolve_property(key)?;
        let converted_val = convert_and_validate(prop_def, raw_value, &actual_key)?;

        ctx.persist_value(&actual_key, converted_val.clone())?;

        let raw_display = format_json_value(&converted_val);
        let val_display = mask_if_sensitive(&actual_key, &raw_display);
        clack_step_ok(format!(
            "Updated {}.{} = {} ({})",
            ctx.canonical,
            actual_key,
            val_display,
            ctx.path.display()
        ));
        clack_outro("Configuration saved.");

        Ok(())
    }

    /// Interactive global configuration picker (`opn config` on TTY)
    pub fn interactive_global_config() -> Result<(), Box<dyn std::error::Error>> {
        if !is_interactive_tty() {
            ConfigRegistry::render_overview_card();
            return Ok(());
        }

        clack_intro(
            "opn config",
            "Unified Microservice Pillar Configuration Controller",
        );

        let entries = ConfigRegistry::list_all();
        let mut opts: Vec<ClackOption> = entries
            .iter()
            .map(|e| {
                let state = if e.exists { "ready" } else { "auto-init" };
                ClackOption::new(
                    format!("{} — {}", e.pillar, e.title),
                    format!("{} ({})", e.path.display(), state),
                    format!("{} ({})", e.pillar, e.title),
                )
            })
            .collect();
        opts.push(ClackOption::new(
            "View All Pillar Paths Overview (--show)",
            "Display SSOT configuration registry card",
            "All Pillar Paths Overview",
        ));

        match clack_select(
            "Select a microservice pillar to inspect or configure",
            &opts,
            0,
            10,
        )? {
            Some(idx) if idx < entries.len() => {
                Self::interactive_service_config_inner(entries[idx].pillar, true)?;
            }
            Some(_) => {
                ConfigRegistry::render_overview_card();
                clack_outro("All 7 microservice configuration paths listed.");
            }
            None => {
                clack_cancel("Operation cancelled.");
            }
        }
        Ok(())
    }

    /// Interactive service configuration editor (`opn config <service>` or `opn <service> config` on TTY)
    pub fn interactive_service_config(service: &str) -> Result<(), Box<dyn std::error::Error>> {
        Self::interactive_service_config_inner(service, false)
    }

    fn interactive_service_config_inner(
        service: &str,
        intro_already_shown: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let ctx = ServiceConfigContext::load(service)?;
        if !is_interactive_tty() {
            return Self::render_options_table(ctx.canonical);
        }

        if !intro_already_shown {
            clack_intro(
                &format!("opn config {}", ctx.canonical),
                &format!(
                    "{} Configuration • {}",
                    ctx.canonical.to_uppercase(),
                    ctx.path.display()
                ),
            );
        }

        let current_json = ctx.load_current_json();
        let options = Self::extract_options(&ctx.schema_json, &current_json);
        let mut clack_opts: Vec<ClackOption> = options
            .iter()
            .map(|o| {
                ClackOption::new(
                    format!("{} = {}", o.key, o.current_value),
                    format!("{} — {}", o.type_or_choices, o.description),
                    format!("{} (current: {})", o.key, o.current_value),
                )
            })
            .collect();

        clack_opts.push(ClackOption::new(
            "Show Full Options Table (--show)",
            "Render complete schema options table in terminal",
            "Show Full Options Table",
        ));
        clack_opts.push(ClackOption::new(
            "Open JSON Config in Default Editor (--edit)",
            format!("Launch editor for {}", ctx.path.display()),
            "Open in Default Editor",
        ));

        let Some(choice_idx) = clack_select(
            &format!(
                "Select a '{}' option to modify (or Esc to exit)",
                ctx.canonical
            ),
            &clack_opts,
            0,
            10,
        )?
        else {
            clack_cancel("No changes made.");
            return Ok(());
        };

        if choice_idx == options.len() {
            Self::render_options_table(ctx.canonical)?;
            clack_outro(&format!(
                "Inspected {} options for '{}'.",
                options.len(),
                ctx.canonical
            ));
            return Ok(());
        }
        if choice_idx == options.len() + 1 {
            ConfigRegistry::open_in_editor_with_service(&ctx.path, ctx.canonical)?;
            clack_outro(&format!("Opened {} in editor.", ctx.path.display()));
            return Ok(());
        }

        let target_opt = &options[choice_idx];
        let prop_def = ctx
            .schema_json
            .get("properties")
            .and_then(|p| p.get(&target_opt.key));

        match Self::prompt_new_value(ctx.canonical, target_opt, prop_def)? {
            Some(new_val) => Self::set_key(ctx.canonical, &target_opt.key, &new_val)?,
            None => clack_cancel("No changes saved."),
        }

        Ok(())
    }

    fn prompt_new_value(
        canonical: &str,
        target_opt: &ConfigOptionDef,
        prop_def: Option<&Value>,
    ) -> Result<Option<String>, Box<dyn std::error::Error>> {
        if let Some(choices) = prop_def.and_then(extract_enum_choices) {
            let default_idx = choices
                .iter()
                .position(|c| c.eq_ignore_ascii_case(&target_opt.current_value))
                .unwrap_or(0);
            let enum_opts: Vec<ClackOption> = choices
                .iter()
                .map(|c| {
                    let hint = if c.eq_ignore_ascii_case(&target_opt.current_value) {
                        "current value"
                    } else if c.eq_ignore_ascii_case(&target_opt.default_value) {
                        "default"
                    } else {
                        ""
                    };
                    ClackOption::new(c, hint, c)
                })
                .collect();
            return Ok(clack_select(
                &format!("Select new value for {}.{}", canonical, target_opt.key),
                &enum_opts,
                default_idx,
                8,
            )?
            .map(|i| choices[i].clone()));
        }

        if prop_def
            .and_then(|p| p.get("type"))
            .and_then(|t| t.as_str())
            == Some("boolean")
        {
            let bool_opts = vec![
                ClackOption::new("true", "Enable option", "true"),
                ClackOption::new("false", "Disable option", "false"),
            ];
            let default_idx = if target_opt.current_value.eq_ignore_ascii_case("true") {
                0
            } else {
                1
            };
            return Ok(
                match clack_select(
                    &format!("Set boolean value for {}.{}", canonical, target_opt.key),
                    &bool_opts,
                    default_idx,
                    4,
                )? {
                    Some(0) => Some("true".to_string()),
                    Some(1) => Some("false".to_string()),
                    _ => None,
                },
            );
        }

        if is_sensitive_config_key(&target_opt.key) {
            return Ok(clack_password(&format!(
                "Enter secret value for {}.{} (masked):",
                canonical, target_opt.key
            ))?);
        }

        let initial =
            (target_opt.current_value != "—").then_some(target_opt.current_value.as_str());
        loop {
            let candidate = clack_text(
                &format!(
                    "Enter new value for {}.{} ({})",
                    canonical, target_opt.key, target_opt.type_or_choices
                ),
                Some(&target_opt.default_value),
                initial,
            )?;
            let Some(ref raw) = candidate else {
                return Ok(None);
            };
            if let Some(p_def) = prop_def
                && let Err(e) = convert_and_validate(p_def, raw, &target_opt.key)
            {
                clack_step_warn(e.to_string());
                continue;
            }
            return Ok(candidate);
        }
    }

    fn render_schema_table_with_intro(
        ctx: &ServiceConfigContext,
    ) -> Result<(), Box<dyn std::error::Error>> {
        clack_intro(
            &format!("opn config {}", ctx.canonical),
            &format!("{} Schema Options", ctx.canonical.to_uppercase()),
        );
        Self::render_options_table(ctx.canonical)?;
        clack_outro(&format!("Configuration file: {}", ctx.path.display()));
        Ok(())
    }

    fn set_key_with_intro(
        canonical: &str,
        key: &str,
        val: &str,
    ) -> Result<(), Box<dyn std::error::Error>> {
        clack_intro(
            &format!("opn config {}", canonical),
            "Update Configuration Key",
        );
        Self::set_key(canonical, key, val)
    }

    /// Dispatch handler for service config: handles args (get/set/list) and flags (--edit, --show)
    pub fn handle_dispatch(
        service: &str,
        args: &[String],
        edit: bool,
        show: bool,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let ctx = ServiceConfigContext::load(service)?;

        if edit {
            clack_intro(
                &format!("opn config {}", ctx.canonical),
                "Launch Configuration Editor",
            );
            ConfigRegistry::open_in_editor_with_service(&ctx.path, ctx.canonical)?;
            clack_outro(&format!("Opened {} in default editor.", ctx.path.display()));
            return Ok(());
        }

        match args {
            [] => {
                if !show && is_interactive_tty() {
                    Self::interactive_service_config(ctx.canonical)?;
                } else {
                    Self::render_schema_table_with_intro(&ctx)?;
                }
            }
            [single] => {
                if single.eq_ignore_ascii_case("list") || single.eq_ignore_ascii_case("all") {
                    Self::render_schema_table_with_intro(&ctx)?;
                } else {
                    Self::get_key(ctx.canonical, single)?;
                }
            }
            [action, key] if action.eq_ignore_ascii_case("get") => {
                Self::get_key(ctx.canonical, key)?;
            }
            [key, val] if !key.eq_ignore_ascii_case("set") && !key.eq_ignore_ascii_case("get") => {
                Self::set_key_with_intro(ctx.canonical, key, val)?;
            }
            [action, key, val] if action.eq_ignore_ascii_case("set") => {
                Self::set_key_with_intro(ctx.canonical, key, val)?;
            }
            other => {
                return Err(format!(
                    "Invalid arguments for config: {:?}. Usage: 'opn config {} [key] [value]'",
                    other, ctx.canonical
                )
                .into());
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_extract_options_from_schema() {
        let schema = json!({
            "properties": {
                "default_nat": {
                    "type": "string",
                    "default": "US",
                    "enum": ["US", "VN"]
                },
                "default_domain": {
                    "type": "string",
                    "default": "example.com"
                }
            }
        });
        let current = json!({
            "default_nat": "US",
            "default_domain": "example.com"
        });

        let opts = ConfigController::extract_options(&schema, &current);
        assert!(!opts.is_empty());

        let nat_opt = opts
            .iter()
            .find(|o| o.key == "default_nat")
            .expect("default_nat option exists");
        assert_eq!(nat_opt.current_value, "US");
        assert_eq!(nat_opt.default_value, "US");
        assert!(nat_opt.type_or_choices.contains("US"));
        assert!(nat_opt.type_or_choices.contains("VN"));
    }

    #[test]
    fn test_convert_and_validate_enum_choices() {
        let prop = json!({
            "type": "string",
            "enum": ["US", "VN", "JP", "all"]
        });

        let val1 = convert_and_validate(&prop, "US", "default_nat").expect("Valid US");
        assert_eq!(val1, Value::String("US".to_string()));

        let val2 = convert_and_validate(&prop, "vn", "default_nat").expect("Valid vn");
        assert_eq!(val2, Value::String("VN".to_string()));

        let err = convert_and_validate(&prop, "FR", "default_nat").unwrap_err();
        assert!(err.to_string().contains("Allowed choices"));
    }

    #[test]
    fn test_convert_and_validate_boolean_and_integer() {
        let bool_prop = json!({ "type": "boolean" });
        assert_eq!(
            convert_and_validate(&bool_prop, "true", "headless").unwrap(),
            Value::Bool(true)
        );
        assert_eq!(
            convert_and_validate(&bool_prop, "0", "headless").unwrap(),
            Value::Bool(false)
        );
        assert!(convert_and_validate(&bool_prop, "maybe", "headless").is_err());

        let int_prop = json!({ "type": "integer" });
        assert_eq!(
            convert_and_validate(&int_prop, "1280", "viewport_width").unwrap(),
            json!(1280)
        );
        assert!(convert_and_validate(&int_prop, "abc", "viewport_width").is_err());
        assert!(convert_and_validate(&int_prop, "70000", "default_port").is_err());
        assert_eq!(
            convert_and_validate(&int_prop, "8765", "default_port").unwrap(),
            json!(8765)
        );
    }

    #[test]
    fn test_secret_masking() {
        assert!(is_sensitive_config_key("webhook_secret"));
        assert!(is_sensitive_config_key("api_key"));
        assert!(is_sensitive_config_key("auth_token"));
        assert!(!is_sensitive_config_key("default_port"));
        assert_eq!(mask_secret_value("short"), "••••••••");
        assert_eq!(mask_secret_value("super_secret_token_99"), "sup••••99");
    }

    #[test]
    fn test_convert_and_validate_array() {
        let arr_prop = json!({ "type": "array" });
        let val = convert_and_validate(&arr_prop, "ublock, stealth", "extensions").unwrap();
        assert_eq!(val, json!(["ublock", "stealth"]));
    }
}
