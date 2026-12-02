pub mod cloud;
pub mod cookies;
pub mod extension;
pub mod launcher;
pub mod profile;
pub mod proxy;
pub mod ps;
pub mod runtime;
pub mod stop;
pub mod verify;

pub use cloud::{handle_profile_cloud, handle_profile_pull, handle_profile_push};
pub use cookies::handle_cookies;
pub use extension::{handle_ext, setup_extension};
pub use launcher::launch_browser;
pub use profile::handle_profile;
pub use proxy::handle_proxy;
pub use ps::handle_ps;
pub use runtime::{handle_runtime, manage_config};
pub use stop::handle_stop;
pub use verify::verify_stealth_presentation;

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct DaemonBrowserEntry {
    pub id: String,
    pub name: String,
    pub is_online: bool,
    pub pid: Option<u32>,
    pub debugging_port: Option<u16>,
    pub ws_url: Option<String>,
    pub proxy: Option<String>,
}

pub(super) async fn active_daemon_base_url() -> Option<String> {
    let port = crate::commands::desk::resolve_daemon_port();
    if crate::commands::desk::is_daemon_healthy(port).await {
        Some(format!("http://127.0.0.1:{port}"))
    } else {
        None
    }
}

pub(super) fn daemon_http_client(timeout_secs: u64) -> Result<reqwest::Client, reqwest::Error> {
    let mut headers = reqwest::header::HeaderMap::new();
    if let Some(token) = crate::core::daemon_auth::read_local_daemon_token()
        && let Ok(val) = reqwest::header::HeaderValue::from_str(&format!("Bearer {token}"))
    {
        headers.insert(reqwest::header::AUTHORIZATION, val);
    }
    reqwest::Client::builder()
        .default_headers(headers)
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .build()
}

pub(super) async fn fetch_daemon_browsers(
    base_url: &str,
) -> Result<Vec<DaemonBrowserEntry>, Box<dyn std::error::Error>> {
    let client = daemon_http_client(5)?;
    let resp = client
        .get(format!("{base_url}/api/v1/browsers"))
        .send()
        .await?;
    if !resp.status().is_success() {
        return Err(format!("Daemon returned HTTP {} listing browsers", resp.status()).into());
    }
    Ok(resp.json::<Vec<DaemonBrowserEntry>>().await?)
}

pub(super) fn resolve_daemon_browser<'a>(
    entries: &'a [DaemonBrowserEntry],
    query: &str,
) -> Option<&'a DaemonBrowserEntry> {
    entries
        .iter()
        .find(|e| e.id == query)
        .or_else(|| entries.iter().find(|e| e.name.eq_ignore_ascii_case(query)))
}

use crate::cli::BrowserCommands;

pub async fn handle(command: BrowserCommands) -> Result<(), Box<dyn std::error::Error>> {
    match command {
        BrowserCommands::Ext {
            command: ext_subcmd,
            browser,
            extension_path,
        } => handle_ext(ext_subcmd, &browser, extension_path).await,
        BrowserCommands::Launch {
            target,
            url,
            cdp,
            port,
            foreground,
            headless,
            detach,
            proxy,
            mode,
            no_cdp,
            force,
            skip_proxy_check,
            json,
        } => {
            let (effective_profile, effective_url) = match (target, url) {
                (Some(t), Some(u)) => (t, Some(u)),
                (Some(t), None) => {
                    if t.starts_with("http://")
                        || t.starts_with("https://")
                        || t.starts_with("about:")
                        || t.starts_with("chrome://")
                        || t.starts_with("file://")
                    {
                        ("default".to_string(), Some(t))
                    } else {
                        (t, None)
                    }
                }
                (None, Some(u)) => ("default".to_string(), Some(u)),
                (None, None) => ("default".to_string(), None),
            };

            launch_browser(
                effective_profile,
                cdp,
                port,
                foreground,
                headless,
                effective_url,
                detach,
                proxy,
                mode,
                no_cdp,
                force,
                skip_proxy_check,
                json,
            )
            .await
        }
        BrowserCommands::Cookies { command } => handle_cookies(command).await,
        BrowserCommands::Ps { format } => handle_ps(format.resolve()).await,
        BrowserCommands::Stop {
            profile,
            all,
            force,
        } => handle_stop(profile, all, force).await,
        BrowserCommands::Verify {
            url,
            headless,
            timeout,
        } => verify_stealth_presentation(url, headless, timeout).await,
        BrowserCommands::Profile { command } => handle_profile(command).await,
        cmd => runtime::handle_runtime(cmd).await,
    }
}

pub async fn handle_interactive() -> Result<(), Box<dyn std::error::Error>> {
    use crate::ui::prompt::{ClackOption, clack_cancel, clack_intro, clack_select};

    if !crate::ui::is_interactive_tty() {
        return handle(BrowserCommands::Status {
            format: crate::ui::FormatArgs {
                json: true,
                ..Default::default()
            },
        })
        .await;
    }

    clack_intro("opn browser", "Antidetect Browser Hub");

    let options = vec![
        ClackOption::new(
            "Browser Engine Status",
            "Inspect active Chromium runtime & profile count",
            "status",
        ),
        ClackOption::new(
            "Manage Browser Profiles",
            "List, create, or inspect antidetect profiles",
            "profile",
        ),
        ClackOption::new(
            "Launch Stealth Browser",
            "Start Chromium with an antidetect profile",
            "launch",
        ),
        ClackOption::new(
            "Running Browser Processes",
            "View active browser instances & CDP ports",
            "ps",
        ),
        ClackOption::new(
            "Installed Chromium Runtimes",
            "List downloaded Chromium versions in ~/.operon/browser/runtimes/",
            "list",
        ),
    ];

    let Some(idx) = clack_select("Select browser operation:", &options, 0, 6)? else {
        clack_cancel("Browser hub closed.");
        return Ok(());
    };

    match idx {
        0 => {
            handle(BrowserCommands::Status {
                format: crate::ui::FormatArgs::default(),
            })
            .await
        }
        1 => handle_profile(None).await,
        2 => {
            handle(BrowserCommands::Launch {
                target: None,
                url: None,
                cdp: false,
                port: 9222,
                foreground: false,
                headless: false,
                detach: false,
                proxy: None,
                mode: "stealth".to_string(),
                no_cdp: false,
                force: false,
                skip_proxy_check: false,
                json: false,
            })
            .await
        }
        3 => {
            handle(BrowserCommands::Ps {
                format: crate::ui::FormatArgs::default(),
            })
            .await
        }
        4 => {
            handle(BrowserCommands::List {
                format: crate::ui::FormatArgs::default(),
            })
            .await
        }
        _ => Ok(()),
    }
}
