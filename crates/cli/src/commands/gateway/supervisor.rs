use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing::{Level, info};
use tracing_subscriber::FmtSubscriber;

use crate::AppState;
use crate::config::AppConfig;
use crate::ui::{OutputFormat, respond_with};

use super::monitors::spawn_background_monitors;
pub use super::pid::{
    ensure_no_live_gateway, find_live_gateway_pid, get_log_file_path, get_pid_file_path,
    is_gateway_start_cmd, is_valid_gateway_name,
};
use super::pid::{read_pid_file, wait_for_gateway_stopped};

pub async fn check_status(
    url: &str,
    format: OutputFormat,
) -> Result<(), Box<dyn std::error::Error>> {
    let target = format!("{}/api/v1/health", url.trim_end_matches('/'));
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(1500))
        .build()?;

    match client.get(&target).send().await {
        Ok(res) if res.status().is_success() => {
            let out = serde_json::json!({
                "status": "reachable",
                "code": 200,
                "endpoint": url,
                "health_route": target,
                "driver": "chromium_cdp"
            });
            respond_with(format, &out, |_| {
                let rows = vec![
                    crate::ui::TabularRow::new(
                        "Worker Gateway",
                        url,
                        "CDP Browser Gateway",
                        crate::ui::badge_ready("REACHABLE"),
                    ),
                    crate::ui::TabularRow::new(
                        "Health Route",
                        &target,
                        "HTTP Keepalive (200)",
                        crate::ui::badge_ready("HEALTHY"),
                    ),
                    crate::ui::TabularRow::new(
                        "Browser Runtime",
                        "chromium_cdp",
                        "Operon Core Browser Engine",
                        crate::ui::badge_ready("READY"),
                    ),
                ];
                let card = crate::ui::create_tabular_card(
                    "GATEWAY",
                    Some(crate::ui::badge_ready("REACHABLE (HTTP 200)")),
                    ["COMPONENT", "ENDPOINT / ROUTE", "ROLE / DETAILS", "STATUS"],
                    &rows,
                    Some("Gateway is ready to receive and execute tasks"),
                    72,
                );
                println!();
                card.print();
                println!();
            })
        }
        Ok(res) => {
            let out = serde_json::json!({
                "status": "error",
                "code": res.status().as_u16(),
                "endpoint": url,
                "health_route": target
            });
            respond_with(format, &out, |_| {
                let rows = vec![
                    crate::ui::TabularRow::new(
                        "Worker Gateway",
                        url,
                        "CDP Browser Gateway",
                        crate::ui::badge_error(&format!("HTTP {}", res.status())),
                    ),
                    crate::ui::TabularRow::new(
                        "Health Route",
                        &target,
                        "Health Check Endpoint",
                        crate::ui::badge_warn("DEGRADED"),
                    ),
                ];
                let card = crate::ui::create_tabular_card(
                    "WORKER ENGINE",
                    Some(crate::ui::badge_error(&format!("HTTP {}", res.status()))),
                    ["COMPONENT", "ENDPOINT / ROUTE", "ROLE / DETAILS", "STATUS"],
                    &rows,
                    Some("Server responded with error status. Inspect gateway logs."),
                    72,
                );
                println!();
                card.print();
                println!();
            })
        }
        Err(e) => {
            let out = serde_json::json!({
                "status": "unreachable",
                "endpoint": url,
                "error": format!("{}", e)
            });
            respond_with(format, &out, |_| {
                let rows = vec![
                    crate::ui::TabularRow::new(
                        "Worker Gateway",
                        url,
                        "CDP Browser Gateway",
                        crate::ui::badge_unreachable("UNREACHABLE"),
                    ),
                    crate::ui::TabularRow::new(
                        "Health Route",
                        &target,
                        "Health Check Endpoint",
                        crate::ui::badge_unreachable("UNREACHABLE"),
                    ),
                ];
                let card = crate::ui::create_tabular_card(
                    "WORKER ENGINE",
                    Some(crate::ui::badge_unreachable("UNREACHABLE")),
                    ["COMPONENT", "ENDPOINT / ROUTE", "ROLE / DETAILS", "STATUS"],
                    &rows,
                    Some("Start local gateway with 'opn gateway start -d'"),
                    72,
                );
                println!();
                card.print();
                println!();
            })
        }
    }
}

