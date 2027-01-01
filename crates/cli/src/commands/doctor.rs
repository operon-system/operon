//! Zero-arg Easy Pair (`opn setup`) and actionable host diagnostics (`opn doctor`).

use std::io::{self, IsTerminal};

use clap::Args;
use serde::Serialize;

use crate::commands::gateway::{EnrollDeviceOptions, create_enrollment_in_db};
use crate::config::AppConfig;
use crate::core::gateway_auth::read_local_gateway_token;
use crate::core::host_probe::{
    detect_hostname, detect_tailscale_dns_name, enable_tailscale_serve, install_tailscale,
    is_tailscale_installed, is_tailscale_serve_configured, render_terminal_qr, run_tailscale_up,
};
use crate::infrastructure::db::open_persistent_db;
use crate::ui::prompt::{
    ClackSpinner, clack_block, clack_confirm, clack_intro, clack_note, clack_outro,
    clack_step_info, clack_step_ok, clack_step_warn, is_interactive_tty, prompt_symbols,
};

#[derive(Args, Debug, Clone)]
pub struct SetupArgs {
    /// Display name for this workstation (auto-detected from OS hostname when omitted)
    #[arg(short = 'n', long)]
    pub name: Option<String>,

    /// Origin URL of this gateway (auto-detects Tailscale HTTPS if served, else local loopback)
    #[arg(short = 'u', long)]
    pub url: Option<String>,

    /// Token lifetime in days (1-3650)
    #[arg(long, default_value_t = 90)]
    pub expires_days: u32,

    /// Standalone browser console origin URL
    #[arg(long, default_value = "https://browser.tuquet.com")]
    pub web_url: String,

    /// Explicitly allow non-loopback http:// URLs (exposes Bearer tokens in transit)
    #[arg(long)]
    pub allow_insecure_http: bool,

    /// Skip Tailscale auto-install/login/serve and fall back to loopback or --url
    #[arg(long)]
    pub no_tailscale: bool,

    /// Automatically accept Tailscale install, login, and HTTPS serve steps without prompting
    #[arg(short = 'y', long)]
    pub yes: bool,

    /// Open the generated enrollment link immediately in the system browser
    #[arg(long)]
    pub open: bool,

    /// Skip printing the terminal QR code
    #[arg(long)]
    pub no_qr: bool,

