use crate::cli::CloudSubcommands;
use crate::config::AppConfig;
use crate::infrastructure::cloud::{
    CloudApiClient, CredentialStore, SupabaseAuthClient, WorkspaceInfo, WorkspaceManager,
};
use crate::infrastructure::cloud_reporter::CloudReporter;
use crate::ui::{
    Card, ClackOption, ClackSpinner, OutputFormat, badge_offline, badge_online, clack_cancel,
    clack_intro, clack_password, clack_select, clack_step_warn, clack_text, respond_with,
};
use std::io::IsTerminal;

pub async fn handle(command: CloudSubcommands) -> Result<(), Box<dyn std::error::Error>> {
    match command {
        CloudSubcommands::Login {
            url,
            email,
            password,
            otp,
            code,
            token,
            workspace,
            name,
            api_key,
            format,
        } => login(
            url,
            email,
            password,
            otp,
            code,
            token,
            workspace,
            name,
            api_key,
            format.resolve(),
        )
        .await
        .map_err(|e| e as Box<dyn std::error::Error>),
        CloudSubcommands::Logout => logout().await,
        CloudSubcommands::Whoami { format } => whoami(format.resolve()).await,
        CloudSubcommands::Workspace { command } => {
            crate::commands::workspace::handle(command).await
        }
        CloudSubcommands::Config { edit, show, args } => manage_config(&args, edit, show),
    }
}