fn ensure_missing_pids_result(is_health_reachable: bool, health_url: &str) -> Result<(), String> {
    if is_health_reachable {
        return Err(format!(
            "Gateway health endpoint responded at {health_url}, but no local operon PID was found. Stop the remote/container gateway manually."
        ));
    }
    Ok(())
}

pub async fn stop_gateway(force: bool) -> Result<(), Box<dyn std::error::Error>> {
    stop_gateway_inner(force).await.map(|_| ())
}

async fn stop_gateway_inner(force: bool) -> Result<Vec<u32>, Box<dyn std::error::Error>> {
    let config = AppConfig::load();
    let pid_file = get_pid_file_path(&config.data_dir);
    let pid_to_kill = read_pid_file(&pid_file);

    let mut found_pids = Vec::new();
    if let Some(p) = pid_to_kill {
        found_pids.push(p);
    }

    let sys = sysinfo::System::new_all().ok().map(|mut s| {
        s.refresh_all();
        s
    });

    if let Some(ref sys) = sys {
        let current_pid = std::process::id();
        for (p, proc) in sys.processes() {
            let p_u32 = p.as_u32();
            if p_u32 == current_pid {
                continue;
            }
            let name = proc.name().to_string_lossy();
            if is_valid_gateway_name(&name) {
                let args: Vec<String> = proc
                    .cmd()
                    .iter()
                    .map(|s| s.to_string_lossy().to_string())
                    .collect();
                if is_gateway_start_cmd(&args) && !found_pids.contains(&p_u32) {
                    found_pids.push(p_u32);
                }
            }
        }
    }

    if found_pids.is_empty() {
        let health_url = format!(
            "http://{}:{}/api/v1/health",
            config.server_host, config.server_port
        );
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_millis(500))
            .build()?;
        let is_running = client
            .get(&health_url)
            .send()
            .await
            .map(|r| r.status().is_success())
            .unwrap_or(false);
        ensure_missing_pids_result(is_running, &health_url)?;

        let mut card = crate::ui::Card::new("GATEWAY");
        card.with_badge(crate::ui::badge_unreachable("NOT RUNNING"));
        card.with_min_width(64);
        card.add_line("No active gateway process found on this machine.");
        card.with_footer("Start gateway with 'opn gateway start -d'");
        println!();
        card.print();
        println!();
        let _ = std::fs::remove_file(&pid_file);
        return Ok(Vec::new());
    }

    let mut terminated_pids = Vec::new();
    for &pid in &found_pids {
        let sys_pid = sysinfo::Pid::from(pid as usize);
        let Some(proc) = sys.as_ref().and_then(|s| s.process(sys_pid)) else {
            tracing::warn!(
                "Stale PID {} detected (process not found in system table). Skipping kill.",
                pid
            );
            eprintln!(
                "Warning: Stale PID {} detected (process not found). Skipping kill.",
                pid
            );
            continue;
        };

        let raw_name = proc.name().to_string_lossy();
        if !is_valid_gateway_name(&raw_name) {
            tracing::warn!(
                "Stale PID {} detected: process name '{}' does not match opn. Skipping kill.",
                pid,
                raw_name
            );
            eprintln!(
                "Warning: Stale PID {} detected: process name '{}' does not match opn. Skipping kill.",
                pid, raw_name
            );
            continue;
        }

        #[cfg(target_os = "windows")]
        {
            let _ = force;
            let pid_str = pid.to_string();
            let mut cmd = tokio::process::Command::new("taskkill");
            let args = vec!["/F", "/T", "/PID", pid_str.as_str()];
            cmd.args(&args)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            let _ = cmd.status().await;
        }
        #[cfg(not(target_os = "windows"))]
        {
            let sig = if force { "-9" } else { "-15" };
            let _ = tokio::process::Command::new("kill")
                .args([sig, &pid.to_string()])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .await;
        }

        terminated_pids.push(pid);
    }

    let _ = std::fs::remove_file(&pid_file);

    let mut card = crate::ui::Card::new("GATEWAY");
    card.with_badge(crate::ui::badge_ready("STOPPED"));
    card.with_min_width(64);
    if !terminated_pids.is_empty() {
        let pids_str = terminated_pids
            .iter()
            .map(|p| p.to_string())
            .collect::<Vec<_>>()
            .join(", ");
        card.add_kv("Terminated PID(s)", pids_str);
    }
    card.add_line("Gateway has been gracefully terminated.");
    card.with_footer("Start gateway again with 'opn gateway start -d'");
    println!();
    card.print();
    println!();

    Ok(terminated_pids)
}

