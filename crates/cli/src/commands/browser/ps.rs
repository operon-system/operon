use crate::ui::{Column, OutputFormat, Table, respond_with};

pub async fn handle_ps(format: OutputFormat) -> Result<(), Box<dyn std::error::Error>> {
    let base_dir = crate::core::browser::resolve_data_dir();
    let mut sessions = crate::core::browser::pid_tracker::list_sessions(&base_dir, true);

    if let Some(base_url) = super::active_gateway_base_url().await
        && let Ok(entries) = super::fetch_gateway_browsers(&base_url).await
    {
        for e in entries.into_iter().filter(|e| e.is_running) {
            if !sessions.iter().any(|s| s.profile_id == e.id) {
                let port = e.debugging_port.unwrap_or(0);
                let sess = crate::core::browser::pid_tracker::BrowserSession::new(
                    &e.id,
                    &e.name,
                    e.pid.unwrap_or(0),
                    if port > 0 { "driver" } else { "extension" },
                    port,
                    e.ws_url,
                    false,
                    e.proxy,
                );
                sessions.push(sess);
            }
        }
    }

    respond_with(format, &sessions, |s_list| {
        if s_list.is_empty() {
            println!("No active browser profiles are currently running.");
            return;
        }

        let columns = vec![
            Column::new("Profile").with_priority(1),
            Column::new("ID").with_priority(1),
            Column::new("PID").right_aligned().with_priority(1),
            Column::new("Port").with_priority(2),
            Column::new("Mode").with_priority(3),
            Column::new("Uptime").with_priority(2),
            Column::new("Proxy").with_priority(3),
            Column::new("Status").with_priority(1),
        ];

        let mut table = Table::new(columns);
        for s in &sessions {
            let mode_str = if s.mode == "extension" {
                "stealth"
            } else {
                "cdp"
            };
            let port_str = if s.port > 0 {
                s.port.to_string()
            } else {
                "-".to_string()
            };
            let proxy_str = s.proxy.as_deref().unwrap_or("direct");

            table.add_row(vec![
                s.profile_name.clone(),
                s.profile_id.clone(),
                s.pid.to_string(),
                port_str,
                mode_str.to_string(),
                s.uptime_formatted(),
                proxy_str.to_string(),
                "RUNNING".to_string(),
            ]);
        }
        table.print();
    })
}