    #[command(flatten)]
    pub format: crate::ui::FormatArgs,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DoctorCheck {
    pub id: &'static str,
    pub label: &'static str,
    pub status: &'static str, // "ok" | "warn" | "fail"
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<String>,
}

/// Resolves the best pairing gateway URL when `--url` is omitted.
pub fn resolve_setup_gateway_url(
    port: u16,
    dns_name: Option<&str>,
    served: bool,
) -> (String, bool) {
    if served && let Some(dns) = dns_name {
        return (format!("https://{dns}"), true);
    }
    (format!("http://127.0.0.1:{port}"), false)
}

/// Returns whether `opn setup` should run the guided Tailscale auto-setup flow.
pub fn should_attempt_tailscale(has_explicit_url: bool, no_tailscale: bool) -> bool {
    !has_explicit_url && !no_tailscale
}

fn setup_info(as_json: bool, msg: &str) {
    if as_json {
        eprintln!("[INFO] {msg}");
    } else {
        clack_step_info(msg);
    }
}

fn setup_ok(as_json: bool, msg: &str) {
    if as_json {
        eprintln!("[OK] {msg}");
    } else {
        clack_step_ok(msg);
    }
}

/// Runs a streaming external command between visual boundaries so raw tool output
/// (`winget`, `curl`, `tailscale`) stays clearly separated from the Clack rail.
fn run_bounded_step<F>(as_json: bool, label: &str, f: F) -> Result<(), String>
where
    F: FnOnce() -> Result<(), String>,
{
    setup_info(as_json, label);
    let show_rule = !as_json && io::stdout().is_terminal();
    if show_rule {
        let sym = prompt_symbols();
        println!("  \x1b[90m{}\x1b[0m", sym.horiz.repeat(52));
    }
    let result = f();
    if show_rule {
        let sym = prompt_symbols();
        println!("  \x1b[90m{}\x1b[0m", sym.horiz.repeat(52));
        println!("  \x1b[90m{}\x1b[0m", sym.bar);
    }
    result
}

/// Ensures Tailscale is installed, signed in, and serving `port` over HTTPS when requested.
fn ensure_tailscale_https(
    port: u16,
    yes: bool,
    as_json: bool,
) -> Result<(Option<String>, bool), Box<dyn std::error::Error>> {
    let interactive = !as_json && is_interactive_tty();
    let allow_auto = yes || interactive;

    if !is_tailscale_installed() {
        let should_install = yes
            || (interactive
                && clack_confirm(
                    "Install Tailscale for phone / cross-device HTTPS access?",
                    true,
                )?
                .unwrap_or(false));
        if should_install {
            match run_bounded_step(as_json, "Installing Tailscale (official installer)", || {
                install_tailscale(as_json)
            }) {
                Ok(()) => setup_ok(as_json, "Tailscale installed."),
                Err(err) => clack_step_warn(format!(
                    "Could not install Tailscale automatically: {err}. Continuing with loopback."
                )),
            }
        } else if !as_json && !interactive {
            setup_info(
                false,
                "Tailscale not installed (pass --yes to auto-install, or --no-tailscale for loopback only).",
            );
        }
    }

    if !is_tailscale_installed() {
        return Ok((None, false));
    }

    let ts_spinner = (!as_json).then(|| ClackSpinner::start("Checking Tailscale status..."));
    let mut ts_dns = detect_tailscale_dns_name();
    if let Some(spinner) = ts_spinner {
        if let Some(ref dns) = ts_dns {
            spinner.finish(format!("Tailscale connected ({dns})"));
        } else {
            spinner.clear();
        }
    }

    if ts_dns.is_none() {
        let should_login = yes
            || (interactive
                && clack_confirm("Sign in to Tailscale now (opens browser)?", true)?
                    .unwrap_or(false));
        if should_login {
            match run_bounded_step(
                as_json,
                "Starting Tailscale sign-in (`tailscale up`)",
                || run_tailscale_up(as_json),
            ) {
                Ok(()) => {
                    ts_dns = detect_tailscale_dns_name();
                    if let Some(ref dns) = ts_dns {
                        setup_ok(as_json, &format!("Tailscale connected ({dns})"));
                    }
                }
                Err(err) => clack_step_warn(format!(
                    "Tailscale sign-in did not complete: {err}. Continuing with loopback."
                )),
            }
        }
    }

    let mut ts_served = ts_dns.is_some() && is_tailscale_serve_configured(port);
    if ts_dns.is_some() && !ts_served && allow_auto {
        let label = format!("Enabling Tailscale HTTPS proxy for port {port}");
        match run_bounded_step(as_json, &label, || enable_tailscale_serve(port, as_json)) {
            Ok(()) => {
                ts_served = is_tailscale_serve_configured(port);
                if ts_served {
                    setup_ok(as_json, "Tailscale HTTPS proxy enabled");
                }
            }
            Err(err) => clack_step_warn(format!(
                "Could not enable Tailscale Serve automatically: {err}. If prompted, approve HTTPS in Tailscale admin and re-run `opn setup`."
            )),
        }
    }

    Ok((ts_dns, ts_served))
}

fn print_pairing_link(url: &str) {
    if io::stdout().is_terminal() {
        let sym = prompt_symbols();
        println!("  \x1b[90m{}\x1b[0m  \x1b[1mPairing link\x1b[0m", sym.bar);
        println!("  \x1b[90m{}\x1b[0m  \x1b[36m{url}\x1b[0m", sym.bar);
        println!("  \x1b[90m{}\x1b[0m", sym.bar);
    } else {
        println!("Pairing link: {url}");
    }
}

async fn ensure_local_gateway_for_setup(port: u16, yes: bool, as_json: bool) -> bool {
    if probe_gateway_health(port).await {
        setup_ok(
            as_json,
            &format!("Local gateway healthy (127.0.0.1:{port})"),
        );
        return true;
    }

    let interactive = !as_json && is_interactive_tty();
    let should_start = yes
        || (interactive
            && clack_confirm(
                &format!("Local gateway on port {port} is offline. Start it now?"),
                true,
            )
            .ok()
            .flatten()
            .unwrap_or(false));

    if !should_start {
        if !as_json {
            clack_step_warn(
                "Local gateway is offline — start it with `opn gateway start -d` before scanning.",
            );
        }
        return false;
    }

    let spinner =
        (!as_json).then(|| ClackSpinner::start(format!("Starting gateway on 127.0.0.1:{port}...")));
    let spawn_res = std::env::current_exe().and_then(|exe| {
        let mut cmd = std::process::Command::new(exe);
        cmd.args([
            "gateway",
            "start",
            "-H",
            "127.0.0.1",
            "-p",
            &port.to_string(),
            "-d",
        ])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x08000000;
            const DETACHED_PROCESS: u32 = 0x00000008;
            cmd.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
        }
        cmd.spawn()
    });

