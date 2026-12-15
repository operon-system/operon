use crate::core::browser::ExtensionRegistry;
use crate::ui::{Card, badge_ready};

pub async fn launch_browser(
    profile_arg: String,
    cdp: bool,
    port: u16,
    foreground: bool,
    headless: bool,
    url_opt: Option<String>,
    detach: bool,
    proxy_override: Option<String>,
    mode: String,
    no_cdp: bool,
    force: bool,
    skip_proxy_check: bool,
    json: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let base_dir = crate::core::browser::resolve_data_dir();
    let profiles_dir = base_dir.join(crate::constants::DIR_PROFILES);
    let _ = std::fs::create_dir_all(&profiles_dir);

    // Single Gateway Singleton: when gateway (:8765) is reachable and CLI wasn't asked for foreground/--force,
    // route launch through the gateway API so Console UI, SQLite state, proxy forwarder, and SSE stay unified.
    if !foreground
        && !force
        && let Some(base_url) = super::active_gateway_base_url().await
    {
        let gateway_entries = super::fetch_gateway_browsers(&base_url)
            .await
            .unwrap_or_default();
        let matched = super::resolve_gateway_browser(&gateway_entries, &profile_arg);
        let has_local_json = profiles_dir.join(format!("{}.json", profile_arg)).exists();

        if matched.is_some() || profile_arg == "default" || !has_local_json {
            if matched.is_none() && profile_arg != "default" {
                let err_msg = format!("Browser profile '{}' not found.", profile_arg);
                crate::ui::Notify::error(&err_msg);
                eprintln!(
                    "Run 'opn browser profile list' to view available profiles, or 'profile create <name>'.\n"
                );
                return Err(err_msg.into());
            }

            let target_id = matched.map(|m| m.id.as_str()).unwrap_or("default");
            let client = super::gateway_http_client(30)?;
            let body = serde_json::json!({
                "headless": headless,
                "startUrl": url_opt,
                "proxy": proxy_override,
            });
            let resp = client
                .post(format!("{base_url}/api/v1/browsers/{target_id}/session"))
                .json(&body)
                .send()
                .await?;
            if !resp.status().is_success() {
                let status = resp.status();
                let detail = resp.text().await.unwrap_or_default();
                return Err(format!(
                    "Gateway failed to start profile '{target_id}' ({status}): {detail}"
                )
                .into());
            }
            let payload: serde_json::Value = resp.json().await?;
            let bid = payload
                .get("browserId")
                .and_then(|v| v.as_str())
                .unwrap_or(target_id);
            let pid = payload.get("pid").and_then(|v| v.as_u64()).unwrap_or(0);
            let dbg_port = payload
                .get("debuggingPort")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);

            if json {
                println!("{}", serde_json::to_string(&payload)?);
            } else if dbg_port > 0 {
                println!(
                    "Started browser [{}] via gateway (pid: {}, cdp: http://127.0.0.1:{}).",
                    bid, pid, dbg_port
                );
            } else {
                println!("Started browser [{}] via gateway (pid: {}).", bid, pid);
            }
            return Ok(());
        }
    }

    let is_cdp_requested = !no_cdp && (cdp || port > 0 || mode.eq_ignore_ascii_case("driver"));
    let is_extension_mode = !is_cdp_requested;
    let effective_detach = (!foreground || detach) && !foreground;

    // 1. Resolve or auto-generate profile
    #[allow(unused_mut)]
    let mut profile = if profile_arg == "default" {
        match crate::core::browser::BrowserProfile::load("default", &base_dir) {
            Ok(p) => p,
            Err(_) => {
                let default_p = crate::core::browser::BrowserProfile::generate(
                    "default",
                    Some(133742),
                    Some("windows".to_string()),
                    Some(8),
                    Some(16),
                    None,
                    Some("Asia/Ho_Chi_Minh".to_string()),
                    Some("vi-VN".to_string()),
                );
                let _ = default_p.save(&base_dir);
                default_p
            }
        }
    } else {
        match crate::core::browser::BrowserProfile::load(&profile_arg, &base_dir) {
            Ok(p) => p,
            Err(e) => {
                crate::ui::Notify::error(&e);
                eprintln!(
                    "Run 'opn browser profile list' to view available profiles, or 'profile create <name>'.\n"
                );
                return Err(e.into());
            }
        }
    };

    if let Some(pxy) = proxy_override {
        profile.proxy = Some(pxy);
    }

    // Guard against duplicate active instances unless --force
    if !force {
        if let Some(active) =
            crate::core::browser::pid_tracker::find_active_session(&profile.id, &base_dir)
        {
            eprintln!(
                "ERROR: (opn.browser.launch) Profile [{}] is already running (pid: {}, uptime: {}).",
                profile.id,
                active.pid,
                active.uptime_formatted()
            );
            eprintln!(
                "- To terminate the running instance: opn browser stop {}",
                profile.id
            );
            eprintln!("- To force a concurrent instance: re-run with '--force'.");
            return Ok(());
        }
    }

    // 2. Pre-flight Proxy Healthcheck (Fail-Safe Gate)
    let proxy_display = if let Some(ref pxy) = profile.proxy {
        if !skip_proxy_check {
            let probe = crate::core::browser::ProxyProbe::probe(pxy, 4).await;
            if !probe.alive {
                eprintln!(
                    "ERROR: (opn.browser.launch) Proxy unreachable: {} ({})",
                    pxy,
                    probe.error.as_deref().unwrap_or("connection failed")
                );
                eprintln!("- The configured proxy server is unreachable.");
                eprintln!("- To bypass this guardrail, launch with '--skip-proxy-check'.");
                eprintln!("- Test proxy directly with: opn proxy probe {}", pxy);
                return Err("Proxy unreachable (pre-flight check failed)".into());
            }

            let egress = probe.egress_ip.as_deref().unwrap_or("Verified");
            let loc = probe.country.as_deref().unwrap_or("ISO");
            format!(
                "{} (● RUNNING - {}ms, IP: {} [{}])",
                pxy, probe.rtt_ms, egress, loc
            )
        } else {
            format!("{} (○ PRE-FLIGHT SKIPPED)", pxy)
        }
    } else {
        "Direct Connection (No Proxy)".to_string()
    };

    // 3. Resolve executable
    let exe_path = crate::core::browser::resolve_runtime_executable_path(None).await?;
    if !std::path::Path::new(&exe_path).exists() {
        crate::ui::Notify::error(format!(
            "Dedicated Antidetect Chromium runtime not found at: {}",
            exe_path
        ));
        eprintln!("Run 'opn browser install' to download and set up Golden LTS v148.\n");
        return Err("Missing browser binary".into());
    }

    // 4. Determine or allocate port
    let effective_port = if is_extension_mode {
        0
    } else {
        match crate::core::browser::pid_tracker::allocate_cdp_port(port) {
            Ok(p) => p,
            Err(e) => {
                crate::ui::Notify::error(&e);
                return Err(e.into());
            }
        }
    };

    let mut custom_args = profile.build_cli_args(&base_dir);
    if headless && !custom_args.iter().any(|a| a.starts_with("--headless")) {
        custom_args.push("--headless=new".to_string());
    }
    if let Some(url) = url_opt {
        custom_args.push(url);
    }

    let user_data_dir = profile.get_sandbox_dir(&base_dir).display().to_string();

    // 5. Auto-load registered extensions
    let ext_registry = ExtensionRegistry::load();
    let extension_paths = ext_registry
        .get_enabled_paths()
        .into_iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>();

    // Foreground or authenticated proxy bridge setup
    let has_auth_proxy = profile
        .proxy
        .as_deref()
        .and_then(|pxy| browser::ProxyEndpoint::parse(pxy).ok())
        .is_some_and(|ep| ep.has_credentials());
    if effective_detach && has_auth_proxy {
        return Err("Detached local launch is not supported for authenticated proxies because the local proxy bridge exits with the CLI process. Run with the gateway ('opn gateway start') or pass '--foreground'.".into());
    }

    let _cli_forwarder = if !effective_detach
        && let Some(ref pxy) = profile.proxy
        && has_auth_proxy
    {
        let fwd = browser::ProxyForwarder::start(pxy).await?;
        let local = fwd.local_proxy_url();
        for arg in &mut custom_args {
            if arg.starts_with("--proxy-server=") {
                *arg = format!("--proxy-server={}", local);
            }
        }
        Some(fwd)
    } else {
        None
    };

    let mut launcher =
        crate::core::browser::BrowserLauncher::new(crate::core::browser::BrowserLauncherOptions {
            executable_path: exe_path.clone(),
            user_data_dir: user_data_dir.clone(),
            debugging_port: effective_port,
            extension_paths: extension_paths.clone(),
            custom_args: custom_args.clone(),
            ..Default::default()
        });

    if effective_detach {
        let args = launcher.build_args();

        #[allow(unused_mut)]
        let mut cmd = std::process::Command::new(&exe_path);
        cmd.args(&args)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());

        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            if headless {
                const CREATE_NO_WINDOW: u32 = 0x08000000;
                const DETACHED_PROCESS: u32 = 0x00000008;
                cmd.creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS);
            } else {
                const CREATE_NEW_PROCESS_GROUP: u32 = 0x00000200;
                cmd.creation_flags(CREATE_NEW_PROCESS_GROUP);
            }
        }

        let child = cmd.spawn()?;
        let pid = child.id();

        let mut ws_url = String::new();
        if effective_port > 0 {
            let client = reqwest::Client::new();
            let url = format!("http://127.0.0.1:{}/json/version", effective_port);
            for _ in 0..40 {
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                if let Ok(resp) = client.get(&url).send().await {
                    if let Ok(json) = resp.json::<serde_json::Value>().await {
                        if let Some(ws) = json.get("webSocketDebuggerUrl").and_then(|v| v.as_str())
                        {
                            ws_url = ws.to_string();
                            break;
                        }
                    }
                }
            }
        }

        // Record session descriptor for real-time tracking
        let session = crate::core::browser::pid_tracker::BrowserSession::new(
            &profile.id,
            &profile.name,
            pid,
            if is_extension_mode {
                "extension"
            } else {
                "driver"
            },
            effective_port,
            if ws_url.is_empty() {
                None
            } else {
                Some(ws_url.clone())
            },
            headless,
            profile.proxy.clone(),
        );
        let _ = crate::core::browser::pid_tracker::save_session(&session, &base_dir);

        if json {
            println!(
                "{}",
                serde_json::to_string(&serde_json::json!({
                    "browserId": profile.id,
                    "pid": pid,
                    "debuggingPort": effective_port,
                    "wsUrl": if ws_url.is_empty() { serde_json::Value::Null } else { serde_json::Value::String(ws_url) },
                    "userDataDir": user_data_dir,
                }))?
            );
        } else if effective_port > 0 {
            println!(
                "Started browser [{}] (pid: {}, cdp: http://127.0.0.1:{}).",
                profile.id, pid, effective_port
            );
        } else {
            println!("Started browser [{}] (pid: {}).", profile.id, pid);
        }
        return Ok(());
    }

    // Foreground Interactive Mode (Win32 Job Object Clean Supervision)
    println!();
    let ws_url = launcher.launch().await?;
    let pid_num = launcher.get_pid().unwrap_or(0);
    let pid_str = if pid_num > 0 {
        pid_num.to_string()
    } else {
        "N/A".to_string()
    };
    let active_ver = crate::core::browser::resolver::get_active_version();

    if pid_num > 0 {
        let session = crate::core::browser::pid_tracker::BrowserSession::new(
            &profile.id,
            &profile.name,
            pid_num,
            if is_extension_mode {
                "extension"
            } else {
                "driver"
            },
            effective_port,
            if ws_url.is_empty() {
                None
            } else {
                Some(ws_url.clone())
            },
            headless,
            profile.proxy.clone(),
        );
        let _ = crate::core::browser::pid_tracker::save_session(&session, &base_dir);
    }

    if json {
        println!(
            "{}",
            serde_json::to_string(&serde_json::json!({
                "browserId": profile.id,
                "pid": pid_num,
                "debuggingPort": effective_port,
                "wsUrl": if ws_url.starts_with("ws://") || ws_url.starts_with("wss://") {
                    serde_json::Value::String(ws_url.clone())
                } else {
                    serde_json::Value::Null
                },
                "userDataDir": user_data_dir,
            }))?
        );
    }

    let title = if is_extension_mode {
        "ANTIDETECT BROWSER (ZERO-PORT STEALTH)"
    } else {
        "ANTIDETECT BROWSER CDP GATEWAY"
    };
    let badge = if is_extension_mode {
        badge_ready("ZERO-PORT STEALTH")
    } else {
        badge_ready("RUNNING")
    };

    let mut card = Card::new(title);
    card.with_badge(badge);
    card.with_min_width(74);
    card.add_kv(
        "Engine",
        format!("adryfish/fingerprint-chromium (v{})", active_ver),
    );
    card.add_kv("Profile", format!("{} [{}]", profile.name, profile.id));
    if let Some(seed) = profile.fingerprint_seed {
        card.add_kv(
            "Seed (PRNG)",
            format!("{} (Deterministic Hardware Spoofing)", seed),
        );
    }
    card.add_kv(
        "Hardware",
        format!(
            "{} cores / {} GB RAM",
            profile.hardware_concurrency.unwrap_or(8),
            profile.device_memory_gb.unwrap_or(16)
        ),
    );
    if profile.proxy.is_some() {
        card.add_kv("Proxy", &proxy_display);
    }

    if is_extension_mode {
        card.add_kv(
            "CDP Port",
            "Disabled (Zero-Port Protection against localhost port scanning)",
        );
        card.add_kv(
            "Extensions",
            format!("{} active extension(s)", extension_paths.len()),
        );
        card.add_line("");
        card.add_line("Ultra-Stealth Mode Active:");
        card.add_line("  • No listening CDP socket on localhost (anti-port scanning)");
        card.add_line("  • Pure Chromium profile sandbox active");
        card.add_line("  • Native antidetect fingerprint & extension environment loaded");
    } else {
        card.add_kv(
            "CDP Endpoint",
            format!("http://127.0.0.1:{}", effective_port),
        );
        card.add_kv("WebSocket URL", &ws_url);
        card.add_line("");
        card.add_line("Playwright Connection Snippet (Python):");
        card.add_line(format!(
            "  browser = await playwright.chromium.connect_over_cdp('http://localhost:{}')",
            effective_port
        ));
        card.add_line("Playwright Connection Snippet (Node.js):");
        card.add_line(format!(
            "  const browser = await chromium.connectOverCDP('http://localhost:{}');",
            effective_port
        ));
    }
    card.add_kv("PID", pid_str);

    card.with_footer("Press Ctrl+C to terminate browser session cleanly");
    card.print();
    println!();

    tokio::signal::ctrl_c().await?;
    println!("\nReceived Ctrl+C, terminating browser process tree...");
    launcher.close().await?;
    crate::core::browser::pid_tracker::remove_session(&profile.id, &base_dir);
    let sandbox_dir = profile.get_sandbox_dir(&base_dir);
    crate::core::browser::sanitize_browser_profile(&sandbox_dir, false).await;
    println!("Browser session closed cleanly.");
    Ok(())
}
