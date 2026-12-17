use clap::Args;
use std::path::{Path, PathBuf};

use crate::infrastructure::updater::console_apps::AppInstallOutcome;
use crate::infrastructure::updater::desktop::{
    desktop_bin_path, desktop_platform_id, install_or_update_desktop,
};
use crate::infrastructure::updater::web::{install_or_update_web, web_dist_dir, web_index_path};
use crate::ui::is_interactive_tty;
use crate::ui::prompt::{
    ClackSpinner, clack_confirm, clack_intro, clack_outro, clack_step_info, clack_step_ok,
    clack_step_warn,
};

#[derive(Args, Debug, Clone)]
pub struct DeskArgs {
    /// Specific page/route to open (e.g. 'tasks', 'browsers', 'logs', 'workspaces', 'overview')
    #[arg(short = 'p', long, value_name = "PAGE")]
    pub page: Option<String>,

    /// Direct shortcut to the System Logs page (/logs)
    #[arg(short = 'l', long)]
    pub logs: bool,

    /// Direct shortcut to the Workspaces page (/workspaces)
    #[arg(short = 'w', long)]
    pub workspaces: bool,

    /// Direct shortcut to the Browsers page (/browsers)
    #[arg(short = 'b', long)]
    pub browsers: bool,

    /// Direct shortcut to the Tasks page (/tasks)
    #[arg(short = 't', long)]
    pub tasks: bool,

    /// Target local Web host shell port (defaults to VITE_PORT or 5666 if running)
    #[arg(long, value_name = "PORT")]
    pub port: Option<u16>,

    /// Skip background gateway verification and auto-start
    #[arg(long)]
    pub no_gateway: bool,

    /// Open Web host shell in system browser instead of Operon Desktop
    #[arg(long)]
    pub web: bool,

    /// Release channel for Operon Desktop auto-install (stable | beta | nightly)
    #[arg(long, default_value = "stable", value_name = "CHANNEL")]
    pub channel: String,

    /// Auto-confirm downloading Operon Desktop if not yet installed
    #[arg(short = 'y', long)]
    pub yes: bool,

    /// Internal: serve the standalone Web Console static bundle on localhost
    #[arg(long, hide = true)]
    pub serve: bool,
}

pub fn resolve_gateway_port() -> u16 {
    std::env::var(crate::constants::ENV_GATEWAY_PORT)
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(crate::constants::DEFAULT_GATEWAY_PORT)
}

fn local_probe_client(timeout_ms: u64) -> Option<reqwest::Client> {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_millis(timeout_ms))
        .build()
        .ok()
}

pub async fn is_gateway_healthy(port: u16) -> bool {
    let Some(client) = local_probe_client(1200) else {
        return false;
    };
    let url = format!("http://127.0.0.1:{port}/api/v1/health");
    client
        .get(&url)
        .send()
        .await
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

/// Ensure the local gateway is reachable, spawning it detached and polling `/api/v1/health` if needed.
pub async fn ensure_gateway_reachable(port: u16) -> Result<(), Box<dyn std::error::Error>> {
    if is_gateway_healthy(port).await {
        clack_step_ok(format!("gateway reachable at 127.0.0.1:{port}"));
        return Ok(());
    }

    let sp = ClackSpinner::start(format!("Starting gateway on 127.0.0.1:{port}..."));
    let current_exe = std::env::current_exe()?;
    let mut cmd = std::process::Command::new(&current_exe);
    cmd.args([
        "gateway",
        "start",
        "-H",
        "127.0.0.1",
        "-p",
        &port.to_string(),
        "-d",
    ]);

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        const DETACHED_PROCESS: u32 = 0x00000008;
        cmd.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
    }

    cmd.spawn()?;
    for _ in 0..8 {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        if is_gateway_healthy(port).await {
            sp.finish(format!("gateway started on 127.0.0.1:{port}"));
            return Ok(());
        }
    }

    sp.clear();
    clack_step_warn(format!(
        "gateway spawned on 127.0.0.1:{port} (still warming up)"
    ));
    Ok(())
}