    if let Err(err) = spawn_res {
        if let Some(sp) = spinner {
            sp.clear();
        }
        clack_step_warn(format!(
            "Failed to start gateway automatically: {err}. Run `opn gateway start -d`."
        ));
        return false;
    }

    for _ in 0..10 {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        if probe_gateway_health(port).await {
            if let Some(sp) = spinner {
                sp.finish(format!("Local gateway started (127.0.0.1:{port})"));
            } else {
                eprintln!("[OK] Local gateway started (127.0.0.1:{port})");
            }
            return true;
        }
    }

    if let Some(sp) = spinner {
        sp.clear();
    }
    clack_step_warn(format!(
        "Gateway spawned on 127.0.0.1:{port}, but health check timed out. Inspect with `opn gateway status`."
    ));
    false
}

/// Zero-arg Easy Pair flow: sets up Tailscale HTTPS by default (unless `--no-tailscale`
/// or `--url` is passed), verifies/starts the local gateway, issues a revocable
/// `opn_tok_...`, and prints a scannable QR code.
pub async fn run_setup(args: SetupArgs) -> Result<(), Box<dyn std::error::Error>> {
    let config = AppConfig::load();
    let hostname = detect_hostname();
    let as_json = args.format.resolve().is_json();

    let name = args
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or(hostname);

    if !as_json {
        clack_intro("OPN", &format!("Easy Pair · {name}"));
    }

    let gateway_healthy = if args.url.is_none() {
        Some(ensure_local_gateway_for_setup(config.server_port, args.yes, as_json).await)
    } else {
        None
    };

    let (ts_dns, ts_served) = if should_attempt_tailscale(args.url.is_some(), args.no_tailscale) {
        ensure_tailscale_https(config.server_port, args.yes, as_json)?
    } else {
        let dns = detect_tailscale_dns_name();
        let served = dns.is_some() && is_tailscale_serve_configured(config.server_port);
        (dns, served)
    };

    let (gateway_url, using_tailscale) = match args.url {
        Some(explicit) => (explicit, false),
        None => resolve_setup_gateway_url(config.server_port, ts_dns.as_deref(), ts_served),
    };

    let opts = EnrollDeviceOptions {
        allow_insecure_http: args.allow_insecure_http,
        expires_days: args.expires_days,
        name,
        url: gateway_url,
        web_url: args.web_url,
    };
    let (record, normalized_url, enroll_url) = create_enrollment_in_db(&config.data_dir, &opts)?;

    if args.allow_insecure_http && normalized_url.starts_with("http://") {
        clack_step_warn(format!(
            "Enrolling insecure HTTP origin ({normalized_url}). Bearer tokens are sent unencrypted."
        ));
    }

    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "id": record.id,
                "name": record.name,
                "tokenPrefix": record.token_prefix,
                "expiresAt": record.expires_at,
                "gatewayUrl": normalized_url,
                "gatewayHealthy": gateway_healthy,
                "tailscaleAutoDetected": using_tailscale,
                "enrollmentUrl": enroll_url,
            }))?
        );
    } else {
        let expires = record.expires_at.as_deref().unwrap_or("never");
        clack_note(
            "Workstation paired",
            &[
                format!("Workstation:  {}", record.name),
                format!("Gateway URL:  {normalized_url}"),
                format!("Token prefix: {}", record.token_prefix),
                format!("Expires at:   {expires}"),
                format!("Revoke later: opn gateway revoke {}", record.id),
            ],
        );
        if !args.no_qr {
            match render_terminal_qr(&enroll_url) {
                Ok(qr) => clack_block(&qr),
                Err(err) => clack_step_warn(format!("Could not render terminal QR: {err}")),
            }
        }
        print_pairing_link(&enroll_url);
        if gateway_healthy == Some(false) {
            clack_step_info("Gateway is offline — run `opn gateway start -d` before scanning.");
        }
        if using_tailscale {
            clack_step_ok("Scan with your phone camera (Tailscale HTTPS ready)");
        } else if normalized_url.starts_with("http://127.0.0.1:") {
            if ts_dns.is_some() {
                clack_step_info(format!(
                    "Loopback only — works on this PC. Enable phone QR access: tailscale serve --bg http://127.0.0.1:{}",
                    config.server_port
                ));
            } else {
                clack_step_info(
                    "Loopback only — works on this PC. Re-run `opn setup` with Tailscale for phone QR scanning.",
                );
            }
        }
        if args.open {
            clack_outro("Opening pairing link in your browser.");
        } else if gateway_healthy == Some(false) {
            clack_outro("Pairing link created — start gateway before scanning.");
        } else {
            clack_outro("Ready to pair.");
        }
    }

    if args.open {
        crate::commands::desk::open_in_system_browser(&enroll_url)?;
    }

    Ok(())
}

