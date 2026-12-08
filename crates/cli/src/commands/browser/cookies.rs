use crate::cli::CookieSubcommands;

async fn with_cli_cdp_ws<F, Fut, T>(id: &str, op: F) -> Result<T, Box<dyn std::error::Error>>
where
    F: FnOnce(String) -> Fut,
    Fut: std::future::Future<Output = Result<T, Box<dyn std::error::Error>>>,
{
    let base_dir = crate::core::browser::resolve_data_dir();
    let profile = crate::core::browser::BrowserProfile::load(id, &base_dir)?;

    if let Some(active) =
        crate::core::browser::pid_tracker::find_active_session(&profile.id, &base_dir)
        && let Some(ref ws) = active.ws_url
        && (ws.starts_with("ws://") || ws.starts_with("wss://"))
    {
        return op(ws.clone()).await;
    }

    let sandbox_dir = profile.get_sandbox_dir(&base_dir);
    let _ = std::fs::create_dir_all(&sandbox_dir);
    crate::core::browser::manager::sanitize_browser_profile(&sandbox_dir, false).await;

    let exe = browser::resolve_runtime_executable_path(None).await?;
    let port = crate::core::browser::pid_tracker::allocate_cdp_port(0)?;

    let mut launcher = browser::BrowserLauncher::new(browser::BrowserLauncherOptions {
        executable_path: exe,
        user_data_dir: sandbox_dir.to_string_lossy().to_string(),
        debugging_port: port,
        extension_paths: Vec::new(),
        custom_args: vec![
            "--headless=new".to_string(),
            "--no-default-browser-check".to_string(),
        ],
        ..Default::default()
    });

    let ws_url = launcher.launch().await?;
    let res = op(ws_url).await;
    let _ = launcher.close().await;
    crate::core::browser::manager::sanitize_browser_profile(&sandbox_dir, false).await;
    res
}

pub async fn handle_cookies(cmd: CookieSubcommands) -> Result<(), Box<dyn std::error::Error>> {
    match cmd {
        CookieSubcommands::Export { id, format, output } => {
            let fmt = browser::CookieFormat::parse_str(&format)?;
            let cookies = with_cli_cdp_ws(&id, |ws| async move {
                let list = browser::export_cookies_via_cdp(&ws).await?;
                Ok(list)
            })
            .await?;
            let formatted = browser::format_cookies(&cookies, fmt)?;
            if let Some(out_path) = output {
                std::fs::write(&out_path, formatted)?;
                println!(
                    "Exported {} cookie(s) to {}",
                    cookies.len(),
                    out_path.display()
                );
            } else {
                println!("{}", formatted);
            }
            Ok(())
        }
        CookieSubcommands::Import { id, file, format } => {
            let fmt = browser::CookieFormat::parse_str(&format)?;
            let raw = std::fs::read_to_string(&file)?;
            let parsed = browser::parse_cookies(&raw, fmt)?;
            let count = with_cli_cdp_ws(&id, move |ws| async move {
                let n = browser::import_cookies_via_cdp(&ws, &parsed).await?;
                Ok(n)
            })
            .await?;
            println!("Imported {} cookie(s) into profile {}", count, id);
            Ok(())
        }
    }
}
