use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing::{Level, info};
use tracing_subscriber::FmtSubscriber;

use crate::AppState;
use crate::config::AppConfig;

pub fn get_pid_file_path(data_dir: &str) -> PathBuf {
    Path::new(data_dir)
        .join(crate::constants::DIR_WORKER)
        .join(crate::constants::FILE_WORKER_PID)
}

pub fn get_log_file_path(data_dir: &str) -> PathBuf {
    Path::new(data_dir)
        .join(crate::constants::DIR_LOGS)
        .join(crate::constants::FILE_WORKER_LOG)
}

pub fn is_valid_gateway_name(raw_name: &str) -> bool {
    let name = raw_name.trim().to_lowercase();
    let base = name.strip_suffix(".exe").unwrap_or(&name);
    base == "operon" || base == "opn"
}

fn lookup_process_name(pid: u32) -> Option<String> {
    let mut sys = sysinfo::System::new();
    let sys_pid = sysinfo::Pid::from(pid as usize);
    sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[sys_pid]), true);
    sys.process(sys_pid)
        .map(|p| p.name().to_string_lossy().to_string())
}

fn find_live_gateway_pid_with<F>(pid_file: &Path, self_pid: u32, lookup_name: F) -> Option<u32>
where
    F: FnOnce(u32) -> Option<String>,
{
    let raw = std::fs::read_to_string(pid_file).ok()?;
    let pid = raw.trim().parse::<u32>().ok()?;
    if pid == self_pid {
        return None;
    }
    let name = lookup_name(pid)?;
    if is_valid_gateway_name(&name) {
        Some(pid)
    } else {
        None
    }
}

pub fn find_live_gateway_pid(pid_file: &Path) -> Option<u32> {
    find_live_gateway_pid_with(pid_file, std::process::id(), lookup_process_name)
}

fn ensure_no_live_gateway_with<F>(
    pid_file: &Path,
    self_pid: u32,
    lookup_name: F,
) -> Result<(), Box<dyn std::error::Error>>
where
    F: FnOnce(u32) -> Option<String>,
{
    if let Some(pid) = find_live_gateway_pid_with(pid_file, self_pid, lookup_name) {
        return Err(format!("Gateway is already running (PID {})", pid).into());
    }
    Ok(())
}

pub fn ensure_no_live_gateway(pid_file: &Path) -> Result<(), Box<dyn std::error::Error>> {
    ensure_no_live_gateway_with(pid_file, std::process::id(), lookup_process_name)
}

use crate::ui::{OutputFormat, respond_with};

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

pub fn is_gateway_start_cmd(args: &[String]) -> bool {
    args.windows(2)
        .any(|pair| matches!(pair[0].as_str(), "gateway" | "worker") && pair[1].as_str() == "start")
}

fn is_port_free(host: &str, port: u16) -> bool {
    std::net::TcpListener::bind((host, port)).is_ok()
}

async fn wait_for_gateway_stopped(pids: &[u32], host: &str, port: u16) {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let pids_owned = pids.to_vec();
        let host_owned = host.to_string();
        let stopped = tokio::task::spawn_blocking(move || {
            let any_alive = if pids_owned.is_empty() {
                false
            } else {
                let mut sys = sysinfo::System::new();
                let sys_pids: Vec<sysinfo::Pid> = pids_owned
                    .iter()
                    .map(|&p| sysinfo::Pid::from(p as usize))
                    .collect();
                sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&sys_pids), false);
                sys_pids.iter().any(|sp| sys.process(*sp).is_some())
            };
            !any_alive && is_port_free(&host_owned, port)
        })
        .await
        .unwrap_or(false);
        if stopped || tokio::time::Instant::now() >= deadline {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
}

pub async fn stop_gateway(force: bool) -> Result<(), Box<dyn std::error::Error>> {
    stop_gateway_inner(force).await.map(|_| ())
}

