use crate::AppState;
use crate::api::handlers::browser_ops::cdp_ephemeral::{
    prepare_cookie_profile_archive, resolve_profile_storage_async, with_cdp_cookie_ws,
};
use crate::api::handlers::browsers::emit_browser_event;
use crate::core::browser::archive::zip_browser_folder;
use crate::core::browser::launch::{
    LaunchSessionParams, find_live_session, launch_browser_session,
};
use crate::core::browser::lifecycle::stop_browser_session;
use crate::core::browser::profile_config::is_valid_id;
use crate::core::error::ApiError;
use crate::infrastructure::db::{BrowserSessionCheckRecord, UpsertBrowserSessionCheck};
use browser::cdp::connection::CdpConnection;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeSet;
use std::sync::Arc;
use tokio::sync::Semaphore;
use utoipa::ToSchema;

pub const STATUS_UNVERIFIED: u16 = 100;
pub const STATUS_LIVE: u16 = 200;
pub const STATUS_LOGGED_OUT: u16 = 401;
pub const STATUS_CHECKPOINT: u16 = 403;
pub const STATUS_NO_SESSION: u16 = 404;
pub const STATUS_CHECK_ERROR: u16 = 500;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LiveCheckPreset {
    pub id: String,
    pub domain: String,
    pub label: String,
    pub short_label: String,
    pub check_url: String,
    pub required_cookies: Vec<String>,
}

#[derive(Debug, Clone)]
struct DomainRule {
    id: &'static str,
    domain: &'static str,
    label: &'static str,
    short_label: &'static str,
    check_url: &'static str,
    required_cookies: &'static [&'static str],
    cookie_domains: &'static [&'static str],
}

const BUILTIN_RULES: &[DomainRule] = &[
    DomainRule {
        id: "facebook",
        domain: "facebook.com",
        label: "Facebook",
        short_label: "FB",
        check_url: "https://www.facebook.com/me",
        required_cookies: &["c_user", "xs"],
        cookie_domains: &["facebook.com"],
    },
    DomainRule {
        id: "tiktok",
        domain: "tiktok.com",
        label: "TikTok",
        short_label: "TT",
        check_url: "https://www.tiktok.com/",
        required_cookies: &["sessionid"],
        cookie_domains: &["tiktok.com"],
    },
    DomainRule {
        id: "google",
        domain: "google.com",
        label: "Google",
        short_label: "GG",
        check_url: "https://myaccount.google.com/",
        required_cookies: &["SID", "HSID"],
        cookie_domains: &["google.com", "accounts.google.com"],
    },
    DomainRule {
        id: "shopee",
        domain: "shopee.vn",
        label: "Shopee",
        short_label: "SP",
        check_url: "https://shopee.vn/user/account/profile",
        required_cookies: &["SPC_EC"],
        cookie_domains: &["shopee.vn"],
    },
];

pub fn list_presets() -> Vec<LiveCheckPreset> {
    BUILTIN_RULES
        .iter()
        .map(|r| LiveCheckPreset {
            id: r.id.to_string(),
            domain: r.domain.to_string(),
            label: r.label.to_string(),
            short_label: r.short_label.to_string(),
            check_url: r.check_url.to_string(),
            required_cookies: r
                .required_cookies
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        })
        .collect()
}

