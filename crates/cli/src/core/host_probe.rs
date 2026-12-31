//! Read-only host identity, Tailscale HTTPS auto-detection, and terminal QR rendering.

use std::process::Command;

use qrcode::QrCode;
use qrcode::render::unicode;

/// Returns the local machine hostname via `sysinfo`, falling back to `"operon-node"`.
pub fn detect_hostname() -> String {
    sysinfo::System::host_name()
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "operon-node".to_string())
}

/// Parses `Self.DNSName` from `tailscale status --json`, stripping any trailing dot.
pub fn parse_tailscale_dns_name(raw_json: &str) -> Option<String> {
    let parsed: serde_json::Value = serde_json::from_str(raw_json).ok()?;
    let dns = parsed
        .get("Self")
        .and_then(|s| s.get("DNSName"))
        .and_then(serde_json::Value::as_str)?;
    let trimmed = dns.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_ascii_lowercase())
    }
}

/// Detects the local Tailscale MagicDNS name (e.g. `pc-home.tail1234.ts.net`), if available.
pub fn detect_tailscale_dns_name() -> Option<String> {
    let output = Command::new("tailscale")
        .args(["status", "--json"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8(output.stdout).ok()?;
    parse_tailscale_dns_name(&stdout)
}

/// Checks whether `tailscale serve status --json` exposes `http://127.0.0.1:<port>` (or `localhost:<port>`).
pub fn parse_tailscale_serve_has_port(raw_json: &str, port: u16) -> bool {
    let port_suffix = format!(":{port}");
    let Ok(value) = serde_json::from_str::<serde_json::Value>(raw_json) else {
        return false;
    };
    let text = value.to_string();
    text.contains(&format!("127.0.0.1{port_suffix}"))
        || text.contains(&format!("localhost{port_suffix}"))
}

/// Returns true when Tailscale Serve is actively proxying the local gateway port over HTTPS.
pub fn is_tailscale_serve_configured(port: u16) -> bool {
    let Ok(output) = Command::new("tailscale")
        .args(["serve", "status", "--json"])
        .output()
    else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    let Ok(stdout) = String::from_utf8(output.stdout) else {
        return false;
    };
    parse_tailscale_serve_has_port(&stdout, port)
}

/// Returns whether the `tailscale` CLI binary is installed on PATH.
pub fn is_tailscale_installed() -> bool {
    Command::new("tailscale")
        .arg("version")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Renders a compact, scannable UTF-8 block QR code suitable for terminals.
pub fn render_terminal_qr(data: &str) -> Result<String, String> {
    let code = QrCode::new(data.as_bytes()).map_err(|e| e.to_string())?;
    let image = code
        .render::<unicode::Dense1x2>()
        .dark_color(unicode::Dense1x2::Light)
        .light_color(unicode::Dense1x2::Dark)
        .quiet_zone(true)
        .build();
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_tailscale_dns_name_trims_trailing_dot_and_ignores_empty() {
        let sample = r#"{"Self":{"DNSName":"PC-Home.tail1234.ts.net."}}"#;
        assert_eq!(
            parse_tailscale_dns_name(sample).as_deref(),
            Some("pc-home.tail1234.ts.net")
        );
        assert_eq!(parse_tailscale_dns_name(r#"{"Self":{"DNSName":""}}"#), None);
        assert_eq!(parse_tailscale_dns_name("invalid"), None);
    }

    #[test]
    fn parse_tailscale_serve_has_port_matches_loopback_proxy() {
        let sample =
            r#"{"Web":{"pc.ts.net:443":{"Handlers":{"/":{"Proxy":"http://127.0.0.1:8765"}}}}}"#;
        assert!(parse_tailscale_serve_has_port(sample, 8765));
        assert!(!parse_tailscale_serve_has_port(sample, 9999));
        assert!(!parse_tailscale_serve_has_port("{}", 8765));
    }

    #[test]
    fn render_terminal_qr_produces_multiline_unicode_blocks() {
        let qr = render_terminal_qr(
            "https://browser.tuquet.com/#nodeName=PC&gatewayUrl=https%3A%2F%2Fpc.ts.net&gatewayToken=opn_tok_123",
        )
        .expect("render qr");
        assert!(qr.lines().count() > 5);
        assert!(qr.contains('▀') || qr.contains('▄') || qr.contains('█'));
    }
}
