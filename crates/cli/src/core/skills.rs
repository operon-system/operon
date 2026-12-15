use crate::core::error::ApiError;
use std::path::{Path, PathBuf};

/// Validate a path-safe workspace identifier or folder segment (`[A-Za-z0-9_-]`).
pub fn validate_workspace_segment(value: &str) -> Result<String, ApiError> {
    let trimmed = value.trim();
    if trimmed.is_empty()
        || trimmed.len() > 80
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err(ApiError::BadRequest(format!(
            "Invalid workspace identifier '{value}'"
        )));
    }
    Ok(trimmed.to_string())
}

/// Validate a portable skill slug (`[a-z0-9-]`, no leading/trailing/repeated hyphen).
pub fn validate_skill_slug(slug: &str) -> Result<String, ApiError> {
    let trimmed = slug.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(ApiError::BadRequest(
            "Skill slug must be 1 to 64 characters".to_string(),
        ));
    }
    let valid_chars = trimmed
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !valid_chars || trimmed.starts_with('-') || trimmed.ends_with('-') || trimmed.contains("--")
    {
        return Err(ApiError::BadRequest(format!(
            "Skill slug '{slug}' must use lowercase letters, digits, and single hyphens"
        )));
    }
    Ok(trimmed.to_string())
}

/// Resolve the directory holding a skill's `SKILL.md` inside `$DATA_DIR/skills/`.
pub fn resolve_skill_dir(
    data_dir: &str,
    workspace_id: &str,
    slug: &str,
) -> Result<PathBuf, ApiError> {
    let safe_ws = validate_workspace_segment(workspace_id)?;
    let safe_slug = validate_skill_slug(slug)?;
    Ok(PathBuf::from(data_dir)
        .join(crate::constants::DIR_SKILLS)
        .join(safe_ws)
        .join(safe_slug))
}

/// Resolve the full path to `SKILL.md` for a workspace skill.
pub fn resolve_skill_file_path(
    data_dir: &str,
    workspace_id: &str,
    slug: &str,
) -> Result<PathBuf, ApiError> {
    Ok(resolve_skill_dir(data_dir, workspace_id, slug)?.join(crate::constants::FILE_SKILL_MD))
}

/// Render an `agentskills.io`-compatible `SKILL.md` document with YAML frontmatter.
pub fn render_skill_markdown(
    slug: &str,
    name: &str,
    description: &str,
    triggers: &[String],
    workspace_id: &str,
    version: i64,
    updated_at: &str,
    body: &str,
) -> String {
    let escaped_name = serde_json::to_string(name).unwrap_or_else(|_| "\"skill\"".to_string());
    let escaped_desc = serde_json::to_string(description).unwrap_or_else(|_| "\"\"".to_string());
    let escaped_triggers = serde_json::to_string(triggers).unwrap_or_else(|_| "[]".to_string());
    let normalized_body = body.trim();
    format!(
        "---\nslug: {slug}\nname: {escaped_name}\ndescription: {escaped_desc}\ntriggers: {escaped_triggers}\nworkspace_id: {workspace_id}\nversion: {version}\nupdated_at: {updated_at}\n---\n\n{normalized_body}\n"
    )
}

/// Write `SKILL.md` atomically using a temporary sibling file and rename.
pub fn write_skill_markdown_atomic(path: &Path, markdown: &str) -> Result<(), ApiError> {
    let parent = path
        .parent()
        .ok_or_else(|| ApiError::Internal("Skill file path has no parent directory".to_string()))?;
    std::fs::create_dir_all(parent)?;

    let tmp_name = format!(".SKILL.md.tmp.{}", uuid::Uuid::new_v4());
    let tmp_path = parent.join(tmp_name);
    std::fs::write(&tmp_path, markdown.as_bytes())?;
    if let Err(err) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(ApiError::IoError(err));
    }
    Ok(())
}

/// Delete the skill directory under `$DATA_DIR/skills/<workspace_id>/<slug>/` if present.
pub fn delete_skill_dir(data_dir: &str, workspace_id: &str, slug: &str) -> Result<(), ApiError> {
    let dir = resolve_skill_dir(data_dir, workspace_id, slug)?;
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_skill_slug_and_path_validation() {
        assert_eq!(validate_skill_slug("login-check").unwrap(), "login-check");
        assert!(validate_skill_slug("../etc/passwd").is_err());
        assert!(validate_skill_slug("UpperCase").is_err());
        assert!(validate_skill_slug("-bad-prefix").is_err());
        assert!(validate_skill_slug("bad--double").is_err());
        assert!(validate_workspace_segment("ws_1/../../x").is_err());
    }

    #[test]
    fn test_atomic_write_and_delete_skill_md() {
        let tmp = std::env::temp_dir().join(format!("opn-skill-test-{}", uuid::Uuid::new_v4()));
        let data_dir = tmp.to_string_lossy().to_string();
        let file = resolve_skill_file_path(&data_dir, "ws_default", "proxy-audit").unwrap();
        let md = render_skill_markdown(
            "proxy-audit",
            "Proxy Audit",
            "Check SOCKS5 exit IP before launch.",
            &["proxy".to_string(), "audit".to_string()],
            "ws_default",
            1,
            "2026-12-15T00:00:00Z",
            "## Steps\n1. Run proxy probe.",
        );
        write_skill_markdown_atomic(&file, &md).unwrap();
        assert!(file.exists());
        let saved = std::fs::read_to_string(&file).unwrap();
        assert!(saved.contains("slug: proxy-audit"));
        assert!(saved.contains("## Steps"));

        delete_skill_dir(&data_dir, "ws_default", "proxy-audit").unwrap();
        assert!(!file.exists());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
