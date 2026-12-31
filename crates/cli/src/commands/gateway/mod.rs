#[allow(clippy::module_inception)]
pub mod logs;
mod monitors;
mod pid;
pub mod supervisor;
pub mod tools;

pub use logs::show_logs;
pub use supervisor::{
    check_status, get_log_file_path, get_pid_file_path, is_valid_gateway_name, restart_gateway,
    run_server, stop_gateway,
};
pub(crate) use tools::create_enrollment_in_db;
pub use tools::{
    EnrollDeviceOptions, enroll_device, export_openapi, list_tokens, manage_config,
    print_probe_manifest, revoke_token,
};

use crate::cli::WorkerSubcommands;

pub async fn handle(command: WorkerSubcommands) -> Result<(), Box<dyn std::error::Error>> {
    match command {
        WorkerSubcommands::Start {
            host,
            port,
            detach,
            data_dir,
            log_level,
        } => run_server(host, port, detach, data_dir, log_level).await,
        WorkerSubcommands::Stop { force } => stop_gateway(force).await,
        WorkerSubcommands::Restart { detach } => restart_gateway(detach).await,
        WorkerSubcommands::Status { url, format } => {
            let target_url = url.unwrap_or_else(|| {
                let host = std::env::var(crate::constants::ENV_GATEWAY_HOST)
                    .unwrap_or_else(|_| crate::constants::DEFAULT_HOST.to_string());
                let port = std::env::var(crate::constants::ENV_GATEWAY_PORT)
                    .unwrap_or_else(|_| crate::constants::DEFAULT_GATEWAY_PORT.to_string());
                format!("http://{}:{}", host, port)
            });
            check_status(&target_url, format.resolve()).await
        }
        WorkerSubcommands::Logs { follow, lines } => show_logs(follow, lines).await,
        WorkerSubcommands::Probe => print_probe_manifest(),
        WorkerSubcommands::ExportOpenapi { output } => export_openapi(&output),
        WorkerSubcommands::Config { edit, show, args } => manage_config(&args, edit, show),
        WorkerSubcommands::Enroll {
            name,
            url,
            expires_days,
            web_url,
            allow_insecure_http,
            format,
        } => enroll_device(
            EnrollDeviceOptions {
                allow_insecure_http,
                expires_days,
                name,
                url,
                web_url,
            },
            format.resolve().is_json(),
        ),
        WorkerSubcommands::Tokens { format } => list_tokens(format.resolve().is_json()),
        WorkerSubcommands::Revoke { id } => revoke_token(&id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_valid_gateway_name() {
        // Valid gateway binary names: operon (primary) and opn (CLI alias), case-insensitive
        assert!(is_valid_gateway_name("operon"));
        assert!(is_valid_gateway_name("operon.exe"));
        assert!(is_valid_gateway_name("OPERON.EXE"));
        assert!(is_valid_gateway_name("opn"));
        assert!(is_valid_gateway_name("opn.exe"));
        assert!(is_valid_gateway_name("OPN.EXE"));
        assert!(is_valid_gateway_name("  opn.exe  "));

        // Non-gateway applications must be rejected
        assert!(!is_valid_gateway_name("chrome.exe"));
        assert!(!is_valid_gateway_name("notepad.exe"));
        assert!(!is_valid_gateway_name("svchost.exe"));
        assert!(!is_valid_gateway_name("cmd.exe"));
        assert!(!is_valid_gateway_name("powershell.exe"));
    }

    #[tokio::test]
    async fn test_socket2_reuseaddr_and_listener() {
        let socket = socket2::Socket::new(socket2::Domain::IPV4, socket2::Type::STREAM, None)
            .expect("Failed to create socket2 socket");
        socket
            .set_reuse_address(true)
            .expect("Failed to set SO_REUSEADDR");
        socket
            .set_nonblocking(true)
            .expect("Failed to set nonblocking");
        let addr: std::net::SocketAddr = "127.0.0.1:0".parse().expect("Failed to parse addr");
        socket.bind(&addr.into()).expect("Failed to bind socket");
        socket.listen(128).expect("Failed to listen on socket");

        let std_listener: std::net::TcpListener = socket.into();
        let listener = tokio::net::TcpListener::from_std(std_listener)
            .expect("Failed to convert std TcpListener to tokio TcpListener");
        assert!(listener.local_addr().is_ok());
    }
}
