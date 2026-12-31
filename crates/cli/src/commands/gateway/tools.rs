use std::path::Path;

pub fn print_probe_manifest() -> Result<(), Box<dyn std::error::Error>> {
    let manifest = serde_json::json!({
        "protocol": crate::constants::PROTOCOL_BROWSER_V1,
        "name": "gateway",
        "version": env!("CARGO_PKG_VERSION"),
        "engine": "operon-local-gateway",
        "status": "ready",
        "capabilities": [
            "browser:chromium",
            "isolation:profile_sandbox",
            "headless"
        ],
        "plugin_type": "local_gateway"
    });
    println!("{}", serde_json::to_string(&manifest)?);
    Ok(())
}

pub fn export_openapi(output_path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    use utoipa::OpenApi;
    let openapi = crate::api::routes::ApiDoc::openapi();
    let json = openapi.to_pretty_json()?;
    if let Some(parent) = output_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    std::fs::write(output_path, json)?;
    println!("OpenAPI spec successfully exported to {:?}", output_path);
    Ok(())
}

pub fn manage_config(
    args: &[String],
    edit: bool,
    show: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    crate::config::ConfigController::handle_dispatch("runner", args, edit, show)
}

pub struct EnrollDeviceOptions {
    pub allow_insecure_http: bool,
    pub expires_days: u32,
    pub name: String,
    pub url: String,
    pub web_url: String,
}

pub(crate) fn create_enrollment_in_db(
    data_dir: &str,
    opts: &EnrollDeviceOptions,
) -> Result<
    (crate::infrastructure::db::AccessTokenRecord, String, String),
    Box<dyn std::error::Error>,
> {
    let clean_name = opts.name.trim();
    if clean_name.is_empty() || clean_name.len() > 100 {
        return Err("Node name must be between 1 and 100 characters.".into());
    }
    if opts.expires_days == 0 || opts.expires_days > 3650 {
        return Err("--expires-days must be between 1 and 3650.".into());
    }
    let gateway_url = crate::core::gateway_auth::validate_enrollment_gateway_url(
        &opts.url,
        opts.allow_insecure_http,
    )?;
    let web_url = crate::core::gateway_auth::validate_enrollment_gateway_url(&opts.web_url, false)?;

    let (raw_token, token_prefix, token_hash) = crate::core::gateway_auth::generate_access_token();
    let now = chrono::Utc::now();
    let created_at = now.to_rfc3339();
    let expires_at = (now + chrono::Duration::days(i64::from(opts.expires_days))).to_rfc3339();
    let id = uuid::Uuid::new_v4().to_string();

    let db = crate::infrastructure::db::open_persistent_db(data_dir)?;
    let record = db.access_tokens().create(
        &id,
        clean_name,
        &token_prefix,
        &token_hash,
        Some(&expires_at),
        &created_at,
    )?;
    let enroll_url = crate::core::gateway_auth::build_enrollment_url(
        &web_url,
        clean_name,
        &gateway_url,
        &raw_token,
    );
    Ok((record, gateway_url, enroll_url))
}

pub fn enroll_device(
    opts: EnrollDeviceOptions,
    as_json: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let config = crate::config::AppConfig::load();
    let (record, gateway_url, enroll_url) = create_enrollment_in_db(&config.data_dir, &opts)?;

    if opts.allow_insecure_http && gateway_url.starts_with("http://") {
        eprintln!(
            "Warning: enrolling insecure HTTP origin ({gateway_url}). Bearer tokens are sent unencrypted."
        );
    }

    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({
                "id": record.id,
                "name": record.name,
                "tokenPrefix": record.token_prefix,
                "expiresAt": record.expires_at,
                "gatewayUrl": gateway_url,
                "enrollmentUrl": enroll_url,
            }))?
        );
        return Ok(());
    }

    println!("Enrolled workstation: {}", record.name);
    println!("Token ID:             {}", record.id);
    println!("Token prefix:         {}", record.token_prefix);
    println!(
        "Expires at:           {}",
        record.expires_at.as_deref().unwrap_or("never")
    );
    println!("Gateway URL:          {gateway_url}");
    println!("Enrollment link:\n  {enroll_url}");
    println!("Revoke later with:    opn gateway revoke {}", record.id);
    Ok(())
}

pub fn list_tokens(as_json: bool) -> Result<(), Box<dyn std::error::Error>> {
    let config = crate::config::AppConfig::load();
    let db = crate::infrastructure::db::open_persistent_db(&config.data_dir)?;
    let items = db.access_tokens().list()?;

    if as_json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({ "items": items }))?
        );
        return Ok(());
    }

    if items.is_empty() {
        println!("No access tokens issued.");
        return Ok(());
    }

    println!(
        "{:<36}  {:<18}  {:<14}  {:<8}  EXPIRES",
        "ID", "NAME", "PREFIX", "STATUS"
    );
    for item in items {
        println!(
            "{:<36}  {:<18}  {:<14}  {:<8}  {}",
            item.id,
            item.name,
            item.token_prefix,
            item.status,
            item.expires_at.as_deref().unwrap_or("never"),
        );
    }
    Ok(())
}

pub fn revoke_token(id: &str) -> Result<(), Box<dyn std::error::Error>> {
    let clean_id = id.trim();
    if clean_id.is_empty() {
        return Err("Token ID is required.".into());
    }
    let config = crate::config::AppConfig::load();
    let db = crate::infrastructure::db::open_persistent_db(&config.data_dir)?;
    let now = chrono::Utc::now().to_rfc3339();
    let Some(updated) = db.access_tokens().revoke(clean_id, &now)? else {
        return Err(format!("Access token '{clean_id}' not found.").into());
    };
    println!(
        "Revoked access token '{}' ({}, status: {}).",
        updated.name, updated.id, updated.status
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enroll_list_and_revoke_round_trip() {
        let tmp = std::env::temp_dir().join(format!("operon-enroll-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).expect("create temp data dir");
        let data_dir = tmp.to_string_lossy().to_string();

        let opts = EnrollDeviceOptions {
            allow_insecure_http: false,
            expires_days: 30,
            name: "PC Home".to_string(),
            url: "https://pc-home.ts.net/".to_string(),
            web_url: "https://browser.tuquet.com".to_string(),
        };
        let (record, gw_url, enroll_url) = create_enrollment_in_db(&data_dir, &opts).unwrap();
        assert_eq!(gw_url, "https://pc-home.ts.net");
        assert!(enroll_url.starts_with(
            "https://browser.tuquet.com/#nodeName=PC%20Home&gatewayUrl=https%3A%2F%2Fpc-home.ts.net&gatewayToken=opn_tok_"
        ));
        assert_eq!(record.status, "active");

        let db = crate::infrastructure::db::open_persistent_db(&data_dir).unwrap();
        let listed = db.access_tokens().list().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, record.id);

        let revoked = db
            .access_tokens()
            .revoke(&record.id, &chrono::Utc::now().to_rfc3339())
            .unwrap()
            .expect("revoked record");
        assert_eq!(revoked.status, "revoked");

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