pub fn resolve_route(args: &DeskArgs) -> &str {
    if args.logs {
        return "/logs";
    }
    if args.workspaces {
        return "/workspaces";
    }
    if args.browsers {
        return "/browsers";
    }
    if args.tasks {
        return "/tasks";
    }
    let Some(page) = args.page.as_deref() else {
        return "/dashboard/overview";
    };
    match page.to_lowercase().as_str() {
        "dashboard" => "/dashboard/overview",
        "browsers" => "/browsers",
        "tasks" => "/tasks",
        "workspaces" => "/workspaces",
        "system" => "/system",
        other if other.starts_with('/') => page,
        _ => "/dashboard/overview",
    }
}

pub async fn handle(args: DeskArgs) -> Result<(), Box<dyn std::error::Error>> {
    if args.web && args.serve {
        let port = args.port.unwrap_or(5320);
        return serve_web_shell(port).await;
    }

    clack_intro(
        if args.web { "opn web" } else { "opn desk" },
        if args.web {
            "Operon Local Web Console (:5320)"
        } else {
            "Operon Desktop & Host Shell"
        },
    );

    if !args.no_gateway {
        let port = resolve_gateway_port();
        if let Err(e) = ensure_gateway_reachable(port).await {
            clack_step_warn(format!("Failed to auto-start gateway: {e}"));
        }
    }

    let route = resolve_route(&args);

    if args.web {
        return launch_web_shell(args.port, &args.channel, args.yes, route).await;
    }

    if let Some(existing) = find_installed_desktop_binary() {
        spawn_desktop_app(&existing, route)?;
        clack_outro(&format!("Launched Operon Desktop ({})", existing.display()));
        return Ok(());
    }

    if desktop_platform_id().is_none() {
        clack_step_warn(format!(
            "Operon Desktop native bundle is not yet published for {}-{}; opening Local Web Console.",
            std::env::consts::OS,
            std::env::consts::ARCH
        ));
        return launch_web_shell(args.port, &args.channel, args.yes, route).await;
    }

    let approved = if args.yes {
        true
    } else if is_interactive_tty() {
        clack_confirm(
            &format!(
                "Operon Desktop is not installed in {}. Download & install from '{}' channel?",
                desktop_bin_path().display(),
                args.channel
            ),
            true,
        )?
        .unwrap_or(false)
    } else {
        false
    };

    if !approved {
        clack_step_info(
            "Skipped Operon Desktop download (pass --yes to auto-install, or run 'opn web' for browser).",
        );
        return launch_web_shell(args.port, &args.channel, args.yes, route).await;
    }

    let sp = ClackSpinner::start(format!(
        "Downloading Operon Desktop ({} channel)...",
        args.channel
    ));
    match install_or_update_desktop(&args.channel, None).await? {
        AppInstallOutcome::Installed { version, path } => {
            sp.finish(format!("Installed Operon Desktop v{version}"));
            spawn_desktop_app(&path, route)?;
            clack_outro(&format!("Launched Operon Desktop ({})", path.display()));
            Ok(())
        }
        AppInstallOutcome::UpToDate(version) => {
            sp.finish(format!("Operon Desktop v{version} ready"));
            let path = desktop_bin_path();
            spawn_desktop_app(&path, route)?;
            clack_outro(&format!("Launched Operon Desktop ({})", path.display()));
            Ok(())
        }
    }
}

fn find_installed_desktop_binary() -> Option<PathBuf> {
    let candidates = [
        desktop_bin_path(),
        PathBuf::from("console/apps/desktop/src-tauri/target/release/Operon.exe"),
        PathBuf::from("../console/apps/desktop/src-tauri/target/release/Operon.exe"),
        PathBuf::from("../console/apps/desktop/src-tauri/target/release/operon-desktop.exe"),
    ];
    candidates.into_iter().find(|p| p.exists())
}

