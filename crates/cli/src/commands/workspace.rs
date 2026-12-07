//! `opn workspace` — Manage local workspaces backed by SQLite / local daemon.

use crate::cli::WorkspaceSubcommands;
use crate::commands::browser::{active_daemon_base_url, daemon_http_client};
use crate::infrastructure::db::{
    CreateWorkspaceRecord, DEFAULT_WORKSPACE_ID, DeleteWorkspaceOutcome, WorkspaceRecord,
    is_valid_workspace_slug, normalize_workspace_slug, open_persistent_db,
};
use crate::ui::{Column, Notify, Table};
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DaemonWorkspaceListResponse {
    active_workspace_id: String,
    items: Vec<WorkspaceRecord>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DaemonSwitchResponse {
    active_workspace_id: String,
    workspace: WorkspaceRecord,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DaemonErrorBody {
    error: Option<String>,
    message: Option<String>,
}

fn data_dir() -> String {
    crate::config::AppConfig::load().data_dir
}

async fn extract_http_error(resp: reqwest::Response) -> String {
    let status = resp.status();
    if let Ok(body) = resp.json::<DaemonErrorBody>().await
        && let Some(msg) = body.message.or(body.error)
    {
        return format!("HTTP {status}: {msg}");
    }
    format!("Daemon returned HTTP {status}")
}

fn print_workspace_list(
    items: &[WorkspaceRecord],
    active_id: &str,
    as_json: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "activeWorkspaceId": active_id,
                "items": items,
            }))?
        );
        return Ok(());
    }

    if items.is_empty() {
        println!("No workspaces found.");
        return Ok(());
    }

    let columns = vec![
        Column::new("Active").with_priority(1),
        Column::new("ID").with_priority(1),
        Column::new("Name").with_priority(1),
        Column::new("Slug").with_priority(1),
        Column::new("Plan").with_priority(2),
        Column::new("Status").with_priority(2),
    ];
    let mut table = Table::new(columns);
    for ws in items {
        let marker = if ws.id == active_id { "*" } else { "" };
        table.add_row(vec![
            marker.to_string(),
            ws.id.clone(),
            ws.name.clone(),
            ws.slug.clone(),
            ws.plan.clone(),
            ws.status.clone(),
        ]);
    }
    table.print();
    Ok(())
}

