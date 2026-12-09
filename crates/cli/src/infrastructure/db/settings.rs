use crate::core::models::settings::BrowsersSettings;
use rusqlite::{Connection, OptionalExtension, Result, params};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

const BROWSERS_SETTINGS_KEY: &str = "browsers_settings";
const OPERATOR_PROFILE_KEY: &str = "operator_profile";

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OperatorProfileRecord {
    #[serde(default)]
    pub avatar_url: String,
    #[serde(default = "default_operator_name")]
    pub full_name: String,
    #[serde(default)]
    pub introduction: String,
}

fn default_operator_name() -> String {
    "Local Operator".to_string()
}

impl Default for OperatorProfileRecord {
    fn default() -> Self {
        Self {
            avatar_url: String::new(),
            full_name: default_operator_name(),
            introduction: String::new(),
        }
    }
}

pub struct SqliteSettingsRepository<'a> {
    conn: &'a Connection,
}

impl<'a> SqliteSettingsRepository<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    /// Reads browser engine and runtime settings without silently overwriting invalid JSON rows.
    pub fn get_settings(&self) -> Result<BrowsersSettings> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM system_settings WHERE key = ?1",
                params![BROWSERS_SETTINGS_KEY],
                |row| row.get(0),
            )
            .optional()?;

        match raw {
            Some(json_str) => serde_json::from_str::<BrowsersSettings>(&json_str).map_err(|e| {
                rusqlite::Error::FromSqlConversionFailure(
                    0,
                    rusqlite::types::Type::Text,
                    Box::new(e),
                )
            }),
            None => Ok(BrowsersSettings::default()),
        }
    }

    pub fn save_settings(&self, settings: &BrowsersSettings) -> Result<()> {
        let json_str = serde_json::to_string_pretty(settings)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;

        self.conn.execute(
            r#"
            INSERT INTO system_settings (key, value, updated_at)
            VALUES (?1, ?2, CURRENT_TIMESTAMP)
            ON CONFLICT(key) DO UPDATE SET
                value = excluded.value,
                updated_at = CURRENT_TIMESTAMP
            "#,
            params![BROWSERS_SETTINGS_KEY, json_str],
        )?;

        Ok(())
    }

    pub fn get_operator_profile(&self) -> Result<OperatorProfileRecord> {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT value FROM system_settings WHERE key = ?1",
                params![OPERATOR_PROFILE_KEY],
                |row| row.get(0),
            )
            .optional()?;
        match raw {
            Some(json_str) => Ok(serde_json::from_str(&json_str).unwrap_or_default()),
            None => Ok(OperatorProfileRecord::default()),
        }
    }

    pub fn save_operator_profile(&self, profile: &OperatorProfileRecord) -> Result<()> {
        let json_str = serde_json::to_string(profile)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        self.conn.execute(
            r#"
            INSERT INTO system_settings (key, value, updated_at)
            VALUES (?1, ?2, CURRENT_TIMESTAMP)
            ON CONFLICT(key) DO UPDATE SET
                value = excluded.value,
                updated_at = CURRENT_TIMESTAMP
            "#,
            params![OPERATOR_PROFILE_KEY, json_str],
        )?;
        Ok(())
    }
}