pub async fn handle_interactive() -> Result<(), Box<dyn std::error::Error>> {
    use clap::CommandFactory;
    let mut cmd = crate::cli::Cli::command();
    if let Some(sub) = cmd.find_subcommand_mut("auth") {
        let _ = sub.print_help();
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn login(
    url: Option<String>,
    email: Option<String>,
    password: Option<String>,
    otp: bool,
    code: Option<String>,
    token: Option<String>,
    workspace: Option<String>,
    name: Option<String>,
    api_key: Option<String>,
    format: OutputFormat,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let config = AppConfig::load();
    let cloud_url = crate::infrastructure::cloud::resolve_supabase_url(
        config.cloud_url.as_deref(),
        url.as_deref(),
    )?;

    let active_anon_key =
        crate::infrastructure::cloud::resolve_supabase_anon_key(api_key.as_deref())?;

    let client = CloudApiClient::build_http_client();
    let is_tty = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();

    if !format.is_json() && is_tty {
        clack_intro(
            "opn auth login",
            &format!("Cloud Authentication & Device Pairing • {cloud_url}"),
        );
    }

    // 1. Interactive login method resolution if no explicit auth params given
    let (mut auth_email, mut auth_password, mut is_otp, auth_code, mut auth_token) =
        (email, password, otp, code, token);

    if auth_email.is_none() && auth_token.is_none() && !is_otp && is_tty {
        let auth_opts = vec![
            ClackOption::new(
                "Email & Password",
                "Standard operator account login",
                "Email & Password",
            ),
            ClackOption::new(
                "One-Time Passcode (OTP)",
                "6-digit verification code sent via email",
                "One-Time Passcode (OTP)",
            ),
            ClackOption::new(
                "Access Token / JWT",
                "Personal access token or organization enrollment token",
                "Access Token / JWT",
            ),
            ClackOption::new(
                "Anonymous Device Enrollment",
                "Pair desktop runner node without operator session",
                "Anonymous Device Enrollment",
            ),
        ];

        let choice = match clack_select("Select authentication method", &auth_opts, 0, 6)
            .map_err(|e| format!("Failed to read user choice: {}", e))?
        {
            Some(idx) => idx,
            None => {
                clack_cancel("Authentication cancelled.");
                return Ok(());
            }
        };

        match choice {
            0 => {
                let Some(e) = clack_text("Operator Email", Some("admin@operon.tuquet.com"), None)
                    .map_err(|e| format!("Failed to read email: {}", e))?
                else {
                    clack_cancel("Authentication cancelled.");
                    return Ok(());
                };
                let Some(p) = clack_password("Operator Password")
                    .map_err(|e| format!("Failed to read password: {}", e))?
                else {
                    clack_cancel("Authentication cancelled.");
                    return Ok(());
                };
                auth_email = Some(e);
                auth_password = Some(p);
            }
            1 => {
                let Some(e) = clack_text("Operator Email", Some("admin@operon.tuquet.com"), None)
                    .map_err(|e| format!("Failed to read email: {}", e))?
                else {
                    clack_cancel("Authentication cancelled.");
                    return Ok(());
                };
                auth_email = Some(e);
                is_otp = true;
            }
            2 => {
                let Some(t) = clack_text("Supabase Access Token (JWT)", Some("eyJhbGci..."), None)
                    .map_err(|e| format!("Failed to read token: {}", e))?
                else {
                    clack_cancel("Authentication cancelled.");
                    return Ok(());
                };
                auth_token = Some(t);
            }
            3 => {
                // Anonymous device enrollment fallback
            }
            _ => {}
        }
    }

    // 2. Perform Supabase GoTrue Authentication if credentials provided
    let mut maybe_session = None;
    let mut maybe_user_id = None;
    let mut maybe_user_email = None;

    if let Some(tok) = auth_token.as_ref() {
        if tok.contains('.') {
            let sp = if !format.is_json() {
                Some(ClackSpinner::start(
                    "Validating Supabase JWT access token...",
                ))
            } else {
                None
            };
            match SupabaseAuthClient::validate_token(&client, &cloud_url, &active_anon_key, tok)
                .await
            {
                Ok(user) => {
                    if let Some(s) = sp {
                        s.finish(format!(
                            "Authenticated operator: {}",
                            user.email.as_deref().unwrap_or(&user.id)
                        ));
                    }
                    maybe_user_id = Some(user.id);
                    maybe_user_email = user.email;
                    maybe_session = Some((tok.clone(), None, None));
                }
                Err(e) => {
                    if tok.len() < 40 {
                        if let Some(s) = sp {
                            s.clear();
                        }
                    } else {
                        if let Some(s) = sp {
                            s.fail(format!("Token validation failed: {e}"));
                        }
                        return Err(e);
                    }
                }
            }
        }
    } else if is_otp || auth_code.is_some() {
        let email_str = match auth_email.as_deref() {
            Some(e) if !e.trim().is_empty() => e.trim().to_string(),
            _ => {
                if is_tty {
                    let Some(e) = clack_text(
                        "Operator Email for OTP",
                        Some("admin@operon.tuquet.com"),
                        None,
                    )
                    .map_err(|e| format!("Email is required for OTP login: {}", e))?
                    else {
                        clack_cancel("Authentication cancelled.");
                        return Ok(());
                    };
                    e
                } else {
                    return Err("Email is required for OTP login (use --email <email>)".into());
                }
            }
        };

        let otp_code = match auth_code.as_deref() {
            Some(c) if !c.trim().is_empty() => c.trim().to_string(),
            _ => {
                let sp = if !format.is_json() {
                    Some(ClackSpinner::start(format!(
                        "Requesting One-Time Passcode (OTP) for {}...",
                        email_str
                    )))
                } else {
                    None
                };
                SupabaseAuthClient::request_otp(&client, &cloud_url, &active_anon_key, &email_str)
                    .await?;
                if let Some(s) = sp {
                    s.finish(format!(
                        "Verification code dispatched to \x1b[1m{email_str}\x1b[0m"
                    ));
                }

                let Some(code_val) =
                    clack_text("Enter 6-digit Verification Code", Some("123456"), None)
                        .map_err(|e| format!("Failed to read OTP code: {}", e))?
                else {
                    clack_cancel("Authentication cancelled.");
                    return Ok(());
                };
                code_val
            }
        };

        let sp = if !format.is_json() {
            Some(ClackSpinner::start("Verifying One-Time Passcode..."))
        } else {
            None
        };
        let sess = SupabaseAuthClient::verify_otp(
            &client,
            &cloud_url,
            &active_anon_key,
            &email_str,
            &otp_code,
        )
        .await?;
        if let Some(s) = sp {
            s.finish(format!("Verified OTP for \x1b[1m{email_str}\x1b[0m"));
        }
        maybe_user_id = Some(sess.user.id.clone());
        maybe_user_email = sess.user.email.clone().or(Some(email_str));
        maybe_session = Some((sess.access_token, sess.refresh_token, sess.expires_at));
    } else if let Some(email_str) = auth_email.as_deref() {
        let pass_str = match auth_password.as_deref() {
            Some(p) => p.to_string(),
            None => {
                if is_tty {
                    let Some(p) = clack_password("Operator Password")
                        .map_err(|e| format!("Password required for login: {}", e))?
                    else {
                        clack_cancel("Authentication cancelled.");
                        return Ok(());
                    };
                    p
                } else {
                    return Err("Password required for login (use --password <password>)".into());
                }
            }
        };

        let sp = if !format.is_json() {
            Some(ClackSpinner::start(format!(
                "Authenticating operator {}...",
                email_str
            )))
        } else {
            None
        };
        let sess = SupabaseAuthClient::login_with_password(
            &client,
            &cloud_url,
            &active_anon_key,
            email_str,
            &pass_str,
        )
        .await?;
        if let Some(s) = sp {
            s.finish(format!("Authenticated as \x1b[1;32m{email_str}\x1b[0m"));
        }
        maybe_user_id = Some(sess.user.id.clone());
        maybe_user_email = sess
            .user
            .email
            .clone()
            .or_else(|| Some(email_str.to_string()));
        maybe_session = Some((sess.access_token, sess.refresh_token, sess.expires_at));
    }

    // 3. Multi-Workspace Workspace Resolution
    let mut resolved_workspace_id: Option<String> = None;
    let mut resolved_workspace_slug: Option<String> = None;
    let mut resolved_workspace_name: Option<String> = None;
    let mut resolved_workspace_role: Option<String> = None;
    let mut available_workspaces: Option<Vec<WorkspaceInfo>> = None;

    if let (Some(u_id), Some((access_tok, _, _))) = (&maybe_user_id, &maybe_session) {
        let sp = if !format.is_json() {
            Some(ClackSpinner::start(format!(
                "Discovering accessible workspaces for {}...",
                maybe_user_email.as_deref().unwrap_or(u_id)
            )))
        } else {
            None
        };

        match WorkspaceManager::fetch_user_workspaces(
            &client,
            &cloud_url,
            &active_anon_key,
            access_tok,
            u_id,
        )
        .await
        {
            Ok(mut workspaces) => {
                if let Some(s) = sp {
                    s.clear();
                }
                if !workspaces.is_empty() {
                    let active_workspace = if let Some(target) = workspace.as_deref() {
                        WorkspaceManager::resolve_active_workspace(
                            &mut workspaces,
                            Some(target),
                            None,
                        )?
                    } else if workspaces.len() == 1 {
                        &mut workspaces[0]
                    } else if is_tty && !format.is_json() {
                        let ws_opts: Vec<ClackOption> = workspaces
                            .iter()
                            .map(|t| {
                                let role_str = t.role.as_deref().unwrap_or("member");
                                ClackOption::new(
                                    &t.name,
                                    format!("{} • role: {}", t.slug, role_str),
                                    format!("{} ({})", t.name, t.slug),
                                )
                            })
                            .collect();

                        let selected_idx = clack_select(
                            "Select active workspace for this desktop",
                            &ws_opts,
                            0,
                            8,
                        )
                        .ok()
                        .flatten()
                        .unwrap_or(0);
                        &mut workspaces[selected_idx]
                    } else {
                        &mut workspaces[0]
                    };

                    active_workspace.is_active = true;
                    resolved_workspace_id = Some(active_workspace.id.clone());
                    resolved_workspace_slug = Some(active_workspace.slug.clone());
                    resolved_workspace_name = Some(active_workspace.name.clone());
                    resolved_workspace_role = active_workspace.role.clone();
                    available_workspaces = Some(workspaces);
                }
            }
            Err(e) => {
                if let Some(s) = sp {
                    s.clear();
                }
                if !format.is_json() {
                    clack_step_warn(format!(
                        "Could not introspect workspaces: {}. Continuing with default workspace.",
                        e
                    ));
                }
            }
        }
    }

    // 4. Enroll Device with Cloud Control Plane
    let enrollment_token = resolved_workspace_slug
        .as_deref()
        .or(resolved_workspace_id.as_deref())
        .or(workspace.as_deref())
        .or(auth_token.as_deref())
        .or(config.cloud_enrollment_token.as_deref());

    let bearer_jwt = maybe_session.as_ref().map(|(tok, _, _)| tok.as_str());

    let sp = if !format.is_json() {
        Some(ClackSpinner::start("Pairing device with Cloud..."))
    } else {
        None
    };

    let mut device_creds = match CloudReporter::login(
        &cloud_url,
        enrollment_token,
        name.as_deref(),
        &config.data_dir,
        bearer_jwt,
    )
    .await
    {
        Ok(creds) => {
            if let Some(s) = sp {
                s.finish(format!(
                    "Desktop '{}' enrolled ({})",
                    creds.name, creds.device_id
                ));
            }
            creds
        }
        Err(e) => {
            if let Some(s) = sp {
                s.fail(format!("Device pairing failed: {e}"));
            }
            return Err(format!("Device pairing failed: {}", e).into());
        }
    };

    // 5. Update and persist unified session in ~/.operon/system/.identity.json
    device_creds.api_key = Some(active_anon_key.clone());
    device_creds.user_id = maybe_user_id.clone();
    device_creds.email = maybe_user_email.clone();
    if let Some((access_tok, refresh_tok, exp_at)) = maybe_session {
        device_creds.access_token = Some(access_tok);
        device_creds.refresh_token = refresh_tok;
        device_creds.token_expires_at = exp_at;
    }
    if resolved_workspace_id.is_some() {
        device_creds.workspace_id = resolved_workspace_id;
    }
    device_creds.workspace_slug = resolved_workspace_slug;
    device_creds.workspace_name = resolved_workspace_name;
    device_creds.workspace_role = resolved_workspace_role;
    device_creds.available_workspaces = available_workspaces;

    CredentialStore::save(&config.data_dir, &device_creds).await?;

    let is_authenticated = device_creds.has_user_session();
    let badge_status = if is_authenticated {
        "AUTHENTICATED & PAIRED"
    } else {
        "ENROLLED"
    };

    // 6. Delegate presentation rendering (SRP)
    present_login_success(
        &device_creds,
        &cloud_url,
        is_authenticated,
        badge_status,
        format,
    )
}

pub async fn logout() -> Result<(), Box<dyn std::error::Error>> {
    let config = AppConfig::load();
    match CloudReporter::logout(&config.data_dir).await {
        Ok(logged_out) => {
            present_logout(logged_out);
            Ok(())
        }
        Err(e) => Err(format!("Logout failed: {}", e).into()),
    }
}

pub async fn whoami(format: OutputFormat) -> Result<(), Box<dyn std::error::Error>> {
    let config = AppConfig::load();
    let maybe_creds = CloudReporter::whoami(&config.data_dir).await;
    present_whoami(maybe_creds, format)
}

// ----------------------------------------------------------------------------
// Presenters: Dedicated UI & Output Rendering Functions (Single Responsibility)
// ----------------------------------------------------------------------------

fn present_login_success(
    device_creds: &crate::infrastructure::cloud::DeviceCredentials,
    cloud_url: &str,
    is_authenticated: bool,
    badge_status: &str,
    format: OutputFormat,
) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let payload = serde_json::json!({
        "success": true,
        "authenticated": is_authenticated,
        "device_id": device_creds.device_id,
        "device_name": device_creds.name,
        "operator_email": device_creds.email,
        "operator_id": device_creds.user_id,
        "active_workspace": {
            "id": device_creds.workspace_id,
            "name": device_creds.workspace_name.as_deref().unwrap_or("Personal Workspace"),
            "slug": device_creds.workspace_slug.as_deref().unwrap_or("default"),
            "role": device_creds.workspace_role.as_deref().unwrap_or("owner")
        },
        "endpoint": device_creds.cloud_url.as_deref().unwrap_or(cloud_url)
    });

    respond_with(format, &payload, |_| {
        let mut card = Card::new("TQ AUTH");
        card.with_badge(badge_online(badge_status));
        card.with_min_width(68);

        if let Some(email_val) = device_creds.email.as_deref() {
            card.add_kv("Operator Account", email_val);
        }
        if let Some(user_val) = device_creds.user_id.as_deref() {
            card.add_kv("Operator ID", user_val);
        }
        card.add_kv(
            "Active Workspace",
            device_creds
                .workspace_name
                .as_deref()
                .unwrap_or("Personal Workspace"),
        );
        if let Some(slug_val) = device_creds.workspace_slug.as_deref() {
            card.add_kv("Workspace Slug", slug_val);
        }
        if let Some(role_val) = device_creds.workspace_role.as_deref() {
            card.add_kv("Workspace Role", role_val);
        }
        card.add_kv("Device ID", &device_creds.device_id);
        card.add_kv("Device Name", &device_creds.name);
        card.add_kv(
            "Endpoint",
            device_creds.cloud_url.as_deref().unwrap_or(cloud_url),
        );
        card.with_footer("Device successfully paired with Cloud");

        println!();
        card.print();
        println!();
    })
    .map_err(|e| {
        Box::new(std::io::Error::other(e.to_string())) as Box<dyn std::error::Error + Send + Sync>
    })
}

fn present_logout(logged_out: bool) {
    if logged_out {
        let mut card = Card::new("CLOUD");
        card.with_badge(badge_offline("LOGGED OUT"));
        card.with_min_width(64);
        card.add_line("Removed local cloud pairing credentials and session identity.");
        card.with_footer("Run 'opn auth login' to authenticate with Cloud");
        println!();
        card.print();
        println!();
    } else {
        let mut card = Card::new("CLOUD");
        card.with_badge(badge_offline("DISCONNECTED"));
        card.with_min_width(64);
        card.add_line("No active cloud session found on this machine.");
        println!();
        card.print();
        println!();
    }
}

fn present_whoami(
    maybe_creds: Option<crate::infrastructure::cloud::DeviceCredentials>,
    format: OutputFormat,
) -> Result<(), Box<dyn std::error::Error>> {
    if let Some(creds) = maybe_creds {
        let payload = serde_json::json!({
            "enrolled": true,
            "authenticated": creds.has_user_session(),
            "device_id": creds.device_id,
            "device_name": creds.name,
            "operator_email": creds.email,
            "operator_id": creds.user_id,
            "workspace_id": creds.workspace_id.as_deref().unwrap_or("Personal Workspace"),
            "workspace_name": creds.workspace_name,
            "workspace_slug": creds.workspace_slug,
            "workspace_role": creds.workspace_role,
            "endpoint": creds.cloud_url.as_deref().unwrap_or("(not configured)"),
            "token_expires_at": creds.token_expires_at,
            "enrolled_at": creds.registered_at
        });

        respond_with(format, &payload, |_| {
            let is_prod = creds
                .cloud_url
                .as_deref()
                .map(|u| u.contains("dswhacsoaxgpfnkaxnhz") || u.contains("supabase"))
                .unwrap_or(false);
            let badge_text = if creds.has_user_session() {
                if is_prod {
                    "AUTHENTICATED (PROD)"
                } else {
                    "AUTHENTICATED"
                }
            } else if is_prod {
                "ENROLLED (PROD)"
            } else {
                "ENROLLED"
            };

            let mut card = Card::new("CLOUD IDENTITY");
            card.with_badge(badge_online(badge_text));
            card.with_min_width(68);

            if let Some(email) = creds.email.as_deref() {
                card.add_kv("Operator Account", email);
            }
            if let Some(user_id) = creds.user_id.as_deref() {
                card.add_kv("Operator ID", user_id);
            }
            if let Some(workspace_name) = creds.workspace_name.as_deref() {
                card.add_kv("Active Workspace", workspace_name);
            }
            if let Some(slug) = creds.workspace_slug.as_deref() {
                card.add_kv("Workspace Slug", slug);
            }
            if let Some(role) = creds.workspace_role.as_deref() {
                card.add_kv("Workspace Role", role);
            }
            card.add_kv("Device ID", &creds.device_id);
            card.add_kv("Device Name", &creds.name);
            card.add_kv(
                "Workspace ID",
                creds
                    .workspace_id
                    .as_deref()
                    .unwrap_or("Personal Workspace"),
            );
            card.add_kv(
                "Endpoint",
                creds.cloud_url.as_deref().unwrap_or("(not configured)"),
            );

            if let Some(exp) = creds.token_expires_at {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                let remaining_secs = exp - now;
                if remaining_secs > 0 {
                    let mins = remaining_secs / 60;
                    card.add_kv("Session Status", format!("Valid ({}m remaining)", mins));
                } else {
                    card.add_kv("Session Status", "Expired (auto-refreshed on demand)");
                }
            }

            card.with_footer(
                "Run 'opn auth workspace' to view available multi-workspace workspaces",
            );
            println!();
            card.print();
            println!();
        })
    } else {
        let payload = serde_json::json!({
            "enrolled": false,
            "authenticated": false,
            "message": "Device not enrolled with cloud control plane. Run 'opn auth login' to authenticate."
        });

        respond_with(format, &payload, |_| {
            let mut card = Card::new("CLOUD IDENTITY");
            card.with_badge(badge_offline("DISCONNECTED"));
            card.with_min_width(64);
            card.add_line("Device not enrolled with cloud control plane.");
            card.with_footer("Run 'opn auth login' to authenticate with Cloud");
            println!();
            card.print();
            println!();
        })
    }
}

pub fn manage_config(
    args: &[String],
    edit: bool,
    show: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    crate::config::ConfigController::handle_dispatch("system", args, edit, show)
        .map_err(|e| format!("{}", e).into())
}