pub fn has_doctor_failures(checks: &[DoctorCheck]) -> bool {
    checks.iter().any(|c| c.status == "fail")
}

/// Summarizes `(ok, warn, fail, first_fix)` for the `opn doctor` footer, prioritizing failures.
pub fn doctor_summary(checks: &[DoctorCheck]) -> (usize, usize, usize, Option<&str>) {
    let mut ok = 0usize;
    let mut warn = 0usize;
    let mut fail = 0usize;
    let mut first_fail_fix = None;
    let mut first_warn_fix = None;
    for check in checks {
        match check.status {
            "ok" => ok += 1,
            "warn" => {
                warn += 1;
                if first_warn_fix.is_none() {
                    first_warn_fix = check.fix.as_deref();
                }
            }
            _ => {
                fail += 1;
                if first_fail_fix.is_none() {
                    first_fail_fix = check.fix.as_deref();
                }
            }
        }
    }
    (ok, warn, fail, first_fail_fix.or(first_warn_fix))
}

fn print_doctor_section(title: &str) {
    if io::stdout().is_terminal() {
        let sym = prompt_symbols();
        println!(
            "  \x1b[36m{}\x1b[0m  \x1b[1;97m{title}\x1b[0m",
            sym.step_active
        );
    } else {
        println!("[{title}]");
    }
}

fn print_doctor_check(check: &DoctorCheck) {
    if io::stdout().is_terminal() {
        let sym = prompt_symbols();
        let (glyph, color) = match check.status {
            "ok" => (sym.step_submit, "\x1b[32m"),
            "warn" => (sym.step_warn, "\x1b[33m"),
            _ => (sym.step_cancel, "\x1b[31m"),
        };
        println!(
            "  \x1b[90m{}\x1b[0m  {color}{glyph}\x1b[0m {:<16} {}",
            sym.bar, check.label, check.detail
        );
        if let Some(ref fix) = check.fix {
            println!(
                "  \x1b[90m{}\x1b[0m      \x1b[90mfix:\x1b[0m {fix}",
                sym.bar
            );
        }
    } else {
        let tag = match check.status {
            "ok" => "[OK]  ",
            "warn" => "[WARN]",
            _ => "[FAIL]",
        };
        println!("  {tag} {:<16} {}", check.label, check.detail);
        if let Some(ref fix) = check.fix {
            println!("         fix: {fix}");
        }
    }
}