async fn stop_gateway_inner(force: bool) -> Result<Vec<u32>, Box<dyn std::error::Error>> {
    let config = AppConfig::load();
    let pid_file = get_pid_file_path(&config.data_dir);

    let pid_to_kill: Option<u32> = std::fs::read_to_string(&pid_file)
        .ok()
        .and_then(|c| c.trim().parse::<u32>().ok());

    let mut sys = sysinfo::System::new_all();
    sys.refresh_all();

    let current_pid = std::process::id();
    let mut found_pids = Vec::new();
    if let Some(p) = pid_to_kill {
        found_pids.push(p);
    }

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
        if !is_running {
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
    }

    let mut terminated_pids = Vec::new();
    for &pid in &found_pids {
        let sys_pid = sysinfo::Pid::from(pid as usize);
        let Some(proc) = sys.process(sys_pid) else {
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
            // Windows console processes have no GUI window for WM_CLOSE, requiring /F to terminate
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
        ensure_no_live_gateway(&pid_file_path)?;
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
            // CREATE_NO_WINDOW (0x08000000) | DETACHED_PROCESS (0x00000008)
            cmd.creation_flags(0x08000008);
        }

        let child = cmd.spawn()?;
        let child_pid = child.id();
        if find_live_gateway_pid(&pid_file_path).is_none() {
            if let Some(parent) = pid_file_path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let tmp = pid_file_path.with_extension("pid.tmp");
            if std::fs::write(&tmp, child_pid.to_string()).is_ok() {
                let _ = std::fs::rename(&tmp, &pid_file_path);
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
        return Ok(());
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

    let addr_str = format!("{}:{}", config.server_host, config.server_port);
    use std::net::ToSocketAddrs;
    let socket_addr = addr_str
        .to_socket_addrs()?
        .next()
        .ok_or_else(|| format!("Could not resolve bind address: {}", addr_str))?;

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
    let listener = tokio::net::TcpListener::from_std(std_listener)?;

    if let Some(parent) = pid_file_path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let pid = std::process::id();
    let pid_tmp = pid_file_path.with_extension("pid.tmp");
    std::fs::write(&pid_tmp, pid.to_string())?;
    std::fs::rename(&pid_tmp, &pid_file_path)?;

    let gateway_token = crate::core::gateway_auth::generate_gateway_token();
    let token_file_path =
        crate::core::gateway_auth::write_canonical_gateway_token_file(&gateway_token)?;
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

    // Bridge single-flight driver download events from crates/browser onto SSE
    let driver_sse_tx = state.tx.clone();
    tokio::spawn(async move {
        let mut rx = browser::subscribe_driver_downloads();
        loop {
            match rx.recv().await {
                Ok(ev) => {
                    let _ = driver_sse_tx.send(
                        serde_json::json!({
                            "type": "driver_download_progress",
                            "version": ev.version,
                            "stage": ev.stage,
                            "percent": ev.percent,
                            "downloadedBytes": ev.downloaded_bytes,
                            "totalBytes": ev.total_bytes,
                            "errorCode": ev.error_code,
                            "error": ev.error,
                        })
                        .to_string(),
                    );
                }
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });

    // Watch for browsers closed directly by the user (OS close button) and reap idle sessions
    let exit_monitor_state = state.clone();
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(1));
        let mut idle_tick = 0u64;
        loop {
            ticker.tick().await;
            let exited = crate::core::browser::manager::reap_exited_browsers().await;
            if !exited.is_empty() {
                for id in &exited {
                    crate::core::browser::lifecycle::finalize_stopped_browser_profile(
                        &exit_monitor_state,
                        id,
                        "Closed manually",
                        false,
                        false,
                    )
                    .await;
                }
                if let Ok(grid) = exit_monitor_state
                    .db
                    .read(|db| Ok(db.settings().get_settings().unwrap_or_default().grid))
                    .await
                    && grid.enabled
                    && grid.mode.eq_ignore_ascii_case("auto")
                {
                    let _ =
                        crate::core::browser::admission::teleport_live_grid_windows(&grid).await;
                }
            }
            idle_tick = idle_tick.wrapping_add(1);
            if idle_tick.is_multiple_of(15) {
                reap_idle_browser_sessions(&exit_monitor_state).await;
            }
        }
    });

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

    let pid_file_clone = pid_file_path.clone();
    let token_file_clone = token_file_path.clone();
    let shutdown_signal = async move {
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
            let _ = tokio::signal::ctrl_c().await;
        }
        crate::ui::Notify::shutdown(crate::constants::MSG_SHUTDOWN_SIGNAL);
        info!("Shutdown signal received. Cleaning up child processes...");
        crate::core::browser::manager::BrowserManager::destroy_all().await;
        let _ = std::fs::remove_file(&pid_file_clone);
        let _ = std::fs::remove_file(&token_file_clone);
        info!("All browser processes cleaned up.");
    };

    if let Err(e) = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal)
        .await
    {
        let _ = std::fs::remove_file(&pid_file_path);
        let _ = std::fs::remove_file(&token_file_path);
        crate::ui::Notify::error(format!("Server execution error: {:?}", e));
        return Err(e.into());
    }

    let _ = std::fs::remove_file(&pid_file_path);
    let _ = std::fs::remove_file(&token_file_path);
    crate::ui::Notify::shutdown_clean(crate::constants::MSG_SHUTDOWN_CLEAN);
    Ok(())
}

