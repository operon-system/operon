//! Zero-arg Easy Pair (`opn setup`) and actionable host diagnostics (`opn doctor`).

use clap::Args;
use serde::Serialize;

use crate::commands::gateway::{EnrollDeviceOptions, create_enrollment_in_db};
use crate::config::AppConfig;
use crate::core::gateway_auth::read_local_gateway_token;
use crate::core::host_probe::{
    detect_hostname, detect_tailscale_dns_name, is_tailscale_installed,
    is_tailscale_serve_configured, render_terminal_qr,
};
use crate::infrastructure::db::open_persistent_db;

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

/// Zero-arg Easy Pair flow: auto-detects hostname & Tailscale HTTPS, issues a
/// revocable `opn_tok_...`, and prints a scannable QR code + 1-click browser link.
pub fn run_setup(args: SetupArgs) -> Result<(), Box<dyn std::error::Error>> {
    let config = AppConfig::load();
    let hostname = detect_hostname();
    let ts_dns = detect_tailscale_dns_name();
    let ts_served = ts_dns.is_some() && is_tailscale_serve_configured(config.server_port);

    let name = args
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or(hostname);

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
    let as_json = args.format.resolve().is_json();

    if args.allow_insecure_http && normalized_url.starts_with("http://") {
        eprintln!(
            "Warning: enrolling insecure HTTP origin ({normalized_url}). Bearer tokens are sent unencrypted."
        );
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
                "tailscaleAutoDetected": using_tailscale,
                "enrollmentUrl": enroll_url,
            }))?
        );
    } else {
        println!("Operon Easy Pair ready");
        println!("  Workstation:  {}", record.name);
        println!("  Gateway URL:  {normalized_url}");
        println!("  Token prefix: {}", record.token_prefix);
        println!(
            "  Expires at:   {}",
            record.expires_at.as_deref().unwrap_or("never")
        );
        if !args.no_qr {
            match render_terminal_qr(&enroll_url) {
                Ok(qr) => println!("\n{qr}\n"),
                Err(err) => eprintln!("(Could not render terminal QR: {err})"),
            }
        }
        println!("Pairing link:\n  {enroll_url}");
        if !using_tailscale && normalized_url.starts_with("http://127.0.0.1:") {
            if ts_dns.is_some() {
                println!(
                    "Tip (remote access): tailscale serve --bg http://127.0.0.1:{}",
                    config.server_port
                );
            } else {
                println!("Tip: install Tailscale for zero-config HTTPS access from other devices.");
            }
        }
        println!("Revoke later:   opn gateway revoke {}", record.id);
    }

    if args.open {
        crate::commands::desk::open_in_system_browser(&enroll_url)?;
    }

    Ok(())
}

pub fn has_doctor_failures(checks: &[DoctorCheck]) -> bool {
    checks.iter().any(|c| c.status == "fail")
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
            detail: "Not installed (optional, only needed for cross-device remote access)"
                .to_string(),
            fix: None,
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

    let ok = !has_doctor_failures(&checks);
    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "ok": ok,
                "hostname": detect_hostname(),
                "checks": checks,
            }))?
        );
    } else {
        println!("Operon Doctor — {}", detect_hostname());
        for (idx, check) in checks.iter().enumerate() {
            let tag = match check.status {
                "ok" => "[OK]  ",
                "warn" => "[WARN]",
                _ => "[FAIL]",
            };
            println!("  {}. {tag} {:<16} {}", idx + 1, check.label, check.detail);
            if let Some(ref fix) = check.fix {
                println!("            fix: {fix}");
            }
        }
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
}
