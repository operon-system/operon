use crate::ui::{Card, badge_unreachable};

pub async fn handle_stop(
    profile_query: Option<String>,
    all: bool,
    force: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let base_dir = crate::core::browser::resolve_data_dir();
    let gateway_url = super::active_gateway_base_url().await;

    if all {
        let mut terminated = Vec::new();

        if let Some(ref base_url) = gateway_url
            && let Ok(entries) = super::fetch_gateway_browsers(base_url).await
        {
            let running: Vec<_> = entries.into_iter().filter(|e| e.is_running).collect();
            if !running.is_empty() {
                let client = super::gateway_http_client(15)?;
                let resp = client
                    .delete(format!("{base_url}/api/v1/browsers/sessions"))
                    .send()
                    .await?;
                if resp.status().is_success() {
                    for e in running {
                        terminated.push(format!(
                            "{} (PID: {})",
                            e.name,
                            e.pid.map(|p| p.to_string()).unwrap_or_else(|| "-".into())
                        ));
                    }
                }
            }
        }

        let sessions = crate::core::browser::pid_tracker::list_sessions(&base_dir, true);
        if sessions.is_empty() && terminated.is_empty() {
            println!();
            let mut card = Card::new("STOP BROWSER PROFILES");
            card.with_badge(badge_unreachable("IDLE"));
            card.with_min_width(68);
            card.add_line("No active browser profiles are currently running.");
            card.print();
            println!();
            return Ok(());
        }

        for s in &sessions {
            if crate::core::browser::pid_tracker::terminate_session(s, &base_dir, force)
                .await
                .is_ok()
            {
                terminated.push(format!("{} (PID: {})", s.profile_name, s.pid));
            }
        }

        for t in &terminated {
            println!("Stopped browser {}.", t);
        }
        return Ok(());
    }

    let gateway_entries = match gateway_url {
        Some(ref base_url) => super::fetch_gateway_browsers(base_url)
            .await
            .unwrap_or_default(),
        None => Vec::new(),
    };

    let target = match profile_query {
        Some(t) => t,
        None => {
            let mut active_names: Vec<String> = gateway_entries
                .iter()
                .filter(|e| e.is_running)
                .map(|e| e.name.clone())
                .collect();
            for s in crate::core::browser::pid_tracker::list_sessions(&base_dir, true) {
                if !active_names.iter().any(|n| n == &s.profile_name) {
                    active_names.push(s.profile_name);
                }
            }
            if active_names.is_empty() {
                crate::ui::Notify::info("No browser profiles are currently running.");
                return Ok(());
            }
            eprintln!(
                "Specify a profile to stop: opn browser stop <profile_name|profile_id>, or stop all with '--all'."
            );
            eprintln!("Active profiles: {}", active_names.join(", "));
            return Ok(());
        }
    };

    if let Some(ref base_url) = gateway_url
        && let Some(entry) = super::resolve_gateway_browser(&gateway_entries, &target)
        && entry.is_running
    {
        let client = super::gateway_http_client(15)?;
        let resp = client
            .delete(format!(
                "{base_url}/api/v1/browsers/{}/session?force={force}",
                entry.id
            ))
            .send()
            .await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let detail = resp.text().await.unwrap_or_default();
            return Err(
                format!("Gateway failed to stop '{}' ({status}): {detail}", entry.id).into(),
            );
        }
        println!(
            "Stopped browser [{}] via gateway (pid: {}).",
            entry.id,
            entry
                .pid
                .map(|p| p.to_string())
                .unwrap_or_else(|| "-".into())
        );
        return Ok(());
    }

    if let Some(session) =
        crate::core::browser::pid_tracker::find_active_session(&target, &base_dir)
    {
        let pid = session.pid;
        let p_id = session.profile_id.clone();

        crate::core::browser::pid_tracker::terminate_session(&session, &base_dir, force).await?;

        println!("Stopped browser [{}] (pid: {}).", p_id, pid);
    } else {
        crate::ui::Notify::error(format!(
            "No running browser profile found matching '{}'.",
            target
        ));
        eprintln!("Run 'opn browser ps' to view active profiles.\n");
        return Err(format!("Running profile '{}' not found", target).into());
    }

    Ok(())
}
