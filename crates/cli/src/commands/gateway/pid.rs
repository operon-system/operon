use std::path::{Path, PathBuf};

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

pub(super) fn read_pid_file(pid_file: &Path) -> Option<u32> {
    std::fs::read_to_string(pid_file)
        .ok()
        .and_then(|c| c.trim().parse::<u32>().ok())
}

pub fn is_valid_gateway_name(raw_name: &str) -> bool {
    let name = raw_name.trim().to_lowercase();
    let base = name.strip_suffix(".exe").unwrap_or(&name);
    base == "operon" || base == "opn"
}

pub fn is_gateway_start_cmd(args: &[String]) -> bool {
    args.windows(2)
        .any(|pair| matches!(pair[0].as_str(), "gateway" | "worker") && pair[1].as_str() == "start")
}

fn lookup_process_name(pid: u32) -> Option<String> {
    let mut sys = sysinfo::System::new().ok()?;
    let sys_pid = sysinfo::Pid::from(pid as usize);
    sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&[sys_pid]), true);
    sys.process(sys_pid)
        .map(|p| p.name().to_string_lossy().to_string())
}

pub(super) fn find_live_gateway_pid_with<F>(
    pid_file: &Path,
    self_pid: u32,
    lookup_name: F,
) -> Option<u32>
where
    F: FnOnce(u32) -> Option<String>,
{
    let pid = read_pid_file(pid_file)?;
    if pid == self_pid {
        return None;
    }
    let name = lookup_name(pid)?;
    is_valid_gateway_name(&name).then_some(pid)
}

pub fn find_live_gateway_pid(pid_file: &Path) -> Option<u32> {
    find_live_gateway_pid_with(pid_file, std::process::id(), lookup_process_name)
}

pub(super) fn ensure_no_live_gateway_with<F>(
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

pub(super) fn is_port_free(host: &str, port: u16) -> bool {
    std::net::TcpListener::bind((host, port)).is_ok()
}

pub(super) async fn wait_for_gateway_stopped(pids: &[u32], host: &str, port: u16) {
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        let pids_owned = pids.to_vec();
        let host_owned = host.to_string();
        let stopped = tokio::task::spawn_blocking(move || {
            let any_alive = if pids_owned.is_empty() {
                false
            } else if let Ok(mut sys) = sysinfo::System::new() {
                let sys_pids: Vec<sysinfo::Pid> = pids_owned
                    .iter()
                    .map(|&p| sysinfo::Pid::from(p as usize))
                    .collect();
                sys.refresh_processes(sysinfo::ProcessesToUpdate::Some(&sys_pids), false);
                sys_pids.iter().any(|sp| sys.process(*sp).is_some())
            } else {
                false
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