fn spawn_desktop_app(path: &Path, route: &str) -> Result<(), Box<dyn std::error::Error>> {
    clack_step_info(format!(
        "Opening Operon Desktop (route: {route}) -> {}",
        path.display()
    ));
    let mut cmd = std::process::Command::new(path);
    if !route.trim().is_empty() && route != "/" {
        cmd.env("OPERON_INITIAL_ROUTE", route);
    }
    cmd.spawn()?;
    Ok(())
}

async fn resolve_web_url(explicit_port: Option<u16>, route: &str) -> Option<String> {
    if let Some(port) = explicit_port.or_else(|| {
        std::env::var("VITE_PORT")
            .ok()
            .and_then(|p| p.parse::<u16>().ok())
    }) {
        return Some(format!("http://localhost:{port}{route}"));
    }

    if let Some(client) = local_probe_client(400) {
        for port in [5320u16, 5666u16, 5173u16] {
            if is_web_port_ready(port).await {
                return Some(format!("http://localhost:{port}{route}"));
            }
        }
        let _ = client;
    }

    None
}

pub async fn is_web_port_ready(port: u16) -> bool {
    let Some(client) = local_probe_client(500) else {
        return false;
    };
    let Ok(resp) = client.get(format!("http://127.0.0.1:{port}/")).send().await else {
        return false;
    };
    if !resp.status().is_success() {
        return false;
    }
    let body = resp.text().await.unwrap_or_default();
    body.contains("_OPERON_ADMIN_PRO_APP_CONF_")
        || body.contains("Tuquet Console")
        || body.contains("Operon")
        || body.contains("/@vite/client")
}

pub fn spawn_detached_web_server(port: u16) -> Result<(), Box<dyn std::error::Error>> {
    let current_exe = std::env::current_exe()?;
    let mut cmd = std::process::Command::new(current_exe);
    cmd.args(["web", "--serve", "--port", &port.to_string()]);

    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        const DETACHED_PROCESS: u32 = 0x00000008;
        cmd.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
    }

    cmd.spawn()?;
    Ok(())
}

async fn serve_web_shell(port: u16) -> Result<(), Box<dyn std::error::Error>> {
    use tower_http::services::{ServeDir, ServeFile};

    let dist_dir = web_dist_dir();
    let index_file = web_index_path();
    if !index_file.exists() {
        return Err(format!(
            "Web Console bundle is not installed at {} (run 'opn web' or 'opn update --web').",
            dist_dir.display()
        )
        .into());
    }

    let app = axum::Router::new()
        .fallback_service(ServeDir::new(&dist_dir).not_found_service(ServeFile::new(&index_file)));
    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

fn encode_fragment_value(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(*byte as char);
        } else {
            encoded.push('%');
            encoded.push_str(&format!("{byte:02X}"));
        }
    }
    encoded
}

fn attach_gateway_token_fragment(url: &str, token: Option<&str>) -> String {
    let Some(clean) = token.map(str::trim).filter(|t| !t.is_empty()) else {
        return url.to_string();
    };
    let encoded = encode_fragment_value(clean);
    match url.split_once('#') {
        Some((base, "")) => format!("{base}#gatewayToken={encoded}"),
        Some((base, hash)) => format!("{base}#{hash}&gatewayToken={encoded}"),
        None => format!("{url}#gatewayToken={encoded}"),
    }
}

