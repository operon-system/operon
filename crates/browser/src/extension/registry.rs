use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

use super::models::Extension;

/// Persistent registry of browser extensions managed by Operon
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ExtensionRegistry {
    pub extensions: HashMap<String, Extension>,
}

impl ExtensionRegistry {
    /// Resolves canonical extensions directory: ~/.operon/browser/extensions/
    pub fn resolve_extensions_dir() -> PathBuf {
        crate::resolver::canonical_ssot_dir()
            .join("browser")
            .join("extensions")
    }

    /// Registry JSON storage path: ~/.operon/browser/extensions/registry.json
    pub fn registry_file_path() -> PathBuf {
        Self::resolve_extensions_dir().join("registry.json")
    }

    /// Loads the extension registry from disk.
    pub fn load() -> Self {
        let path = Self::registry_file_path();
        if path.exists()
            && let Ok(content) = std::fs::read_to_string(&path)
        {
            return serde_json::from_str::<ExtensionRegistry>(&content).unwrap_or_default();
        }
        Self::default()
    }

    /// Persists registry to ~/.operon/browser/extensions/registry.json
    pub fn save(&self) -> Result<()> {
        let dir = Self::resolve_extensions_dir();
        if !dir.exists() {
            std::fs::create_dir_all(&dir)?;
        }
        let file_path = Self::registry_file_path();
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(&file_path, json)?;
        Ok(())
    }

    /// Lists all registered extensions sorted alphabetically by ID
    pub fn list(&self) -> Vec<Extension> {
        let mut list: Vec<Extension> = self.extensions.values().cloned().collect();
        list.sort_by(|a, b| a.id.cmp(&b.id));
        list
    }

    /// Retrieves an extension descriptor by ID
    pub fn get(&self, id: &str) -> Option<&Extension> {
        self.extensions.get(id)
    }

    /// Registers a new extension and persists the change
    pub fn register(&mut self, ext: Extension) -> Result<()> {
        self.extensions.insert(ext.id.clone(), ext);
        self.save()
    }

    /// Unregisters an extension by ID
    pub fn unregister(&mut self, id: &str) -> Result<bool> {
        let removed = self.extensions.remove(id).is_some();
        if removed {
            self.save()?;
        }
        Ok(removed)
    }

    /// Toggles the enabled state of an extension
    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<bool> {
        if let Some(ext) = self.extensions.get_mut(id) {
            ext.enabled = enabled;
            self.save()?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// Returns absolute paths to all currently enabled and existing extensions
    pub fn get_enabled_paths(&self) -> Vec<PathBuf> {
        self.extensions
            .values()
            .filter(|e| e.enabled && e.path.exists())
            .map(|e| e.path.clone())
            .collect()
    }

    /// Formats a comma-separated string for Chromium's `--load-extension` flag
    pub fn format_load_extension_arg(paths: &[PathBuf]) -> String {
        paths
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(",")
    }
}