pub async fn restart_gateway(detach: bool) -> Result<(), Box<dyn std::error::Error>> {
    let config = AppConfig::load();
    crate::ui::Notify::info(crate::constants::MSG_SERVER_STOPPING);
    let stopped_pids = stop_gateway_inner(false).await.unwrap_or_default();
    wait_for_gateway_stopped(&stopped_pids, &config.server_host, config.server_port).await;
    crate::ui::Notify::info(crate::constants::MSG_SERVER_STARTING);
    run_server(None, None, detach, None, None).await
}

async fn spawn_detached_gateway(
    config: &AppConfig,
    pid_file_path: &Path,
    host_override: Option<String>,
    port_override: Option<u16>,
    data_dir_override: Option<PathBuf>,
    log_level_override: Option<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    ensure_no_live_gateway(pid_file_path)?;
    let log_file_path = get_log_file_path(&config.data_dir);
    if let Some(parent) = log_file_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let exe = std::env::current_exe()?;
    let mut args = vec!["gateway".to_string(), "start".to_string()];
    if let Some(ref h) = host_override {
        args.push("-H".to_string());
        args.push(h.clone());
    }
    if let Some(p) = port_override {
        args.push("-p".to_string());
        args.push(p.to_string());
    }
    if let Some(ref d) = data_dir_override {
        args.push("--data-dir".to_string());
        args.push(d.to_string_lossy().to_string());
    }
    if let Some(ref l) = log_level_override {
        args.push("--log-level".to_string());
        args.push(l.clone());
    }

    let out_file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_file_path)?;
    let err_file = out_file.try_clone()?;

    let mut cmd = std::process::Command::new(exe);
    cmd.args(&args)
        .stdout(std::process::Stdio::from(out_file))
        .stderr(std::process::Stdio::from(err_file));

    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000008);
    }

    let child = cmd.spawn()?;
    let child_pid = child.id();
    if find_live_gateway_pid(pid_file_path).is_none() {
        if let Some(parent) = pid_file_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = pid_file_path.with_extension("pid.tmp");
        if std::fs::write(&tmp, child_pid.to_string()).is_ok() {
            let _ = std::fs::rename(&tmp, pid_file_path);
        }
    }

    tokio::time::sleep(std::time::Duration::from_millis(600)).await;

    let mut card = crate::ui::Card::new("GATEWAY");
    card.with_badge(crate::ui::badge_ready("STARTED (DETACHED)"));
    card.with_min_width(64);
    card.add_kv("Mode", "Background Gateway (Detached)");
    card.add_kv("PID", child_pid.to_string());
    card.add_kv(
        "Endpoint",
        format!("http://{}:{}", config.server_host, config.server_port),
    );
    card.add_kv("Log File", log_file_path.display().to_string());
    card.with_footer("Stop gateway with 'opn gateway stop'");
    println!();
    card.print();
    println!();
    Ok(())
}

fn bind_gateway_listener(
    host: &str,
    port: u16,
) -> Result<tokio::net::TcpListener, Box<dyn std::error::Error>> {
    use std::net::ToSocketAddrs;
    let addr_str = format!("{host}:{port}");
    let socket_addr = addr_str
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| format!("Could not resolve bind address: {addr_str}"))?;

    let domain = if socket_addr.is_ipv6() {
        socket2::Domain::IPV6
    } else {
        socket2::Domain::IPV4
    };

    let socket = socket2::Socket::new(domain, socket2::Type::STREAM, None)?;
    #[cfg(not(windows))]
    socket.set_reuse_address(true)?;
    socket.set_nonblocking(true)?;
    socket.bind(&socket_addr.into())?;
    socket.listen(1024)?;

    let std_listener: std::net::TcpListener = socket.into();
    Ok(tokio::net::TcpListener::from_std(std_listener)?)
}

fn cleanup_runtime_files(pid_file_path: &Path, token_file_path: &Path) {
    let _ = std::fs::remove_file(pid_file_path);
    let _ = std::fs::remove_file(token_file_path);
}