async fn probe_gateway_health(port: u16) -> bool {
    let Ok(client) = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(800))
        .build()
    else {
        return false;
    };
    let url = format!("http://127.0.0.1:{port}/api/v1/health");
    client
        .get(url)
        .send()
        .await
        .is_ok_and(|res| res.status().is_success())
}

/// Runs 5 fast local-only readiness checks with numbered fix commands.
pub async fn run_doctor(as_json: bool) -> Result<(), Box<dyn std::error::Error>> {
    let config = AppConfig::load();
    let hostname = detect_hostname();
    let spinner = (!as_json).then(|| ClackSpinner::start("Running local diagnostics..."));
    let mut checks = Vec::with_capacity(5);

    // 1. Gateway health
    let healthy = probe_gateway_health(config.server_port).await;
    checks.push(DoctorCheck {
        id: "gateway",
        label: "Local gateway",
        status: if healthy { "ok" } else { "fail" },
        detail: if healthy {
            format!("Healthy on http://127.0.0.1:{}", config.server_port)
        } else {
            format!("Unreachable on http://127.0.0.1:{}", config.server_port)
        },
        fix: if healthy {
            None
        } else {
            Some("opn gateway start -d".to_string())
        },
    });

    // 2. Local gateway.token
    let has_local_token = read_local_gateway_token().is_some();
    checks.push(DoctorCheck {
        id: "gateway_token",
        label: "Loopback token",
        status: if has_local_token { "ok" } else { "warn" },
        detail: if has_local_token {
            "gateway.token readable".to_string()
        } else {
            "gateway.token not found yet".to_string()
        },
        fix: if has_local_token {
            None
        } else {
            Some("opn gateway restart -d".to_string())
        },
    });

    // 3. Revocable access tokens
    let token_check =
        match open_persistent_db(&config.data_dir).and_then(|db| db.access_tokens().list()) {
            Ok(items) => {
                let active = items.iter().filter(|t| t.status == "active").count();
                let inactive = items.len().saturating_sub(active);
                DoctorCheck {
                    id: "access_tokens",
                    label: "Access tokens",
                    status: if active > 0 { "ok" } else { "warn" },
                    detail: format!("{active} active, {inactive} expired/revoked"),
                    fix: if active > 0 {
                        None
                    } else {
                        Some("opn setup".to_string())
                    },
                }
            }
            Err(err) => DoctorCheck {
                id: "access_tokens",
                label: "Access tokens",
                status: "fail",
                detail: format!("Database error: {err}"),
                fix: Some("opn gateway status".to_string()),
            },
        };
    checks.push(token_check);

    // 4. Tailscale HTTPS (optional for remote workstations)
    let ts_installed = is_tailscale_installed();
    let ts_dns = if ts_installed {
        detect_tailscale_dns_name()
    } else {
        None
    };
    let ts_served = ts_dns.is_some() && is_tailscale_serve_configured(config.server_port);
    let ts_check = match (ts_installed, ts_dns, ts_served) {
        (true, Some(dns), true) => DoctorCheck {
            id: "tailscale",
            label: "Tailscale HTTPS",
            status: "ok",
            detail: format!("Serving https://{dns}"),
            fix: None,
        },
        (true, Some(dns), false) => DoctorCheck {
            id: "tailscale",
            label: "Tailscale HTTPS",
            status: "warn",
            detail: format!(
                "Connected ({dns}), but port {} is not served",
                config.server_port
            ),
            fix: Some(format!(
                "tailscale serve --bg http://127.0.0.1:{}",
                config.server_port
            )),
        },
        (true, None, _) => DoctorCheck {
            id: "tailscale",
            label: "Tailscale HTTPS",
            status: "warn",
            detail: "Tailscale installed but not signed in".to_string(),
            fix: Some("tailscale up".to_string()),
        },
        (false, _, _) => DoctorCheck {
            id: "tailscale",
            label: "Tailscale HTTPS",
            status: "warn",
            detail: "Not installed (run `opn setup` for phone / cross-device HTTPS access)"
                .to_string(),
            fix: Some("opn setup".to_string()),
        },
    };
    checks.push(ts_check);

    // 5. Chromium driver
    let runtime = crate::core::browser::resolver::get_runtime_status();
    checks.push(DoctorCheck {
        id: "browser_runtime",
        label: "Browser driver",
        status: if runtime.installed { "ok" } else { "warn" },
        detail: if runtime.installed {
            format!("Installed ({})", runtime.pinned_version)
        } else {
            "Not installed yet".to_string()
        },
        fix: if runtime.installed {
            None
        } else {
            Some("opn browser install".to_string())
        },
    });

    if let Some(spinner) = spinner {
        spinner.clear();
    }

    let ok = !has_doctor_failures(&checks);
    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "ok": ok,
                "hostname": hostname,
                "checks": checks,
            }))?
        );
    } else {
        let groups: [(&str, &[&str]); 3] = [
            ("Gateway", &["gateway", "gateway_token", "access_tokens"]),
            ("Remote Access", &["tailscale"]),
            ("Runtime", &["browser_runtime"]),
        ];
        clack_intro("OPN", &format!("Doctor · {hostname}"));
        for (title, ids) in groups {
            print_doctor_section(title);
            for check in checks.iter().filter(|c| ids.contains(&c.id)) {
                print_doctor_check(check);
            }
        }
        let (ok_count, warn_count, fail_count, first_fix) = doctor_summary(&checks);
        let summary = if warn_count == 0 && fail_count == 0 {
            format!("All {ok_count} checks passed")
        } else if let Some(fix) = first_fix {
            format!("{ok_count} ok · {warn_count} warn · {fail_count} fail — next: {fix}")
        } else {
            format!("{ok_count} ok · {warn_count} warn · {fail_count} fail")
        };
        clack_outro(&summary);
    }

    if !ok {
        std::process::exit(1);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_setup_gateway_url_prefers_served_tailscale_dns() {
        assert_eq!(
            resolve_setup_gateway_url(8765, Some("pc.ts.net"), true),
            ("https://pc.ts.net".to_string(), true)
        );
        assert_eq!(
            resolve_setup_gateway_url(8765, Some("pc.ts.net"), false),
            ("http://127.0.0.1:8765".to_string(), false)
        );
        assert_eq!(
            resolve_setup_gateway_url(9000, None, false),
            ("http://127.0.0.1:9000".to_string(), false)
        );
    }

    #[test]
    fn should_attempt_tailscale_skips_explicit_url_or_opt_out() {
        assert!(should_attempt_tailscale(false, false));
        assert!(!should_attempt_tailscale(true, false));
        assert!(!should_attempt_tailscale(false, true));
        assert!(!should_attempt_tailscale(true, true));
    }

    #[test]
    fn has_doctor_failures_only_flags_fail_status() {
        let warn_only = vec![DoctorCheck {
            id: "tailscale",
            label: "Tailscale HTTPS",
            status: "warn",
            detail: "optional".to_string(),
            fix: None,
        }];
        assert!(!has_doctor_failures(&warn_only));

        let with_fail = vec![DoctorCheck {
            id: "gateway",
            label: "Local gateway",
            status: "fail",
            detail: "down".to_string(),
            fix: Some("opn gateway start -d".to_string()),
        }];
        assert!(has_doctor_failures(&with_fail));
    }

    #[test]
    fn doctor_summary_counts_and_prioritizes_fail_fix() {
        let checks = vec![
            DoctorCheck {
                id: "tailscale",
                label: "Tailscale HTTPS",
                status: "warn",
                detail: "missing".to_string(),
                fix: Some("opn setup".to_string()),
            },
            DoctorCheck {
                id: "gateway",
                label: "Local gateway",
                status: "fail",
                detail: "down".to_string(),
                fix: Some("opn gateway start -d".to_string()),
            },
            DoctorCheck {
                id: "browser_runtime",
                label: "Browser driver",
                status: "ok",
                detail: "ready".to_string(),
                fix: None,
            },
        ];
        assert_eq!(
            doctor_summary(&checks),
            (1, 1, 1, Some("opn gateway start -d"))
        );
    }
}
