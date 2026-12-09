use anyhow::{Result, anyhow};
use futures::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio_tungstenite::{connect_async, tungstenite::Message};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CookieFormat {
    Json,
    Netscape,
}

impl CookieFormat {
    pub fn parse_str(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "json" => Ok(Self::Json),
            "netscape" | "txt" | "cookies.txt" => Ok(Self::Netscape),
            other => Err(anyhow!(
                "Unsupported cookie format '{}' (expected 'json' or 'netscape')",
                other
            )),
        }
    }
}

fn default_cookie_path() -> String {
    "/".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[cfg_attr(feature = "utoipa", derive(utoipa::ToSchema))]
#[serde(rename_all = "camelCase")]
pub struct PortableCookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    #[serde(default = "default_cookie_path")]
    pub path: String,
    #[serde(default, alias = "expirationDate")]
    pub expires: Option<f64>,
    #[serde(default, alias = "http_only")]
    pub http_only: bool,
    #[serde(default)]
    pub secure: bool,
    #[serde(default, alias = "same_site")]
    pub same_site: Option<String>,
}

pub fn parse_cookies_json(raw: &str) -> Result<Vec<PortableCookie>> {
    let cookies: Vec<PortableCookie> = serde_json::from_str(raw.trim())?;
    for c in &cookies {
        if c.name.trim().is_empty() || c.domain.trim().is_empty() {
            return Err(anyhow!(
                "Invalid cookie entry: 'name' and 'domain' must be non-empty"
            ));
        }
    }
    Ok(cookies)
}

pub fn format_cookies_json(cookies: &[PortableCookie]) -> Result<String> {
    Ok(serde_json::to_string_pretty(cookies)?)
}

/// Parses Netscape HTTP Cookie File format (`#HttpOnly_` prefix supported).
pub fn parse_netscape_cookies(raw: &str) -> Result<Vec<PortableCookie>> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let (http_only, body) = if let Some(rest) = trimmed.strip_prefix("#HttpOnly_") {
            (true, rest)
        } else if trimmed.starts_with('#') {
            continue;
        } else {
            (false, trimmed)
        };

        let cols: Vec<&str> = body.split('\t').collect();
        if cols.len() < 7 {
            return Err(anyhow!(
                "Malformed Netscape cookie line (expected 7 tab-separated columns): '{}'",
                trimmed
            ));
        }

        let domain = cols[0].trim().to_string();
        let path = if cols[2].trim().is_empty() {
            "/".to_string()
        } else {
            cols[2].trim().to_string()
        };
        let secure = cols[3].trim().eq_ignore_ascii_case("TRUE");
        let exp_num: i64 = cols[4].trim().parse().unwrap_or(0);
        let expires = if exp_num > 0 {
            Some(exp_num as f64)
        } else {
            None
        };
        let name = cols[5].to_string();
        let value = cols[6].to_string();

        if !name.is_empty() && !domain.is_empty() {
            out.push(PortableCookie {
                name,
                value,
                domain,
                path,
                expires,
                http_only,
                secure,
                same_site: None,
            });
        }
    }
    Ok(out)
}

pub fn format_netscape_cookies(cookies: &[PortableCookie]) -> String {
    let mut out = String::from("# Netscape HTTP Cookie File\n");
    for c in cookies {
        let prefix = if c.http_only { "#HttpOnly_" } else { "" };
        let include_subdomains = if c.domain.starts_with('.') {
            "TRUE"
        } else {
            "FALSE"
        };
        let secure = if c.secure { "TRUE" } else { "FALSE" };
        let exp = c
            .expires
            .filter(|v| *v > 0.0)
            .map(|v| v.round() as i64)
            .unwrap_or(0);
        out.push_str(&format!(
            "{}{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            prefix, c.domain, include_subdomains, c.path, secure, exp, c.name, c.value
        ));
    }
    out
}

pub fn parse_cookies(raw: &str, format: CookieFormat) -> Result<Vec<PortableCookie>> {
    match format {
        CookieFormat::Json => parse_cookies_json(raw),
        CookieFormat::Netscape => parse_netscape_cookies(raw),
    }
}

pub fn format_cookies(cookies: &[PortableCookie], format: CookieFormat) -> Result<String> {
    match format {
        CookieFormat::Json => format_cookies_json(cookies),
        CookieFormat::Netscape => Ok(format_netscape_cookies(cookies)),
    }
}

