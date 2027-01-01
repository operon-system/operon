use clap::{CommandFactory, Parser};
use operon_core::cli::{Cli, Commands};
use operon_core::commands;
use std::io::IsTerminal;

#[cfg(windows)]
fn init_windows_console_utf8() {
    use windows_sys::Win32::System::Console::{
        ENABLE_VIRTUAL_TERMINAL_PROCESSING, GetConsoleMode, GetStdHandle, STD_ERROR_HANDLE,
        STD_OUTPUT_HANDLE, SetConsoleCP, SetConsoleMode, SetConsoleOutputCP,
    };
    const CP_UTF8: u32 = 65001;
    unsafe {
        SetConsoleOutputCP(CP_UTF8);
        SetConsoleCP(CP_UTF8);
        for std_id in [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
            let handle = GetStdHandle(std_id);
            let mut mode: u32 = 0;
            if GetConsoleMode(handle, &mut mode) != 0 {
                let _ = SetConsoleMode(handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
            }
        }
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(windows)]
    init_windows_console_utf8();

    let cli = Cli::parse();

    // Clean up stale update backups; only check GitHub releases if explicitly opted-in
    operon_core::infrastructure::updater::cleanup_stale_update_files();
    if operon_core::config::SystemConfig::should_auto_check_update() {
        operon_core::infrastructure::updater::spawn_background_update_check();
    }

    let result = match cli.command {
        Some(Commands::Worker { command }) => match command {
            Some(cmd) => commands::gateway::handle(cmd).await,
            None => {
                let mut cmd = Cli::command();
                if let Some(sub) = cmd.find_subcommand_mut("gateway") {
                    let _ = sub.print_help();
                }
                Ok(())
            }
        },
        Some(Commands::Env {
            project,
            check,
            switch,
            list,
            path,
            format,
        }) => {
            let fmt = match format.to_lowercase().as_str() {
                "json" => operon_core::ui::OutputFormat::Json,
                "card" => operon_core::ui::OutputFormat::Card,
                _ => operon_core::ui::OutputFormat::Table,
            };
            commands::env_cmd::handle(project, check, switch, list, path, fmt).await
        }
        Some(Commands::Browser { command }) => match command {
            Some(cmd) => commands::browser::handle(cmd).await,
            None => commands::browser::handle_interactive().await,
        },
        Some(Commands::Secret { command }) => match command {
            Some(cmd) => commands::secret::handle(cmd).await,
            None => {
                let mut cmd = Cli::command();
                if let Some(sub) = cmd.find_subcommand_mut("secret") {
                    let _ = sub.print_help();
                }
                Ok(())
            }
        },
        Some(Commands::Workspace { command }) => commands::workspace::handle(command).await,
        Some(Commands::Desk(args)) => commands::desk::handle(args).await,
        Some(Commands::Web(mut args)) => {
            args.web = true;
            commands::desk::handle(args).await
        }
        Some(Commands::Update(args)) => {
            operon_core::infrastructure::updater::run_update(
                args.desk,
                args.web,
                args.all,
                &args.channel,
                args.yes,
            )
            .await
        }
        Some(Commands::Version) => {
            println!("operon {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some(Commands::Setup(args)) => commands::doctor::run_setup(args).await,
        Some(Commands::Doctor { format }) => {
            commands::doctor::run_doctor(format.resolve().is_json()).await
        }
        Some(Commands::Schema { command }) => commands::schema::handle(command, false).await,
        Some(Commands::Mcp) => commands::mcp::run().await,
        None => {
            let mut cmd = Cli::command();
            let _ = cmd.print_help();
            if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() {
                Ok(())
            } else {
                std::process::exit(2);
            }
        }
    };

    if let Err(e) = result {
        if let Some(io_err) = e.downcast_ref::<std::io::Error>()
            && io_err.kind() == std::io::ErrorKind::Interrupted
        {
            std::process::exit(130);
        }
        operon_core::ui::Notify::error(e);
        std::process::exit(1);
    }

    Ok(())
}
