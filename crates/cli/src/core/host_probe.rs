//! Read-only host identity, Tailscale HTTPS auto-detection/setup, and terminal QR rendering.

use std::path::PathBuf;
use std::process::{Command, Stdio};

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

/// Resolves the `tailscale` executable, checking standard Windows install path
/// so a freshly installed binary works in the same shell without restarting.
pub fn find_tailscale_bin() -> Option<PathBuf> {
    if Command::new("tailscale")
        .arg("version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
    {
        return Some(PathBuf::from("tailscale"));
    }

    #[cfg(target_os = "windows")]
    {
        for candidate in [
            r"C:\Program Files\Tailscale\tailscale.exe",
            r"C:\Program Files (x86)\Tailscale\tailscale.exe",
        ] {
            let path = PathBuf::from(candidate);
            if path.is_file() {
                return Some(path);
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        let path = PathBuf::from("/Applications/Tailscale.app/Contents/MacOS/Tailscale");
        if path.is_file() {
            return Some(path);
        }
    }

    None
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
    let bin = find_tailscale_bin()?;
    let output = Command::new(bin).args(["status", "--json"]).output().ok()?;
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
    let Some(bin) = find_tailscale_bin() else {
        return false;
    };
    let Ok(output) = Command::new(bin)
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

/// Returns whether the `tailscale` CLI binary is installed on the host.
pub fn is_tailscale_installed() -> bool {
    find_tailscale_bin().is_some()
}

/// Selects the official Tailscale install command for the target OS.
pub fn tailscale_install_command(
    os: &str,
    has_brew: bool,
) -> Option<(&'static str, &'static [&'static str])> {
    match os {
        "windows" => Some((
            "winget",
            &[
                "install",
                "--id",
                "Tailscale.Tailscale",
                "-e",
                "--accept-source-agreements",
                "--accept-package-agreements",
            ],
        )),
        "macos" if has_brew => Some(("brew", &["install", "--cask", "tailscale"])),
        "linux" => Some((
            "sh",
            &["-c", "curl -fsSL https://tailscale.com/install.sh | sh"],
        )),
        _ => None,
    }
}

fn has_command(program: &str) -> bool {
    Command::new(program)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn run_step_streaming(
    program: &std::ffi::OsStr,
    args: &[&str],
    stdout_to_stderr: bool,
) -> Result<(), String> {
    let mut cmd = Command::new(program);
    cmd.args(args);
    if stdout_to_stderr {
        cmd.stdout(Stdio::from(std::io::stderr()));
    } else {
        cmd.stdout(Stdio::inherit());
    }
    cmd.stderr(Stdio::inherit());
    let status = cmd
        .status()
        .map_err(|e| format!("Failed to run {}: {e}", program.to_string_lossy()))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "{} exited with status {status}",
            program.to_string_lossy()
        ))
    }
}

/// Installs Tailscale using the official platform package manager/installer.
pub fn install_tailscale(stdout_to_stderr: bool) -> Result<(), String> {
    let os = std::env::consts::OS;
    let brew = os == "macos" && has_command("brew");
    let Some((program, args)) = tailscale_install_command(os, brew) else {
        return Err(format!(
            "Automatic Tailscale install is unavailable on '{os}'. Download from https://tailscale.com/download."
        ));
    };
    run_step_streaming(program.as_ref(), args, stdout_to_stderr)
}

/// Runs `tailscale up` streaming its login URL directly to the user.
pub fn run_tailscale_up(stdout_to_stderr: bool) -> Result<(), String> {
    let bin = find_tailscale_bin().ok_or_else(|| "Tailscale binary not found.".to_string())?;
    run_step_streaming(bin.as_os_str(), &["up"], stdout_to_stderr)
}

/// Runs `tailscale serve --bg http://127.0.0.1:<port>` so the gateway is served over private HTTPS.
pub fn enable_tailscale_serve(port: u16, stdout_to_stderr: bool) -> Result<(), String> {
    let bin = find_tailscale_bin().ok_or_else(|| "Tailscale binary not found.".to_string())?;
    let target = format!("http://127.0.0.1:{port}");
    run_step_streaming(
        bin.as_os_str(),
        &["serve", "--bg", &target],
        stdout_to_stderr,
    )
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
    fn tailscale_install_command_matches_supported_platforms() {
        let (win_prog, win_args) = tailscale_install_command("windows", false).unwrap();
        assert_eq!(win_prog, "winget");
        assert!(win_args.contains(&"Tailscale.Tailscale"));

        let (mac_prog, mac_args) = tailscale_install_command("macos", true).unwrap();
        assert_eq!(mac_prog, "brew");
        assert!(mac_args.contains(&"tailscale"));
        assert!(tailscale_install_command("macos", false).is_none());

        let (lin_prog, lin_args) = tailscale_install_command("linux", false).unwrap();
        assert_eq!(lin_prog, "sh");
        assert!(
            lin_args
                .iter()
                .any(|a| a.contains("tailscale.com/install.sh"))
        );
        assert!(tailscale_install_command("freebsd", false).is_none());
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