async fn shutdown_signal() {
    #[cfg(windows)]
    {
        if std::env::var("OPERON_NO_CTRLC_SHUTDOWN").is_ok() {
            std::future::pending::<()>().await;
        } else {
            let _ = tokio::signal::ctrl_c().await;
        }
    }
    #[cfg(not(windows))]
    {
        use tokio::signal::unix::{SignalKind, signal};
        match signal(SignalKind::terminate()) {
            Ok(mut sigterm) => {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    _ = sigterm.recv() => {}
                }
            }
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
}

pub async fn run_server(
    host_override: Option<String>,
    port_override: Option<u16>,
    detach: bool,
    data_dir_override: Option<PathBuf>,
    log_level_override: Option<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut config = AppConfig::load();
    if let Some(host) = host_override.clone() {
        config.server_host = host;
    }
    if let Some(port) = port_override {
        config.server_port = port;
    }
    if let Some(dir) = data_dir_override.clone() {
        config.data_dir = dir.to_string_lossy().to_string();
    }
    if let Some(level) = log_level_override.clone() {
        config.log_level = level;
    }

    let pid_file_path = get_pid_file_path(&config.data_dir);
    if detach {
        return spawn_detached_gateway(
            &config,
            &pid_file_path,
            host_override,
            port_override,
            data_dir_override,
            log_level_override,
        )
        .await;
    }

    let log_level = match config.log_level.to_lowercase().as_str() {
        "debug" => Level::DEBUG,
        "warn" => Level::WARN,
        "error" => Level::ERROR,
        "trace" => Level::TRACE,
        _ => Level::INFO,
    };
    let subscriber = FmtSubscriber::builder().with_max_level(log_level).finish();
    let _ = tracing::subscriber::set_global_default(subscriber);

    info!("Operon Core Gateway starting in Native Launcher mode...");
    info!("Environment: {}", config.environment);
    info!("Data Directory: {}", config.data_dir);

    ensure_no_live_gateway(&pid_file_path)?;
    std::fs::create_dir_all(&config.data_dir)?;

    let listener = bind_gateway_listener(&config.server_host, config.server_port)?;
    if let Some(parent) = pid_file_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let pid_tmp = pid_file_path.with_extension("pid.tmp");
    std::fs::write(&pid_tmp, std::process::id().to_string())?;
    std::fs::rename(&pid_tmp, &pid_file_path)?;

    let gateway_token = crate::core::gateway_auth::generate_gateway_token();
    let token_root = crate::core::gateway_auth::resolve_token_file_root(&config.data_dir);
    let token_file_path = crate::core::gateway_auth::write_gateway_token_file(
        &token_root.to_string_lossy(),
        &gateway_token,
    )?;
    info!(
        "Loopback auth token written to {}",
        token_file_path.display()
    );

    let db = crate::infrastructure::db::OperonDbPool::open_persistent(&config.data_dir)?;
    let browsers_rel =
        crate::core::browser::archive::get_browsers_base_path(&config.data_dir).await;
    let data_dir_clone = config.data_dir.clone();
    let (recovered, cancelled_runs) = db
        .write(move |conn| {
            let rec = crate::infrastructure::db::reconcile_orphan_browser_dirs(
                conn,
                &data_dir_clone,
                &browsers_rel,
            );
            let cancelled = conn
                .jobs()
                .cancel_orphaned_automation_runs("Gateway restarted (fail-closed)")
                .unwrap_or(0);
            Ok((rec, cancelled))
        })
        .await
        .unwrap_or((0, 0));
    if recovered > 0 {
        info!(
            "Recovered {} orphaned browser profile(s) from disk",
            recovered
        );
    }
    if cancelled_runs > 0 {
        info!(
            "Cancelled {} orphaned automation run(s) from previous gateway session",
            cancelled_runs
        );
    }

    let (tx, _) = tokio::sync::broadcast::channel(10000);
    let state = AppState {
        db,
        config: Arc::new(config.clone()),
        tx,
        gateway_token: Some(gateway_token),
    };
    let app = crate::api::routes::create_router(state.clone());
    spawn_background_monitors(&state);

    info!("Server listening on http://{}", listener.local_addr()?);
    let panic_log_path = PathBuf::from(&config.data_dir)
        .join("logs")
        .join("panic.log");
    std::panic::set_hook(Box::new(move |info| {
        let msg = format!("[OPERON-PANIC] {:?}\n", info);
        eprintln!("{}", msg);
        if let Some(parent) = panic_log_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&panic_log_path)
        {
            use std::io::Write;
            let _ = file.write_all(msg.as_bytes());
        }
    }));

    let serve_res = axum::serve(listener, app)
        .with_graceful_shutdown(async {
            shutdown_signal().await;
            crate::ui::Notify::shutdown(crate::constants::MSG_SHUTDOWN_SIGNAL);
            info!("Shutdown signal received. Cleaning up child processes...");
            crate::core::browser::manager::BrowserManager::destroy_all().await;
            info!("All browser processes cleaned up.");
        })
        .await;

    cleanup_runtime_files(&pid_file_path, &token_file_path);
    if let Err(e) = serve_res {
        crate::ui::Notify::error(format!("Server execution error: {:?}", e));
        return Err(e.into());
    }
    crate::ui::Notify::shutdown_clean(crate::constants::MSG_SHUTDOWN_CLEAN);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::monitors::find_idle_browser_ids;
    use super::super::pid::{ensure_no_live_gateway_with, find_live_gateway_pid};
    use super::*;

    #[test]
    fn test_stale_and_live_gateway_pid_guard() {
        let base = std::env::temp_dir().join(format!("operon_pid_guard_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&base).unwrap();
        let pid_file = base.join("gateway.pid");

        assert!(ensure_no_live_gateway(&pid_file).is_ok());

        std::fs::write(&pid_file, "99999999").unwrap();
        assert_eq!(find_live_gateway_pid(&pid_file), None);
        assert!(ensure_no_live_gateway(&pid_file).is_ok());

        std::fs::write(&pid_file, "424242").unwrap();
        assert!(
            ensure_no_live_gateway_with(&pid_file, 1, |_| Some("notepad.exe".to_string())).is_ok()
        );
        assert!(
            ensure_no_live_gateway_with(&pid_file, 424242, |_| Some("operon.exe".to_string()))
                .is_ok()
        );

        let err = ensure_no_live_gateway_with(&pid_file, 1, |_| Some("operon.exe".to_string()))
            .unwrap_err();
        assert!(
            err.to_string()
                .contains("Gateway is already running (PID 424242)"),
            "unexpected error: {err}"
        );
        assert!(ensure_no_live_gateway_with(&pid_file, 1, |_| Some("opn".to_string())).is_err());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_is_gateway_start_cmd_matches_only_gateway_start() {
        let ok1: Vec<String> = ["operon", "gateway", "start"]
            .into_iter()
            .map(String::from)
            .collect();
        let ok2: Vec<String> = ["opn", "gateway", "start", "-p", "8765"]
            .into_iter()
            .map(String::from)
            .collect();
        let bad1: Vec<String> = ["operon", "browser", "start", "prf_123"]
            .into_iter()
            .map(String::from)
            .collect();
        let bad2: Vec<String> = ["operon", "gateway", "status"]
            .into_iter()
            .map(String::from)
            .collect();

        assert!(is_gateway_start_cmd(&ok1));
        assert!(is_gateway_start_cmd(&ok2));
        assert!(!is_gateway_start_cmd(&bad1));
        assert!(!is_gateway_start_cmd(&bad2));
    }

    #[test]
    fn find_idle_browser_ids_respects_active_jobs_and_cutoff() {
        let sessions = vec![
            ("prf_idle".to_string(), 100),
            ("prf_busy_job".to_string(), 100),
            ("prf_recent".to_string(), 490),
        ];
        let active_jobs = std::collections::HashSet::from(["prf_busy_job".to_string()]);
        let idle = find_idle_browser_ids(&sessions, &active_jobs, 500, 300);
        assert_eq!(idle, vec!["prf_idle".to_string()]);
        assert!(find_idle_browser_ids(&sessions, &active_jobs, 500, 0).is_empty());
    }

    #[test]
    fn ensure_missing_pids_result_refuses_false_stopped_when_health_is_up() {
        assert!(ensure_missing_pids_result(false, "http://127.0.0.1:8765/api/v1/health").is_ok());
        let err =
            ensure_missing_pids_result(true, "http://127.0.0.1:8765/api/v1/health").unwrap_err();
        assert!(err.contains("no local operon PID was found"));
    }
}