async fn send_cdp_command(
    ws_url: &str,
    method: &str,
    params: serde_json::Value,
) -> Result<serde_json::Value> {
    tokio::time::timeout(std::time::Duration::from_secs(15), async {
        let (mut ws, _) = connect_async(ws_url)
            .await
            .map_err(|e| anyhow!("Failed to connect CDP WebSocket '{}': {}", ws_url, e))?;

        let req_id: u64 = 1;
        let payload = json!({
            "id": req_id,
            "method": method,
            "params": params,
        });
        ws.send(Message::Text(payload.to_string().into())).await?;

        while let Some(msg) = ws.next().await {
            let msg = msg?;
            if let Message::Text(text) = msg
                && let Ok(val) = serde_json::from_str::<serde_json::Value>(&text)
                && val.get("id").and_then(|v| v.as_u64()) == Some(req_id)
            {
                let _ = ws.close(None).await;
                if let Some(err) = val.get("error") {
                    return Err(anyhow!("CDP error ({}): {}", method, err));
                }
                return Ok(val
                    .get("result")
                    .cloned()
                    .unwrap_or(serde_json::Value::Null));
            }
        }

        Err(anyhow!(
            "CDP WebSocket closed before response for {}",
            method
        ))
    })
    .await
    .map_err(|_| anyhow!("CDP command '{}' timed out after 15s", method))?
}

/// Fetches all cookies from an active browser session over Chromium CDP (`Network.getAllCookies`).
pub async fn export_cookies_via_cdp(ws_url: &str) -> Result<Vec<PortableCookie>> {
    let res = send_cdp_command(ws_url, "Network.getAllCookies", json!({})).await?;
    let raw_cookies = res
        .get("cookies")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();

    let mut out = Vec::with_capacity(raw_cookies.len());
    for item in raw_cookies {
        let name = item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let value = item
            .get("value")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        let domain = item
            .get("domain")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_string();
        if name.is_empty() || domain.is_empty() {
            continue;
        }
        let path = item
            .get("path")
            .and_then(|v| v.as_str())
            .unwrap_or("/")
            .to_string();
        let expires = item
            .get("expires")
            .and_then(|v| v.as_f64())
            .filter(|e| *e > 0.0);
        let http_only = item
            .get("httpOnly")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let secure = item
            .get("secure")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let same_site = item
            .get("sameSite")
            .and_then(|v| v.as_str())
            .map(ToString::to_string);

        out.push(PortableCookie {
            name,
            value,
            domain,
            path,
            expires,
            http_only,
            secure,
            same_site,
        });
    }
    Ok(out)
}

/// Injects cookies into an active browser session over Chromium CDP (`Network.setCookies`).
pub async fn import_cookies_via_cdp(ws_url: &str, cookies: &[PortableCookie]) -> Result<usize> {
    if cookies.is_empty() {
        return Ok(0);
    }
    let cdp_cookies: Vec<serde_json::Value> = cookies
        .iter()
        .map(|c| {
            let mut obj = serde_json::Map::new();
            obj.insert("name".to_string(), json!(c.name));
            obj.insert("value".to_string(), json!(c.value));
            obj.insert("domain".to_string(), json!(c.domain));
            obj.insert("path".to_string(), json!(c.path));
            obj.insert("httpOnly".to_string(), json!(c.http_only));
            obj.insert("secure".to_string(), json!(c.secure));
            if let Some(exp) = c.expires
                && exp > 0.0
            {
                obj.insert("expires".to_string(), json!(exp));
            }
            if let Some(ref ss) = c.same_site {
                let normalized = match ss.to_ascii_lowercase().as_str() {
                    "strict" => Some("Strict"),
                    "lax" => Some("Lax"),
                    "none" | "no_restriction" => Some("None"),
                    _ => None,
                };
                if let Some(val) = normalized {
                    obj.insert("sameSite".to_string(), json!(val));
                }
            }
            serde_json::Value::Object(obj)
        })
        .collect();

    send_cdp_command(
        ws_url,
        "Network.setCookies",
        json!({ "cookies": cdp_cookies }),
    )
    .await?;
    Ok(cookies.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_and_netscape_roundtrip() {
        let json_input = r#"[
            {
                "name": "sid",
                "value": "abc123",
                "domain": ".example.com",
                "path": "/",
                "expirationDate": 1900000000,
                "httpOnly": true,
                "secure": true,
                "sameSite": "Lax"
            }
        ]"#;
        let parsed = parse_cookies_json(json_input).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].name, "sid");
        assert!(parsed[0].http_only);
        assert_eq!(parsed[0].expires, Some(1900000000.0));

        let netscape = format_netscape_cookies(&parsed);
        assert!(
            netscape.contains("#HttpOnly_.example.com\tTRUE\t/\tTRUE\t1900000000\tsid\tabc123")
        );

        let re_parsed = parse_netscape_cookies(&netscape).unwrap();
        assert_eq!(re_parsed.len(), 1);
        assert_eq!(re_parsed[0].domain, ".example.com");
        assert!(re_parsed[0].http_only);
        assert!(re_parsed[0].secure);
        assert_eq!(re_parsed[0].expires, Some(1900000000.0));
    }
}
