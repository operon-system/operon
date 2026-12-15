/// Clean minimal hero without heavy ASCII art
pub fn render_hero(
    version: &str,
    local_status: &str,
    gateway_status: &str,
    browser_status: &str,
) -> String {
    format!(
        "opn v{version} — Local-First Antidetect Browser Core & CDP Runtime\n  {local_status}  {gateway_status}  {browser_status}\n"
    )
}

/// Clean 1-line update notification
pub fn render_update_banner(current: &str, latest: &str) -> String {
    format!("🔔 Update available: v{current} → v{latest} (run `opn update`)")
}