#[derive(Debug, Clone, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase")]
pub struct LiveCheckRequest {
    /// Domains or preset IDs or URLs to verify (e.g. ["facebook.com", "tiktok"]).
    #[serde(default)]
    pub domains: Vec<String>,
    /// "auto" inspects domains with existing cookies; "selected" checks requested domains (defaults to facebook.com if empty).
    pub mode: Option<String>,
    /// If true, only inspects local cookie DB without launching a headless session (returns 100 unverified or 404 no_session).
    pub offline_only: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BatchLiveCheckRequest {
    pub ids: Vec<String>,
    #[serde(default)]
    pub domains: Vec<String>,
    pub mode: Option<String>,
    pub offline_only: Option<bool>,
    pub concurrency: Option<usize>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProfileLiveCheckResult {
    pub browser_id: String,
    pub browser_name: String,
    pub checks: Vec<BrowserSessionCheckRecord>,
}

#[derive(Debug, Clone)]
struct ResolvedTarget {
    domain: String,
    check_url: String,
    required_cookies: Vec<String>,
    cookie_domains: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OfflineCookieState {
    MissingOrExpired { detail: String },
    Present { account_hint: Option<String> },
}

#[derive(Debug, Clone, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DomCheckSnapshot {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub body_snippet: String,
    #[serde(default)]
    pub has_login_form: bool,
    #[serde(default)]
    pub has_2fa_input: bool,
    #[serde(default)]
    pub has_fb_dtsg: bool,
    #[serde(default)]
    pub account_hint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClassifiedSession {
    pub status_code: u16,
    pub status: &'static str,
    pub platform_code: String,
    pub checkpoint_id: Option<String>,
    pub account_hint: Option<String>,
    pub detail: String,
}

fn find_rule(input: &str) -> Option<&'static DomainRule> {
    let norm = input.trim().to_ascii_lowercase();
    BUILTIN_RULES
        .iter()
        .find(|r| r.id == norm || r.domain == norm)
}

fn normalize_target(raw: &str) -> Option<ResolvedTarget> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rule) = find_rule(trimmed) {
        return Some(ResolvedTarget {
            domain: rule.domain.to_string(),
            check_url: rule.check_url.to_string(),
            required_cookies: rule
                .required_cookies
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            cookie_domains: rule
                .cookie_domains
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        });
    }

    let (domain, check_url) = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        let host = trimmed
            .split("://")
            .nth(1)
            .unwrap_or("")
            .split('/')
            .next()
            .unwrap_or("")
            .split(':')
            .next()
            .unwrap_or("")
            .trim_start_matches("www.")
            .to_ascii_lowercase();
        if host.is_empty() {
            return None;
        }
        (host, trimmed.to_string())
    } else {
        let host = trimmed
            .split('/')
            .next()
            .unwrap_or("")
            .trim_start_matches("www.")
            .to_ascii_lowercase();
        if host.is_empty() {
            return None;
        }
        (host.clone(), format!("https://{host}/"))
    };

    if let Some(rule) = find_rule(&domain) {
        return Some(ResolvedTarget {
            domain: rule.domain.to_string(),
            check_url: if trimmed.starts_with("http") {
                check_url
            } else {
                rule.check_url.to_string()
            },
            required_cookies: rule
                .required_cookies
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            cookie_domains: rule
                .cookie_domains
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        });
    }

    Some(ResolvedTarget {
        domain: domain.clone(),
        check_url,
        required_cookies: Vec::new(),
        cookie_domains: vec![domain],
    })
}

fn cookie_matches_domain(cookie_domain: &str, target_domains: &[String]) -> bool {
    let cd = cookie_domain
        .trim()
        .trim_start_matches('.')
        .to_ascii_lowercase();
    target_domains.iter().any(|td| {
        let t = td.trim().trim_start_matches('.').to_ascii_lowercase();
        cd == t || cd.ends_with(&format!(".{t}"))
    })
}

fn is_cookie_unexpired(expires: Option<f64>, now_epoch_secs: f64) -> bool {
    expires.is_none_or(|exp| exp <= 0.0 || exp > now_epoch_secs)
}

pub fn evaluate_offline_cookies(
    domain: &str,
    required_cookies: &[String],
    cookie_domains: &[String],
    cookies: &[browser::PortableCookie],
    now_epoch_secs: f64,
) -> OfflineCookieState {
    let matching: Vec<&browser::PortableCookie> = cookies
        .iter()
        .filter(|c| {
            cookie_matches_domain(&c.domain, cookie_domains)
                && !c.value.trim().is_empty()
                && is_cookie_unexpired(c.expires, now_epoch_secs)
        })
        .collect();

    if matching.is_empty() {
        return OfflineCookieState::MissingOrExpired {
            detail: format!("No active cookies for {domain}"),
        };
    }

    let missing: Vec<&str> = required_cookies
        .iter()
        .filter(|req| !matching.iter().any(|c| c.name == req.as_str()))
        .map(String::as_str)
        .collect();

    if !missing.is_empty() {
        return OfflineCookieState::MissingOrExpired {
            detail: format!(
                "Missing or expired required cookies: {}",
                missing.join(", ")
            ),
        };
    }

    let account_hint = if domain == "facebook.com" {
        matching
            .iter()
            .find(|c| c.name == "c_user")
            .map(|c| c.value.clone())
    } else {
        None
    };

    OfflineCookieState::Present { account_hint }
}

