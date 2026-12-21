use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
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
pub(super) struct DomainRule {
    pub(super) id: &'static str,
    pub(super) domain: &'static str,
    pub(super) label: &'static str,
    pub(super) short_label: &'static str,
    pub(super) check_url: &'static str,
    pub(super) required_cookies: &'static [&'static str],
    pub(super) cookie_domains: &'static [&'static str],
}

pub(super) const BUILTIN_RULES: &[DomainRule] = &[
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

#[derive(Debug, Clone)]
pub(super) struct ResolvedTarget {
    pub(super) domain: String,
    pub(super) check_url: String,
    pub(super) required_cookies: Vec<String>,
    pub(super) cookie_domains: Vec<String>,
}

impl ResolvedTarget {
    fn from_rule(rule: &DomainRule, check_url_override: Option<String>) -> Self {
        Self {
            domain: rule.domain.to_string(),
            check_url: check_url_override.unwrap_or_else(|| rule.check_url.to_string()),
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
        }
    }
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

pub(super) fn normalize_target(raw: &str) -> Option<ResolvedTarget> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rule) = find_rule(trimmed) {
        return Some(ResolvedTarget::from_rule(rule, None));
    }

    let is_http = trimmed.starts_with("http://") || trimmed.starts_with("https://");
    let (domain, check_url) = if is_http {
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
        return Some(ResolvedTarget::from_rule(
            rule,
            is_http.then_some(check_url),
        ));
    }

    Some(ResolvedTarget {
        domain: domain.clone(),
        check_url,
        required_cookies: Vec::new(),
        cookie_domains: vec![domain],
    })
}

fn cookie_matches_domain(cookie_domain: &str, target_domains: &[&str]) -> bool {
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
    let domain_refs: Vec<&str> = cookie_domains.iter().map(String::as_str).collect();
    let matching: Vec<&browser::PortableCookie> = cookies
        .iter()
        .filter(|c| {
            cookie_matches_domain(&c.domain, &domain_refs)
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
    (digits.len() >= 3).then_some(digits)
}

pub(super) fn platform_prefix(domain: &str) -> String {
    if let Some(rule) = find_rule(domain) {
        return rule.short_label.to_string();
    }
    domain
        .split('.')
        .next()
        .unwrap_or("WEB")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(6)
        .collect::<String>()
        .to_ascii_uppercase()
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

pub(super) fn detect_auto_targets(
    cookies: &[browser::PortableCookie],
    now_epoch: f64,
) -> Vec<ResolvedTarget> {
    let mut targets = Vec::new();
    for rule in BUILTIN_RULES {
        let has_any = cookies.iter().any(|c| {
            cookie_matches_domain(&c.domain, rule.cookie_domains)
                && !c.value.trim().is_empty()
                && is_cookie_unexpired(c.expires, now_epoch)
        });
        if has_any && let Some(t) = normalize_target(rule.domain) {
            targets.push(t);
        }
    }
    if targets.is_empty()
        && let Some(fb) = normalize_target("facebook.com")
    {
        targets.push(fb);
    }
    targets
}

pub(super) fn resolve_requested_targets(
    domains: &[String],
    mode: Option<&str>,
) -> Vec<ResolvedTarget> {
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for raw in domains {
        if let Some(t) = normalize_target(raw)
            && seen.insert(t.domain.clone())
        {
            out.push(t);
        }
    }
    if out.is_empty()
        && mode != Some("auto")
        && let Some(fb) = normalize_target("facebook.com")
    {
        out.push(fb);
    }
    out
}