pub async fn handle(
    command: Option<WorkspaceSubcommands>,
) -> Result<(), Box<dyn std::error::Error>> {
    let cmd = command.unwrap_or(WorkspaceSubcommands::List {
        format: crate::ui::FormatArgs::default(),
    });

    match cmd {
        WorkspaceSubcommands::List { format } => {
            let as_json = format.resolve().is_json();
            if let Some(base_url) = active_daemon_base_url().await {
                let client = daemon_http_client(5)?;
                let resp = client
                    .get(format!("{base_url}/api/v1/system/workspaces"))
                    .send()
                    .await?;
                if !resp.status().is_success() {
                    return Err(extract_http_error(resp).await.into());
                }
                let payload = resp.json::<DaemonWorkspaceListResponse>().await?;
                return print_workspace_list(&payload.items, &payload.active_workspace_id, as_json);
            }

            let db = open_persistent_db(&data_dir())?;
            let repo = db.workspaces();
            let items = repo.list_workspaces()?;
            let active_id = repo.get_active_workspace_id()?;
            print_workspace_list(&items, &active_id, as_json)
        }

        WorkspaceSubcommands::Current { format } => {
            let as_json = format.resolve().is_json();
            let (items, active_id) = if let Some(base_url) = active_daemon_base_url().await {
                let client = daemon_http_client(5)?;
                let resp = client
                    .get(format!("{base_url}/api/v1/system/workspaces"))
                    .send()
                    .await?;
                if !resp.status().is_success() {
                    return Err(extract_http_error(resp).await.into());
                }
                let payload = resp.json::<DaemonWorkspaceListResponse>().await?;
                (payload.items, payload.active_workspace_id)
            } else {
                let db = open_persistent_db(&data_dir())?;
                let repo = db.workspaces();
                (repo.list_workspaces()?, repo.get_active_workspace_id()?)
            };

            let current = items.into_iter().find(|w| w.id == active_id);
            if as_json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&serde_json::json!({
                        "activeWorkspaceId": active_id,
                        "workspace": current,
                    }))?
                );
            } else if let Some(ws) = current {
                println!("{} ({}) [{}]", ws.name, ws.slug, ws.id);
            } else {
                println!("{active_id}");
            }
            Ok(())
        }

        WorkspaceSubcommands::Create { name, slug, plan } => {
            let clean_name = name.trim().to_string();
            if clean_name.chars().count() < 2 {
                return Err("Workspace name must be at least 2 characters.".into());
            }
            let clean_slug = normalize_workspace_slug(slug.as_deref().unwrap_or(&clean_name));
            if !is_valid_workspace_slug(&clean_slug) {
                return Err(
                    "Workspace slug must be 2-48 lowercase alphanumeric characters or hyphens."
                        .into(),
                );
            }

            if let Some(base_url) = active_daemon_base_url().await {
                let client = daemon_http_client(5)?;
                let resp = client
                    .post(format!("{base_url}/api/v1/system/workspaces"))
                    .json(&serde_json::json!({
                        "name": clean_name,
                        "slug": clean_slug,
                        "plan": plan.as_deref().unwrap_or("local"),
                    }))
                    .send()
                    .await?;
                if !resp.status().is_success() {
                    return Err(extract_http_error(resp).await.into());
                }
                let created = resp.json::<WorkspaceRecord>().await?;
                Notify::success(format!(
                    "Created workspace '{}' ({}) [{}]",
                    created.name, created.slug, created.id
                ));
                return Ok(());
            }

            let db = open_persistent_db(&data_dir())?;
            let repo = db.workspaces();
            if repo.slug_exists(&clean_slug, None)? {
                return Err(format!("Workspace slug '{}' already exists.", clean_slug).into());
            }
            let created = repo.create_workspace(&CreateWorkspaceRecord {
                id: None,
                name: &clean_name,
                slug: &clean_slug,
                plan: plan.as_deref(),
                status: Some("active"),
                avatar_url: None,
                created_by: Some("local"),
            })?;
            Notify::success(format!(
                "Created workspace '{}' ({}) [{}]",
                created.name, created.slug, created.id
            ));
            Ok(())
        }

        WorkspaceSubcommands::Switch { target } => {
            if let Some(base_url) = active_daemon_base_url().await {
                let client = daemon_http_client(5)?;
                let resp = client
                    .post(format!("{base_url}/api/v1/system/workspaces/switch"))
                    .json(&serde_json::json!({ "workspaceId": target }))
                    .send()
                    .await?;
                if !resp.status().is_success() {
                    return Err(extract_http_error(resp).await.into());
                }
                let switched = resp.json::<DaemonSwitchResponse>().await?;
                Notify::success(format!(
                    "Switched active workspace to '{}' ({}) [{}]",
                    switched.workspace.name, switched.workspace.slug, switched.active_workspace_id
                ));
                return Ok(());
            }

            let db = open_persistent_db(&data_dir())?;
            let repo = db.workspaces();
            let Some(ws) = repo.get_workspace(&target)? else {
                return Err(format!("Workspace '{}' not found.", target).into());
            };
            if ws.status != "active" {
                return Err(format!(
                    "Workspace '{}' is {} and cannot be activated.",
                    ws.name, ws.status
                )
                .into());
            }
            repo.set_active_workspace_id(&ws.id)?;
            Notify::success(format!(
                "Switched active workspace to '{}' ({}) [{}]",
                ws.name, ws.slug, ws.id
            ));
            Ok(())
        }

        WorkspaceSubcommands::Delete { target, yes } => {
            if let Some(base_url) = active_daemon_base_url().await {
                if !yes {
                    return Err("Pass --yes (-y) to confirm deleting a workspace and its owned browsers, proxies, and tasks.".into());
                }
                let client = daemon_http_client(10)?;
                let resp = client
                    .delete(format!(
                        "{base_url}/api/v1/system/workspaces/{}",
                        target.trim()
                    ))
                    .send()
                    .await?;
                if !resp.status().is_success() {
                    return Err(extract_http_error(resp).await.into());
                }
                Notify::success(format!("Deleted workspace '{}'.", target.trim()));
                return Ok(());
            }

            if !yes {
                return Err("Pass --yes (-y) to confirm deleting a workspace and its owned browsers, proxies, and tasks.".into());
            }
            let cfg_data_dir = data_dir();
            let db = open_persistent_db(&cfg_data_dir)?;
            let repo = db.workspaces();
            let Some(ws) = repo.get_workspace(&target)? else {
                return Err(format!("Workspace '{}' not found.", target).into());
            };
            if ws.id == DEFAULT_WORKSPACE_ID {
                return Err("Default local workspace cannot be deleted.".into());
            }
            match repo.delete_workspace_cascade(&ws.id)? {
                DeleteWorkspaceOutcome::Deleted { browser_ids } => {
                    let profiles_root = browser::BrowserProfile::default_profiles_dir();
                    for bid in browser_ids {
                        let legacy = PathBuf::from(&cfg_data_dir)
                            .join("browser/profiles")
                            .join(&bid);
                        let ssot = profiles_root.join(&bid);
                        let _ = std::fs::remove_dir_all(&legacy);
                        let _ = std::fs::remove_dir_all(&ssot);
                    }
                    Notify::success(format!("Deleted workspace '{}' ({}).", ws.name, ws.slug));
                    Ok(())
                }
                DeleteWorkspaceOutcome::CannotDeleteDefault => {
                    Err("Default local workspace cannot be deleted.".into())
                }
                DeleteWorkspaceOutcome::CannotDeleteLast => {
                    Err("Cannot delete the last remaining workspace.".into())
                }
                DeleteWorkspaceOutcome::NotFound => {
                    Err(format!("Workspace '{}' not found.", target).into())
                }
            }
        }
    }
}