pub fn extract_fb_checkpoint_id(url: &str) -> Option<String> {
    let idx = url.find("/checkpoint/")?;
    let rest = &url[idx + "/checkpoint/".len()..];
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.len() >= 3 {
        Some(digits)
    } else {
        None
    }
}

fn platform_prefix(domain: &str) -> String {
    match domain {
        "facebook.com" => "FB".to_string(),
        "tiktok.com" => "TT".to_string(),
        "google.com" => "GG".to_string(),
        "shopee.vn" => "SP".to_string(),
        other => other
            .split('.')
            .next()
            .unwrap_or("WEB")
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(6)
            .collect::<String>()
            .to_ascii_uppercase(),
    }
}

pub fn classify_dom_snapshot(
    domain: &str,
    snap: &DomCheckSnapshot,
    cookie_hint: Option<String>,
) -> ClassifiedSession {
    let url_lower = snap.url.to_ascii_lowercase();
    let title_lower = snap.title.to_ascii_lowercase();
    let body_lower = snap.body_snippet.to_ascii_lowercase();
    let account_hint = snap.account_hint.clone().or(cookie_hint);
    let prefix = platform_prefix(domain);

    if domain == "facebook.com" {
        if url_lower.contains("/two_step_verification") || snap.has_2fa_input {
            return ClassifiedSession {
                status_code: STATUS_CHECKPOINT,
                status: "checkpoint",
                platform_code: "FB_CP_2FA".to_string(),
                checkpoint_id: extract_fb_checkpoint_id(&url_lower),
                account_hint,
                detail: "Two-factor verification required".to_string(),
            };
        }

        if body_lower.contains("account has been disabled")
            || body_lower.contains("tài khoản của bạn đã bị vô hiệu hóa")
            || url_lower.contains("/help/contact/260749603972907")
        {
            return ClassifiedSession {
                status_code: STATUS_CHECKPOINT,
                status: "checkpoint",
                platform_code: "FB_DISABLED".to_string(),
                checkpoint_id: extract_fb_checkpoint_id(&url_lower),
                account_hint,
                detail: "Account disabled".to_string(),
            };
        }

        if url_lower.contains("/checkpoint")
            || title_lower.contains("checkpoint")
            || body_lower.contains("your account has been locked")
            || body_lower.contains("tài khoản của bạn đã bị khóa")
        {
            let cp_id = extract_fb_checkpoint_id(&url_lower);
            let (platform_code, detail) = match cp_id.as_deref() {
                Some(id) if id.ends_with("956") => (
                    "FB_CP_956".to_string(),
                    format!("Checkpoint 956 (Security Lock · {id})"),
                ),
                Some(id) if id.ends_with("282") => (
                    "FB_CP_282".to_string(),
                    format!("Checkpoint 282 (Suspended / Appeal · {id})"),
                ),
                Some(id) => ("FB_CP_OTHER".to_string(), format!("Checkpoint ({id})")),
                None => (
                    "FB_CP_OTHER".to_string(),
                    "Checkpoint verification required".to_string(),
                ),
            };
            return ClassifiedSession {
                status_code: STATUS_CHECKPOINT,
                status: "checkpoint",
                platform_code,
                checkpoint_id: cp_id,
                account_hint,
                detail,
            };
        }

        if url_lower.contains("/login")
            || url_lower.contains("login.php")
            || snap.has_login_form
            || title_lower.contains("log in or sign up")
            || title_lower.contains("đăng nhập hoặc đăng ký")
        {
            return ClassifiedSession {
                status_code: STATUS_LOGGED_OUT,
                status: "logged_out",
                platform_code: "FB_LOGGED_OUT".to_string(),
                checkpoint_id: None,
                account_hint,
                detail: "Redirected to login page (session invalidated)".to_string(),
            };
        }

        return ClassifiedSession {
            status_code: STATUS_LIVE,
            status: "live",
            platform_code: "FB_LIVE".to_string(),
            checkpoint_id: None,
            account_hint,
            detail: if snap.has_fb_dtsg {
                "Session live (fb_dtsg verified)".to_string()
            } else {
                "Session live".to_string()
            },
        };
    }

    // Generic multi-domain classifier
    if url_lower.contains("checkpoint")
        || url_lower.contains("challenge")
        || url_lower.contains("two_step")
        || url_lower.contains("verify")
        || snap.has_2fa_input
    {
        return ClassifiedSession {
            status_code: STATUS_CHECKPOINT,
            status: "checkpoint",
            platform_code: format!("{prefix}_CP"),
            checkpoint_id: None,
            account_hint,
            detail: format!("Verification/challenge detected on {}", snap.url),
        };
    }

    if url_lower.contains("/login")
        || url_lower.contains("/signin")
        || url_lower.contains("accounts.google.com/v3/signin")
        || snap.has_login_form
    {
        return ClassifiedSession {
            status_code: STATUS_LOGGED_OUT,
            status: "logged_out",
            platform_code: format!("{prefix}_LOGGED_OUT"),
            checkpoint_id: None,
            account_hint,
            detail: "Redirected to login/signin".to_string(),
        };
    }

    ClassifiedSession {
        status_code: STATUS_LIVE,
        status: "live",
        platform_code: format!("{prefix}_LIVE"),
        checkpoint_id: None,
        account_hint,
        detail: "Session live".to_string(),
    }
}

