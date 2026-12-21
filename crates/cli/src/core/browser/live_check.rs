#[path = "live_check_rules.rs"]
mod rules;

pub use rules::{
    ClassifiedSession, DomCheckSnapshot, LiveCheckPreset, OfflineCookieState, STATUS_CHECK_ERROR,
    STATUS_CHECKPOINT, STATUS_LIVE, STATUS_LOGGED_OUT, STATUS_NO_SESSION, STATUS_UNVERIFIED,
    classify_dom_snapshot, evaluate_offline_cookies, extract_fb_checkpoint_id, list_presets,
};

use rules::{detect_auto_targets, normalize_target, platform_prefix, resolve_requested_targets};

use crate::AppState;
use crate::api::handlers::browser_ops::cdp_ephemeral::{
    prepare_cookie_profile_archive, resolve_profile_storage_async, with_cdp_cookie_ws,
};
use crate::core::browser::archive::zip_browser_folder;
use crate::core::browser::launch::{
    LaunchSessionParams, find_live_session, launch_browser_session,
};
use crate::core::browser::lifecycle::{emit_browser_event, stop_browser_session};
use crate::core::browser::profile_config::is_valid_id;
use crate::core::error::ApiError;
use crate::infrastructure::db::{BrowserSessionCheckRecord, UpsertBrowserSessionCheck};
use browser::cdp::connection::CdpConnection;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::sync::Arc;
use tokio::sync::Semaphore;
use utoipa::ToSchema;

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

/// Persists a check row to SQLite first, then broadcasts `browser_session_checked` over SSE.
async fn save_and_emit_record(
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
        .await?;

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
                resolve_requested_targets(&req.domains, req.mode.as_deref())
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
                checks.push(
                    save_and_emit_record(
                        state,
                        browser_id,
                        &profile.workspace_id,
                        &target.domain,
                        &classified,
                        &checked_at,
                    )
                    .await?,
                );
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
            resolve_requested_targets(&req.domains, req.mode.as_deref())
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
            checks.push(
                save_and_emit_record(
                    state,
                    browser_id,
                    &profile.workspace_id,
                    &target.domain,
                    &classified,
                    &checked_at,
                )
                .await?,
            );
        }
        return Ok(ProfileLiveCheckResult {
            browser_id: profile.id,
            browser_name: profile.name,
            checks,
        });
    }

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
            resolve_requested_targets(&req.domains, req.mode.as_deref())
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

            checks.push(
                save_and_emit_record(
                    state,
                    browser_id,
                    &profile.workspace_id,
                    &target.domain,
                    &classified,
                    &checked_at,
                )
                .await?,
            );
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
        handles.push((
            id.clone(),
            tokio::spawn(async move {
                let _permit = permit;
                run_profile_live_check(&state_cloned, &id_owned, &single_req).await
            }),
        ));
    }

    let mut results = Vec::with_capacity(handles.len());
    for (id, handle) in handles {
        match handle.await {
            Ok(Ok(res)) => results.push(res),
            Ok(Err(err)) => {
                tracing::warn!("[live_check] Batch check failed for '{id}': {err}");
                results.push(ProfileLiveCheckResult {
                    browser_id: id.clone(),
                    browser_name: id.clone(),
                    checks: vec![BrowserSessionCheckRecord {
                        browser_id: id,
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
                tracing::warn!("[live_check] Batch check task panicked for '{id}': {join_err}");
                results.push(ProfileLiveCheckResult {
                    browser_id: id.clone(),
                    browser_name: id.clone(),
                    checks: vec![BrowserSessionCheckRecord {
                        browser_id: id,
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
        assert_eq!(platform_prefix("shopee.vn"), "SP");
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

    #[tokio::test]
    async fn save_and_emit_record_writes_db_before_sse() {
        let db = crate::infrastructure::db::OperonDbPool::new_in_memory().unwrap();
        let ws_id = db
            .read(|d| Ok(d.workspaces().get_default_workspace_id()?))
            .await
            .unwrap();
        db.write({
            let ws_id = ws_id.clone();
            move |d| {
                d.browsers().create_browser_record(
                    &crate::infrastructure::db::CreateBrowserRecord {
                        id: "prf_lc_order",
                        workspace_id: &ws_id,
                        name: "Order Test",
                        ..Default::default()
                    },
                )?;
                Ok(())
            }
        })
        .await
        .unwrap();

        let (tx, mut rx) = tokio::sync::broadcast::channel(8);
        let state = AppState {
            db: db.clone(),
            config: Arc::new(crate::config::AppConfig::load()),
            tx,
            gateway_token: None,
        };
        let classified = ClassifiedSession {
            status_code: STATUS_LIVE,
            status: "live",
            platform_code: "FB_LIVE".into(),
            checkpoint_id: None,
            account_hint: Some("1000".into()),
            detail: "ok".into(),
        };
        let _ = save_and_emit_record(
            &state,
            "prf_lc_order",
            &ws_id,
            "facebook.com",
            &classified,
            "2026-12-21T00:00:00Z",
        )
        .await
        .unwrap();

        let event = rx.try_recv().expect("SSE event must fire after DB commit");
        assert!(event.contains("browser_session_checked"));
        let persisted = db
            .read(|d| Ok(d.browser_sessions().list_for_browser("prf_lc_order")?))
            .await
            .unwrap();
        assert_eq!(persisted.len(), 1);
    }
}
