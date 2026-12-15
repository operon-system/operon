pub mod control;
pub mod cookies;
pub mod extension;
pub mod launcher;
pub mod profile;
pub mod proxy;
pub mod ps;
pub mod runtime;
pub mod stop;
pub mod verify;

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
pub(super) struct GatewayBrowserEntry {
    pub id: String,
    pub name: String,
    pub is_running: bool,
    pub pid: Option<u32>,
    pub debugging_port: Option<u16>,
    pub ws_url: Option<String>,
    pub proxy: Option<String>,
}

pub(crate) async fn active_gateway_base_url() -> Option<String> {
    let port = crate::commands::desk::resolve_gateway_port();
    if crate::commands::desk::is_gateway_healthy(port).await {
        Some(format!("http://127.0.0.1:{port}"))
    } else {
        None
    }
}

pub(crate) fn gateway_http_client(timeout_secs: u64) -> Result<reqwest::Client, reqwest::Error> {
    let mut headers = reqwest::header::HeaderMap::new();
    if let Some(token) = crate::core::gateway_auth::read_local_gateway_token()
        && let Ok(val) = reqwest::header::HeaderValue::from_str(&format!("Bearer {token}"))
    {
        headers.insert(reqwest::header::AUTHORIZATION, val);
    }
    reqwest::Client::builder()
        .default_headers(headers)
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .build()
}

pub(crate) fn encode_query_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for byte in raw.as_bytes() {
        let ch = *byte as char;
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '~') {
            out.push(ch);
        } else {
            out.push_str(&format!("%{:02X}", byte));
        }
    }
    out
}

pub(crate) async fn gateway_request_json(
    base_url: &str,
    timeout_secs: u64,
    method: reqwest::Method,
    path: &str,
    body: Option<serde_json::Value>,
) -> Result<serde_json::Value, String> {
    let client = gateway_http_client(timeout_secs).map_err(|e| e.to_string())?;
    let url = format!("{base_url}{path}");
    let mut req = client.request(method, &url);
    if let Some(payload) = body {
        req = req.json(&payload);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("Gateway request failed: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(format!("HTTP {}: {}", status.as_u16(), text));
    }
    if text.trim().is_empty() {
        return Ok(serde_json::json!({ "status": "success" }));
    }
    serde_json::from_str::<serde_json::Value>(&text)
        .map_err(|e| format!("Invalid JSON response from gateway: {e}"))
}

pub(super) async fn fetch_gateway_browsers(
    base_url: &str,
) -> Result<Vec<GatewayBrowserEntry>, Box<dyn std::error::Error>> {
    let client = gateway_http_client(5)?;
    let resp = client
        .get(format!("{base_url}/api/v1/browsers"))
        .send()
        .await?;
    if !resp.status().is_success() {
        return Err(format!("Gateway returned HTTP {} listing browsers", resp.status()).into());
    }
    Ok(resp.json::<Vec<GatewayBrowserEntry>>().await?)
}

pub(super) fn resolve_gateway_browser<'a>(
    entries: &'a [GatewayBrowserEntry],
    query: &str,
) -> Option<&'a GatewayBrowserEntry> {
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
        BrowserCommands::Focus { profile } => Ok(control::handle_focus(profile).await?),
        BrowserCommands::Tile {
            ids,
            minimize,
            columns,
            rows,
        } => Ok(control::handle_tile(ids, minimize, columns, rows).await?),
        BrowserCommands::Tabs { profile } => Ok(control::handle_tabs(profile).await?),
        BrowserCommands::Nav {
            profile,
            url,
            new_tab,
            reload,
            back,
            forward,
            target_id,
        } => Ok(
            control::handle_nav(profile, url, new_tab, reload, back, forward, target_id).await?,
        ),
        BrowserCommands::Screenshot {
            profile,
            output,
            format,
            full_page,
            target_id,
        } => Ok(control::handle_screenshot(profile, output, format, full_page, target_id).await?),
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