const DOM_INSPECT_SCRIPT: &str = r#"(() => {
  const email = document.querySelector("input[name='email'], input[type='email']");
  const pass = document.querySelector("input[name='pass'], input[type='password']");
  const twoFa = document.querySelector("input[name='approvals_code'], input[name='otp']");
  const html = document.documentElement ? document.documentElement.innerHTML : "";
  const hasFbDtsg = html.includes("DTSGInitialData") || !!document.querySelector("input[name='fb_dtsg']");
  const bodySnippet = (document.body && document.body.innerText ? document.body.innerText : "").slice(0, 600);
  let accountHint = null;
  const cUserMatch = document.cookie.match(/(?:^|;\s*)c_user=(\d+)/);
  if (cUserMatch) accountHint = cUserMatch[1];
  return {
    url: location.href || "",
    title: document.title || "",
    bodySnippet,
    hasLoginForm: !!(pass && (email || location.pathname.includes("login"))),
    has2faInput: !!twoFa,
    hasFbDtsg,
    accountHint
  };
})()"#;

async fn inspect_url_via_cdp(
    browser_ws_url: &str,
    debugging_port: u16,
    url: &str,
) -> Result<DomCheckSnapshot, String> {
    let target_id = CdpConnection::create_tab(browser_ws_url, url).await?;
    let inspect_res = async {
        let (_, page_ws_url) =
            CdpConnection::resolve_page_ws_url(debugging_port, Some(&target_id)).await?;
        let conn = CdpConnection::connect(&page_ws_url).await?;

        let eval_res = async {
            // Reuse a single WebSocket for readiness polling and final DOM inspection.
            for _ in 0..40 {
                let ready = tokio::time::timeout(
                    std::time::Duration::from_millis(2_000),
                    conn.send_command(
                        "Runtime.evaluate",
                        json!({
                            "expression": "({ ready: document.readyState, href: location.href })",
                            "returnByValue": true,
                        }),
                    ),
                )
                .await;
                if let Ok(Ok(res)) = ready
                    && let Some(val) = res.pointer("/result/value")
                {
                    let state = val.get("ready").and_then(|v| v.as_str()).unwrap_or("");
                    let href = val.get("href").and_then(|v| v.as_str()).unwrap_or("");
                    if (state == "interactive" || state == "complete")
                        && !href.is_empty()
                        && href != "about:blank"
                    {
                        break;
                    }
                }
                tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            }
            // Small settle window for JS redirects (e.g., checkpoint/login).
            tokio::time::sleep(std::time::Duration::from_millis(900)).await;

            let res = tokio::time::timeout(
                std::time::Duration::from_millis(6_000),
                conn.send_command(
                    "Runtime.evaluate",
                    json!({
                        "expression": DOM_INSPECT_SCRIPT,
                        "returnByValue": true,
                        "awaitPromise": true,
                    }),
                ),
            )
            .await
            .map_err(|_| "DOM inspection timed out after 6s".to_string())??;
            let raw = res
                .pointer("/result/value")
                .cloned()
                .ok_or_else(|| "DOM inspection returned empty value".to_string())?;
            serde_json::from_value::<DomCheckSnapshot>(raw)
                .map_err(|e| format!("Failed to parse DOM inspection payload: {e}"))
        }
        .await;

        conn.close();
        eval_res
    }
    .await;

    let _ = CdpConnection::close_tab(browser_ws_url, &target_id).await;
    inspect_res
}

