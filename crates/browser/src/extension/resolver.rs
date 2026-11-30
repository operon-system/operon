use std::path::PathBuf;

use super::models::strip_windows_verbatim;
use super::registry::ExtensionRegistry;
use super::remote::install_remote_extension;

/// Resolves and validates absolute filesystem paths for a profile's requested extensions.
/// - Edge Case 2.1: JIT auto-provisioning from scoop catalog if missing on disk, with graceful omission on failure.
/// - Edge Case 2.2: Windows path verification (strips verbatim \\?\ prefix, guards against comma delimiter collisions).
pub async fn resolve_profile_extension_paths(requested_ids: &[String]) -> Vec<PathBuf> {
    let mut resolved_paths = Vec::new();

    for id in requested_ids {
        let id_clean = id.trim().to_lowercase();
        if id_clean.is_empty() {
            continue;
        }

        let registry = ExtensionRegistry::load();
        let mut path_opt: Option<PathBuf> = None;

        if let Some(ext) = registry.get(&id_clean)
            && ext.path.exists()
        {
            path_opt = Some(ext.path.clone());
        }

        // Edge Case 2.1: Missing on disk -> Attempt JIT provisioning from scoop catalog
        if path_opt.is_none() {
            tracing::info!(
                "[ProfileExtension] Extension '{}' is not present on disk. Attempting JIT provisioning from scoop-bucket...",
                id_clean
            );
            if let Ok(installed) = install_remote_extension(&id_clean, false).await
                && installed.path.exists()
            {
                path_opt = Some(installed.path);
            }
        }

        match path_opt {
            Some(p) => {
                let clean = strip_windows_verbatim(p);
                let p_str = clean.to_string_lossy();
                // Edge Case 2.2: Guard against comma in path breaking Chromium's delimiter
                if p_str.contains(',') {
                    tracing::error!(
                        "[ProfileExtension] Path '{}' contains a comma ',', which invalidates Chromium --load-extension. Skipping.",
                        p_str
                    );
                    continue;
                }
                if !resolved_paths.contains(&clean) {
                    resolved_paths.push(clean);
                }
            }
            None => {
                // Edge Case 2.1 Graceful fallback: warn and omit to avoid crashing Chrome
                tracing::warn!(
                    "[ProfileExtension] Warning: Extension '{}' could not be resolved or downloaded. Omitted from launch args to prevent browser crash.",
                    id_clean
                );
            }
        }
    }

    resolved_paths
}