async fn launch_web_shell(
    explicit_port: Option<u16>,
    channel: &str,
    yes: bool,
    route: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let target_url = if let Some(url) = resolve_web_url(explicit_port, route).await {
        url
    } else {
        if !web_index_path().exists() {
            let approved = if yes {
                true
            } else if is_interactive_tty() {
                clack_confirm(
                    &format!(
                        "Web Console bundle is not installed in {}. Download & install from '{channel}' channel?",
                        web_dist_dir().display()
                    ),
                    true,
                )?
                .unwrap_or(false)
            } else {
                false
            };

            if !approved {
                return Err(
                    "Web Console is not installed (run 'opn web --yes' or 'opn update --web')."
                        .into(),
                );
            }

            let sp = ClackSpinner::start(format!("Downloading Web Console ({channel} channel)..."));
            match install_or_update_web(channel, None).await? {
                AppInstallOutcome::Installed { version, .. } => {
                    sp.finish(format!("Installed Web Console v{version}"));
                }
                AppInstallOutcome::UpToDate(version) => {
                    sp.finish(format!("Web Console v{version} ready"));
                }
            }
        }

        let serve_port = 5320u16;
        if !is_web_port_ready(serve_port).await {
            let sp = ClackSpinner::start(format!(
                "Starting local Web Console server on http://localhost:{serve_port}..."
            ));
            spawn_detached_web_server(serve_port)?;
            for _ in 0..16 {
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                if is_web_port_ready(serve_port).await {
                    break;
                }
            }
            if is_web_port_ready(serve_port).await {
                sp.finish(format!(
                    "Local Web Console ready on http://localhost:{serve_port}"
                ));
            } else {
                sp.clear();
                return Err(format!(
                    "Local Web Console server on http://127.0.0.1:{serve_port} failed to start."
                )
                .into());
            }
        }

        format!("http://localhost:{serve_port}{route}")
    };

    let token = crate::core::gateway_auth::read_local_gateway_token();
    let launch_url = attach_gateway_token_fragment(&target_url, token.as_deref());
    clack_step_ok(format!("Opening Local Web Console: {target_url}"));
    open_in_system_browser(&launch_url)?;
    clack_outro("Local Web Console opened.");
    Ok(())
}

pub fn build_web_console_launch_url(port: u16, route: &str) -> String {
    let base = format!("http://localhost:{port}{route}");
    let token = crate::core::gateway_auth::read_local_gateway_token();
    attach_gateway_token_fragment(&base, token.as_deref())
}

fn open_in_system_browser(url: &str) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()?;
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open").arg(url).spawn()?;
    }

    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open").arg(url).spawn()?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_args() -> DeskArgs {
        DeskArgs {
            page: None,
            logs: false,
            workspaces: false,
            browsers: false,
            tasks: false,
            port: None,
            no_gateway: false,
            web: false,
            channel: "stable".to_string(),
            yes: false,
            serve: false,
        }
    }

    #[test]
    fn test_resolve_route() {
        let mut args = default_args();
        assert_eq!(resolve_route(&args), "/dashboard/overview");
        args.browsers = true;
        assert_eq!(resolve_route(&args), "/browsers");
        args.browsers = false;
        args.page = Some("tasks".to_string());
        assert_eq!(resolve_route(&args), "/tasks");
        args.page = Some("/custom/view".to_string());
        assert_eq!(resolve_route(&args), "/custom/view");
    }

    #[tokio::test]
    async fn test_resolve_web_url_uses_explicit_local_port_only() {
        let url = resolve_web_url(Some(5666), "/tasks").await.unwrap();
        assert_eq!(url, "http://localhost:5666/tasks");
        assert!(!url.contains("tuquet.com"));
    }

    #[test]
    fn test_attach_gateway_token_fragment() {
        assert_eq!(
            attach_gateway_token_fragment("http://localhost:5666/actions/runs", None),
            "http://localhost:5666/actions/runs"
        );
        assert_eq!(
            attach_gateway_token_fragment("http://localhost:5666/actions/runs", Some("   ")),
            "http://localhost:5666/actions/runs"
        );
        assert_eq!(
            attach_gateway_token_fragment("http://localhost:5666/actions/runs", Some(" abc123 ")),
            "http://localhost:5666/actions/runs#gatewayToken=abc123"
        );
        assert_eq!(
            attach_gateway_token_fragment("http://localhost:5666/#tab=1", Some("a+b=c&d")),
            "http://localhost:5666/#tab=1&gatewayToken=a%2Bb%3Dc%26d"
        );
    }
}