fn detect_auto_targets(cookies: &[browser::PortableCookie], now_epoch: f64) -> Vec<ResolvedTarget> {
    let mut targets = Vec::new();
    for rule in BUILTIN_RULES {
        let has_any = cookies.iter().any(|c| {
            let domains: Vec<String> = rule
                .cookie_domains
                .iter()
                .map(|s| (*s).to_string())
                .collect();
            cookie_matches_domain(&c.domain, &domains)
                && !c.value.trim().is_empty()
                && is_cookie_unexpired(c.expires, now_epoch)
        });
        if has_any {
            if let Some(t) = normalize_target(rule.domain) {
                targets.push(t);
            }
        }
    }
    if targets.is_empty() {
        if let Some(fb) = normalize_target("facebook.com") {
            targets.push(fb);
        }
    }
    targets
}

fn resolve_requested_targets(req: &LiveCheckRequest) -> Vec<ResolvedTarget> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for raw in &req.domains {
        if let Some(t) = normalize_target(raw) {
            if seen.insert(t.domain.clone()) {
                out.push(t);
            }
        }
    }
    if out.is_empty() && req.mode.as_deref() != Some("auto") {
        if let Some(fb) = normalize_target("facebook.com") {
            out.push(fb);
        }
    }
    out
}

async fn save_and_emit_check(
    state: &AppState,
    browser_id: &str,
    workspace_id: &str,
    domain: &str,
    classified: &ClassifiedSession,
    checked_at: &str,
) -> Result<BrowserSessionCheckRecord, ApiError> {
    let record = BrowserSessionCheckRecord {
        browser_id: browser_id.to_string(),
        domain: domain.to_string(),
        status_code: classified.status_code,
        status: classified.status.to_string(),
        platform_code: classified.platform_code.clone(),
        checkpoint_id: classified.checkpoint_id.clone(),
        account_hint: classified.account_hint.clone(),
        detail: Some(classified.detail.clone()),
        checked_at: checked_at.to_string(),
    };

    // Persist to SQLite before broadcasting SSE so clients never see unpersisted state.
    save_record(state, &record).await?;
    emit_browser_event(
        state,
        "browser_session_checked",
        browser_id,
        workspace_id,
        Some(json!({
            "browserId": browser_id,
            "check": record,
        })),
    );
    Ok(record)
}

async fn save_record(state: &AppState, record: &BrowserSessionCheckRecord) -> Result<(), ApiError> {
    let r = record.clone();
    state
        .db
        .write(move |db| {
            db.browser_sessions()
                .upsert_session_check(&UpsertBrowserSessionCheck {
                    browser_id: &r.browser_id,
                    domain: &r.domain,
                    status_code: r.status_code,
                    status: &r.status,
                    platform_code: &r.platform_code,
                    checkpoint_id: r.checkpoint_id.as_deref(),
                    account_hint: r.account_hint.as_deref(),
                    detail: r.detail.as_deref(),
                    checked_at: &r.checked_at,
                })
                .map_err(|e| ApiError::DatabaseError(e.to_string()))
        })
        .await
}