fn find_idle_browser_ids(
    sessions: &[(String, u64)],
    active_job_browsers: &std::collections::HashSet<String>,
    now_secs: u64,
    idle_timeout_secs: u64,
) -> Vec<String> {
    if idle_timeout_secs == 0 {
        return Vec::new();
    }
    sessions
        .iter()
        .filter(|(id, last_seen)| {
            !active_job_browsers.contains(id)
                && now_secs.saturating_sub(*last_seen) >= idle_timeout_secs
        })
        .map(|(id, _)| id.clone())
        .collect()
}

async fn reap_idle_browser_sessions(state: &AppState) {
    let Ok((timeout_secs, active_job_browsers)) = state
        .db
        .read(|db| {
            let timeout = db
                .settings()
                .get_settings()
                .map(|s| u64::from(s.lifecycle.idle_session_timeout_secs))
                .unwrap_or(0);
            let active = if timeout > 0 {
                db.jobs().list_active_browser_ids().unwrap_or_default()
            } else {
                std::collections::HashSet::new()
            };
            Ok((timeout, active))
        })
        .await
    else {
        return;
    };

    if timeout_secs == 0 {
        return;
    }

    let snapshot: Vec<(String, u64)> = {
        let sessions = browser::browser_sessions().read().await;
        sessions
            .iter()
            .map(|(id, s)| (id.clone(), s.last_activity_secs))
            .collect()
    };

    let now_secs = browser::epoch_now_secs();
    for idle_id in find_idle_browser_ids(&snapshot, &active_job_browsers, now_secs, timeout_secs) {
        tracing::info!(
            "Auto-stopping idle browser '{}' after {}s inactivity",
            idle_id,
            timeout_secs
        );
        let _ = crate::core::browser::lifecycle::stop_browser_session(state, &idle_id, false).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_stale_and_live_gateway_pid_guard() {
        let base = std::env::temp_dir().join(format!("operon_pid_guard_{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&base).unwrap();
        let pid_file = base.join("gateway.pid");

        // Missing PID file is recoverable
        assert!(ensure_no_live_gateway(&pid_file).is_ok());

        // Stale non-existent PID is recoverable via real sysinfo lookup
        std::fs::write(&pid_file, "99999999").unwrap();
        assert_eq!(find_live_gateway_pid(&pid_file), None);
        assert!(ensure_no_live_gateway(&pid_file).is_ok());

        // Unrelated live process name is recoverable
        std::fs::write(&pid_file, "424242").unwrap();
        assert!(
            ensure_no_live_gateway_with(&pid_file, 1, |_| Some("notepad.exe".to_string())).is_ok()
        );

        // Self PID (e.g. written by detached parent before child binds) does not block self
        assert!(
            ensure_no_live_gateway_with(&pid_file, 424242, |_| Some("operon.exe".to_string()))
                .is_ok()
        );

        // Live operon/opn process fails fast with explicit error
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
}