pub async fn run_profile_live_check(
    state: &AppState,
    browser_id: &str,
    req: &LiveCheckRequest,
) -> Result<ProfileLiveCheckResult, ApiError> {
    if !is_valid_id(browser_id) {
        return Err(ApiError::BadRequest("Invalid browser ID".to_string()));
    }

    let id_clone = browser_id.to_string();
    let profile = state
        .db
        .read(move |db| {
            db.browsers()
                .get_browser(&id_clone)
                .map_err(|e| ApiError::DatabaseError(e.to_string()))?
                .ok_or_else(|| ApiError::NotFound(format!("Browser '{id_clone}' not found")))
        })
        .await?;

    let now_epoch = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0);
    let checked_at = chrono::Utc::now().to_rfc3339();
    let is_auto = req.mode.as_deref() == Some("auto") && req.domains.is_empty();
    let offline_only = req.offline_only.unwrap_or(false);

    let live_session = find_live_session(browser_id).await;
    if live_session.is_none() {
        let storage = resolve_profile_storage_async(browser_id, &state.config.data_dir).await;
        if !storage.has_cookies_db {
            let targets = if is_auto {
                vec![normalize_target("facebook.com").expect("builtin")]
            } else {
                resolve_requested_targets(req)
            };
            let mut checks = Vec::new();
            for target in targets {
                let prefix = platform_prefix(&target.domain);
                let classified = ClassifiedSession {
                    status_code: STATUS_NO_SESSION,
                    status: "no_session",
                    platform_code: format!("{prefix}_NO_COOKIE"),
                    checkpoint_id: None,
                    account_hint: None,
                    detail: "Profile has no cookie database on disk".to_string(),
                };
                let rec = save_and_emit_check(
                    state,
                    browser_id,
                    &profile.workspace_id,
                    &target.domain,
                    &classified,
                    &checked_at,
                )
                .await?;
                checks.push(rec);
            }
            return Ok(ProfileLiveCheckResult {
                browser_id: profile.id,
                browser_name: profile.name,
                checks,
            });
        }
    }

    if offline_only {
        let cookies = with_cdp_cookie_ws(
            state,
            browser_id,
            profile.runtime_version.clone(),
            |ws_url| async move {
                browser::export_cookies_via_cdp(&ws_url)
                    .await
                    .map_err(|e| ApiError::Internal(format!("CDP cookie export failed: {e}")))
            },
        )
        .await?;

        let targets = if is_auto {
            detect_auto_targets(&cookies, now_epoch)
        } else {
            resolve_requested_targets(req)
        };

        let mut checks = Vec::new();
        for target in targets {
            let prefix = platform_prefix(&target.domain);
            let classified = match evaluate_offline_cookies(
                &target.domain,
                &target.required_cookies,
                &target.cookie_domains,
                &cookies,
                now_epoch,
            ) {
                OfflineCookieState::MissingOrExpired { detail } => ClassifiedSession {
                    status_code: STATUS_NO_SESSION,
                    status: "no_session",
                    platform_code: format!("{prefix}_NO_COOKIE"),
                    checkpoint_id: None,
                    account_hint: None,
                    detail,
                },
                OfflineCookieState::Present { account_hint } => ClassifiedSession {
                    status_code: STATUS_UNVERIFIED,
                    status: "unverified",
                    platform_code: format!("{prefix}_UNVERIFIED"),
                    checkpoint_id: None,
                    account_hint,
                    detail: "Cookies present on disk (server check not run)".to_string(),
                },
            };
            let rec = save_and_emit_check(
                state,
                browser_id,
                &profile.workspace_id,
                &target.domain,
                &classified,
                &checked_at,
            )
            .await?;
            checks.push(rec);
        }
        return Ok(ProfileLiveCheckResult {
            browser_id: profile.id,
            browser_name: profile.name,
            checks,
        });
    }

    // Full Tier-2 live check using the profile's own fingerprint + proxy.
    let mut launched_here = false;
    let session = match live_session {
        Some(existing) => existing,
        None => {
            let _ = prepare_cookie_profile_archive(browser_id, &state.config.data_dir).await?;
            launched_here = true;
            launch_browser_session(
                state,
                browser_id,
                LaunchSessionParams {
                    headless: Some(true),
                    start_url: Some("about:blank".to_string()),
                    ..Default::default()
                },
            )
            .await?
        }
    };

    let check_outcome = async {
        let ws_url = session
            .ws_url
            .clone()
            .ok_or_else(|| ApiError::Internal("Browser session missing CDP wsUrl".to_string()))?;
        let port = session
            .debugging_port
            .ok_or_else(|| ApiError::Internal("Browser session missing CDP port".to_string()))?;

        let cookies = browser::export_cookies_via_cdp(&ws_url)
            .await
            .map_err(|e| ApiError::Internal(format!("CDP cookie export failed: {e}")))?;

        let targets = if is_auto {
            detect_auto_targets(&cookies, now_epoch)
        } else {
            resolve_requested_targets(req)
        };

        let mut checks = Vec::new();
        for target in targets {
            let prefix = platform_prefix(&target.domain);
            let offline = evaluate_offline_cookies(
                &target.domain,
                &target.required_cookies,
                &target.cookie_domains,
                &cookies,
                now_epoch,
            );

            let classified = match offline {
                OfflineCookieState::MissingOrExpired { detail }
                    if !target.required_cookies.is_empty() =>
                {
                    ClassifiedSession {
                        status_code: STATUS_NO_SESSION,
                        status: "no_session",
                        platform_code: format!("{prefix}_NO_COOKIE"),
                        checkpoint_id: None,
                        account_hint: None,
                        detail,
                    }
                }
                offline_state => {
                    let hint = match offline_state {
                        OfflineCookieState::Present { account_hint } => account_hint,
                        _ => None,
                    };
                    match inspect_url_via_cdp(&ws_url, port, &target.check_url).await {
                        Ok(snap) => classify_dom_snapshot(&target.domain, &snap, hint),
                        Err(err) => ClassifiedSession {
                            status_code: STATUS_CHECK_ERROR,
                            status: "check_error",
                            platform_code: format!("{prefix}_ERROR"),
                            checkpoint_id: None,
                            account_hint: hint,
                            detail: err,
                        },
                    }
                }
            };

            let rec = save_and_emit_check(
                state,
                browser_id,
                &profile.workspace_id,
                &target.domain,
                &classified,
                &checked_at,
            )
            .await?;
            checks.push(rec);
        }

        Ok::<Vec<BrowserSessionCheckRecord>, ApiError>(checks)
    }
    .await;

    if launched_here {
        let _ = stop_browser_session(state, browser_id, true).await;
        let _ = zip_browser_folder(browser_id, &state.config.data_dir).await;
    }

    let checks = check_outcome?;
    Ok(ProfileLiveCheckResult {
        browser_id: profile.id,
        browser_name: profile.name,
        checks,
    })
}

pub async fn run_batch_live_check(
    state: &AppState,
    req: &BatchLiveCheckRequest,
) -> Result<Vec<ProfileLiveCheckResult>, ApiError> {
    let concurrency = req.concurrency.unwrap_or(2).clamp(1, 5);
    let semaphore = Arc::new(Semaphore::new(concurrency));
    let mut handles = Vec::new();

    for id in &req.ids {
        let permit = semaphore
            .clone()
            .acquire_owned()
            .await
            .map_err(|e| ApiError::Internal(format!("Batch semaphore closed: {e}")))?;
        let state_cloned = state.clone();
        let id_owned = id.clone();
        let single_req = LiveCheckRequest {
            domains: req.domains.clone(),
            mode: req.mode.clone(),
            offline_only: req.offline_only,
        };
        handles.push(tokio::spawn(async move {
            let _permit = permit;
            run_profile_live_check(&state_cloned, &id_owned, &single_req).await
        }));
    }

    let mut results = Vec::with_capacity(handles.len());
    for (id, handle) in req.ids.iter().zip(handles) {
        match handle.await {
            Ok(Ok(res)) => results.push(res),
            Ok(Err(err)) => {
                tracing::warn!("Batch live-check failed for profile '{}': {}", id, err);
                results.push(ProfileLiveCheckResult {
                    browser_id: id.clone(),
                    browser_name: id.clone(),
                    checks: vec![BrowserSessionCheckRecord {
                        browser_id: id.clone(),
                        domain: "batch".to_string(),
                        status_code: STATUS_CHECK_ERROR,
                        status: "check_error".to_string(),
                        platform_code: "BATCH_ERROR".to_string(),
                        checkpoint_id: None,
                        account_hint: None,
                        detail: Some(err.to_string()),
                        checked_at: chrono::Utc::now().to_rfc3339(),
                    }],
                });
            }
            Err(join_err) => {
                tracing::warn!(
                    "Batch live-check task panicked for profile '{}': {}",
                    id,
                    join_err
                );
                results.push(ProfileLiveCheckResult {
                    browser_id: id.clone(),
                    browser_name: id.clone(),
                    checks: vec![BrowserSessionCheckRecord {
                        browser_id: id.clone(),
                        domain: "batch".to_string(),
                        status_code: STATUS_CHECK_ERROR,
                        status: "check_error".to_string(),
                        platform_code: "BATCH_PANIC".to_string(),
                        checkpoint_id: None,
                        account_hint: None,
                        detail: Some(join_err.to_string()),
                        checked_at: chrono::Utc::now().to_rfc3339(),
                    }],
                });
            }
        }
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_facebook_checkpoint_956_282_2fa_login_live() {
        let cp956 = classify_dom_snapshot(
            "facebook.com",
            &DomCheckSnapshot {
                url: "https://www.facebook.com/checkpoint/828281030927956/?next=https://www.facebook.com/".into(),
                title: "Facebook".into(),
                ..Default::default()
            },
            Some("100084111222".into()),
        );
        assert_eq!(cp956.status_code, 403);
        assert_eq!(cp956.platform_code, "FB_CP_956");
        assert_eq!(cp956.checkpoint_id.as_deref(), Some("828281030927956"));
        assert_eq!(cp956.account_hint.as_deref(), Some("100084111222"));

        let cp282 = classify_dom_snapshot(
            "facebook.com",
            &DomCheckSnapshot {
                url: "https://www.facebook.com/checkpoint/1501092823525282/".into(),
                ..Default::default()
            },
            None,
        );
        assert_eq!(cp282.status_code, 403);
        assert_eq!(cp282.platform_code, "FB_CP_282");

        let cp2fa = classify_dom_snapshot(
            "facebook.com",
            &DomCheckSnapshot {
                url: "https://www.facebook.com/two_step_verification/authentication/".into(),
                ..Default::default()
            },
            None,
        );
        assert_eq!(cp2fa.status_code, 403);
        assert_eq!(cp2fa.platform_code, "FB_CP_2FA");

        let logged_out = classify_dom_snapshot(
            "facebook.com",
            &DomCheckSnapshot {
                url: "https://www.facebook.com/login/?next=https%3A%2F%2Fwww.facebook.com%2Fme"
                    .into(),
                has_login_form: true,
                ..Default::default()
            },
            Some("100084111222".into()),
        );
        assert_eq!(logged_out.status_code, 401);
        assert_eq!(logged_out.platform_code, "FB_LOGGED_OUT");

        let live = classify_dom_snapshot(
            "facebook.com",
            &DomCheckSnapshot {
                url: "https://www.facebook.com/profile.php?id=100084111222".into(),
                has_fb_dtsg: true,
                account_hint: Some("100084111222".into()),
                ..Default::default()
            },
            None,
        );
        assert_eq!(live.status_code, 200);
        assert_eq!(live.platform_code, "FB_LIVE");
    }

    #[test]
    fn offline_cookie_check_never_claims_live() {
        let cookies = vec![
            browser::PortableCookie {
                name: "c_user".into(),
                value: "100084111".into(),
                domain: ".facebook.com".into(),
                path: "/".into(),
                expires: Some(2_000_000_000.0),
                http_only: false,
                secure: true,
                same_site: None,
            },
            browser::PortableCookie {
                name: "xs".into(),
                value: "token_abc".into(),
                domain: ".facebook.com".into(),
                path: "/".into(),
                expires: Some(2_000_000_000.0),
                http_only: true,
                secure: true,
                same_site: None,
            },
        ];
        let state = evaluate_offline_cookies(
            "facebook.com",
            &["c_user".into(), "xs".into()],
            &["facebook.com".into()],
            &cookies,
            1_700_000_000.0,
        );
        assert_eq!(
            state,
            OfflineCookieState::Present {
                account_hint: Some("100084111".into())
            }
        );

        let missing = evaluate_offline_cookies(
            "facebook.com",
            &["c_user".into(), "xs".into()],
            &["facebook.com".into()],
            &cookies[..1],
            1_700_000_000.0,
        );
        assert!(matches!(
            missing,
            OfflineCookieState::MissingOrExpired { .. }
        ));
    }
}
