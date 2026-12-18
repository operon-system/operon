use rusqlite::{Connection, Result, params};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Debug, Serialize, Deserialize, ToSchema, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ProxyRecord {
    pub id: String,
    pub workspace_id: String,
    pub name: Option<String>,
    pub protocol: String,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
    pub country_code: Option<String>,
    pub latency_ms: Option<i64>,
    pub status: String,
    pub is_active: bool,
    pub tags: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl ProxyRecord {
    /// Formats a full upstream proxy URI (`scheme://[user:pass@]host:port`) with an override password.
    pub fn to_uri_with_password(&self, password: Option<&str>) -> String {
        let scheme = self.protocol.trim().to_ascii_lowercase();
        let has_creds = self.username.as_deref().is_some_and(|u| !u.is_empty())
            || password.is_some_and(|p| !p.is_empty());
        if has_creds {
            format!(
                "{}://{}:{}@{}:{}",
                scheme,
                self.username.as_deref().unwrap_or(""),
                password.unwrap_or(""),
                self.host,
                self.port
            )
        } else {
            format!("{}://{}:{}", scheme, self.host, self.port)
        }
    }

    pub fn redacted_uri(&self) -> String {
        browser::redact_proxy_url(&self.to_uri_with_password(self.password.as_deref()))
    }
}

#[derive(Debug, Clone, Default)]
pub struct CreateProxyRecord<'a> {
    pub id: &'a str,
    pub workspace_id: &'a str,
    pub name: Option<&'a str>,
    pub protocol: &'a str,
    pub host: &'a str,
    pub port: u16,
    pub username: Option<&'a str>,
    pub password: Option<&'a str>,
    pub country_code: Option<&'a str>,
    pub tags: Option<&'a [String]>,
}

#[derive(Debug, Clone, Default)]
pub struct PatchProxyRecord<'a> {
    pub name: Option<Option<&'a str>>,
    pub protocol: Option<&'a str>,
    pub host: Option<&'a str>,
    pub port: Option<u16>,
    pub username: Option<Option<&'a str>>,
    pub password: Option<Option<&'a str>>,
    pub is_active: Option<bool>,
    pub tags: Option<&'a [String]>,
}

/// Parses bulk proxy lines in URI (`socks5://u:p@h:p`), `host:port:user:pass`, or `host:port` formats.
pub fn parse_bulk_proxy_lines(raw: &str, default_protocol: &str) -> Vec<browser::ProxyEndpoint> {
    let mut out = Vec::new();
    let fallback_proto = match default_protocol.trim().to_ascii_lowercase().as_str() {
        "http" | "https" | "socks5" | "socks5h" => default_protocol.trim().to_ascii_lowercase(),
        _ => "socks5".to_string(),
    };

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed.contains("://") {
            if let Ok(ep) = browser::ProxyEndpoint::parse(trimmed) {
                out.push(ep);
            }
            continue;
        }
        let mut parts = trimmed.split(':');
        match (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) {
            (Some(host), Some(port_s), None, None, None) => {
                if let Ok(port) = port_s.trim().parse::<u16>() {
                    out.push(browser::ProxyEndpoint {
                        scheme: fallback_proto.clone(),
                        host: host.trim().to_string(),
                        port,
                        username: None,
                        password: None,
                    });
                }
            }
            (Some(host), Some(port_s), Some(user), Some(pass), None) => {
                if let Ok(port) = port_s.trim().parse::<u16>() {
                    out.push(browser::ProxyEndpoint {
                        scheme: fallback_proto.clone(),
                        host: host.trim().to_string(),
                        port,
                        username: Some(user.trim().to_string()),
                        password: Some(pass.trim().to_string()),
                    });
                }
            }
            _ => {}
        }
    }
    out
}

const PROXY_SELECT_COLS: &str = "id, workspace_id, name, protocol, host, port, username, password, country_code, latency_ms, status, is_active, tags, created_at, updated_at";

fn map_proxy_row(row: &rusqlite::Row<'_>) -> Result<ProxyRecord> {
    let port_i: i64 = row.get(5)?;
    let port = u16::try_from(port_i)
        .ok()
        .filter(|&p| p >= 1)
        .ok_or_else(|| {
            rusqlite::Error::FromSqlConversionFailure(
                5,
                rusqlite::types::Type::Integer,
                format!("Invalid stored proxy port: {port_i}").into(),
            )
        })?;
    let is_active_i: i64 = row.get(11)?;
    let tags_raw: Option<String> = row.get(12)?;
    let tags: Vec<String> = tags_raw
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or_default();

    Ok(ProxyRecord {
        id: row.get(0)?,
        workspace_id: row.get(1)?,
        name: row.get(2)?,
        protocol: row.get(3)?,
        host: row.get(4)?,
        port,
        username: row.get(6)?,
        password: row.get(7)?,
        country_code: row.get(8)?,
        latency_ms: row.get(9)?,
        status: row.get(10)?,
        is_active: is_active_i != 0,
        tags,
        created_at: row.get(13)?,
        updated_at: row.get(14)?,
    })
}

pub struct SqliteProxyRepository<'a> {
    pub conn: &'a Connection,
}

impl<'a> SqliteProxyRepository<'a> {
    pub fn new(conn: &'a Connection) -> Self {
        Self { conn }
    }

    pub fn create_proxy(&self, input: &CreateProxyRecord<'_>) -> Result<()> {
        let workspace_id = if input.workspace_id.trim().is_empty() {
            super::workspaces::resolve_fallback_workspace_id(self.conn)?
        } else {
            input.workspace_id.trim().to_string()
        };
        let tags_json = input
            .tags
            .map(|t| serde_json::to_string(t).unwrap_or_else(|_| "[]".to_string()))
            .unwrap_or_else(|| "[]".to_string());

        self.conn.execute(
            "INSERT INTO proxies (id, workspace_id, name, protocol, host, port, username, password, country_code, tags) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                input.id,
                workspace_id,
                input.name,
                input.protocol,
                input.host,
                input.port as i64,
                input.username,
                input.password,
                input.country_code,
                tags_json
            ],
        )?;
        Ok(())
    }

    pub fn get_proxy(&self, id: &str) -> Result<Option<ProxyRecord>> {
        let sql = format!("SELECT {PROXY_SELECT_COLS} FROM proxies WHERE id = ?1");
        let mut stmt = self.conn.prepare(&sql)?;
        let mut iter = stmt.query_map(params![id], map_proxy_row)?;
        match iter.next() {
            Some(row) => Ok(Some(row?)),
            None => Ok(None),
        }
    }

    pub fn list_proxies(
        &self,
        workspace_id: Option<&str>,
        search: Option<&str>,
    ) -> Result<Vec<ProxyRecord>> {
        let ws = workspace_id.map(str::trim).filter(|s| !s.is_empty());
        let pat = search
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", s));

        let mut list = Vec::new();
        match (ws, pat) {
            (Some(w), Some(p)) => {
                let sql = format!(
                    "SELECT {PROXY_SELECT_COLS} FROM proxies WHERE workspace_id = ?1 AND (COALESCE(name, '') LIKE ?2 OR host LIKE ?2 OR COALESCE(country_code, '') LIKE ?2) ORDER BY created_at DESC"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                for row in stmt.query_map(params![w, p], map_proxy_row)? {
                    list.push(row?);
                }
            }
            (Some(w), None) => {
                let sql = format!(
                    "SELECT {PROXY_SELECT_COLS} FROM proxies WHERE workspace_id = ?1 ORDER BY created_at DESC"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                for row in stmt.query_map(params![w], map_proxy_row)? {
                    list.push(row?);
                }
            }
            (None, Some(p)) => {
                let sql = format!(
                    "SELECT {PROXY_SELECT_COLS} FROM proxies WHERE (COALESCE(name, '') LIKE ?1 OR host LIKE ?1 OR COALESCE(country_code, '') LIKE ?1) ORDER BY created_at DESC"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                for row in stmt.query_map(params![p], map_proxy_row)? {
                    list.push(row?);
                }
            }
            (None, None) => {
                let sql =
                    format!("SELECT {PROXY_SELECT_COLS} FROM proxies ORDER BY created_at DESC");
                let mut stmt = self.conn.prepare(&sql)?;
                for row in stmt.query_map([], map_proxy_row)? {
                    list.push(row?);
                }
            }
        }
        Ok(list)
    }

    pub fn patch_proxy(&self, id: &str, patch: &PatchProxyRecord<'_>) -> Result<usize> {
        let Some(existing) = self.get_proxy(id)? else {
            return Ok(0);
        };
        let next_name = match patch.name {
            Some(v) => v,
            None => existing.name.as_deref(),
        };
        let next_proto = patch.protocol.unwrap_or(&existing.protocol);
        let next_host = patch.host.unwrap_or(&existing.host);
        let next_port = patch.port.unwrap_or(existing.port);
        let next_user = match patch.username {
            Some(v) => v,
            None => existing.username.as_deref(),
        };
        let next_pass = match patch.password {
            Some(v) => v,
            None => existing.password.as_deref(),
        };
        let next_active = if patch.is_active.unwrap_or(existing.is_active) {
            1i64
        } else {
            0i64
        };
        let next_tags = match patch.tags {
            Some(t) => serde_json::to_string(t).unwrap_or_else(|_| "[]".to_string()),
            None => serde_json::to_string(&existing.tags).unwrap_or_else(|_| "[]".to_string()),
        };

        self.conn.execute(
            "UPDATE proxies SET name = ?1, protocol = ?2, host = ?3, port = ?4, username = ?5, password = ?6, is_active = ?7, tags = ?8, updated_at = CURRENT_TIMESTAMP WHERE id = ?9",
            params![
                next_name,
                next_proto,
                next_host,
                next_port as i64,
                next_user,
                next_pass,
                next_active,
                next_tags,
                id
            ],
        )
    }

    pub fn update_probe_result(
        &self,
        id: &str,
        country_code: Option<&str>,
        latency_ms: i64,
        status: &str,
    ) -> Result<usize> {
        self.conn.execute(
            "UPDATE proxies SET country_code = COALESCE(?1, country_code), latency_ms = ?2, status = ?3, updated_at = CURRENT_TIMESTAMP WHERE id = ?4",
            params![country_code, latency_ms, status, id],
        )
    }

    pub fn count_attached_browsers(&self, id: &str) -> Result<i64> {
        self.conn.query_row(
            "SELECT COUNT(*) FROM browsers WHERE proxy_id = ?1 AND deleted_at IS NULL",
            params![id],
            |row| row.get(0),
        )
    }

    pub fn delete_proxy(&self, id: &str) -> Result<usize> {
        self.conn
            .execute("DELETE FROM proxies WHERE id = ?1", params![id])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::db::OperonDb;

    #[test]
    fn bulk_parse_and_sqlite_proxy_crud() {
        let parsed = parse_bulk_proxy_lines(
            "10.0.0.1:1080:u1:p1\nhttp://u2:p2@10.0.0.2:8080\n# comment\n192.168.1.1:9000",
            "socks5",
        );
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].username.as_deref(), Some("u1"));
        assert_eq!(parsed[1].scheme, "http");
        assert_eq!(parsed[2].port, 9000);

        let db = OperonDb::new_in_memory().unwrap();
        let repo = db.proxies();
        repo.create_proxy(&CreateProxyRecord {
            id: "px_1",
            workspace_id: "local-default",
            name: Some("US Residential"),
            protocol: "socks5",
            host: "1.2.3.4",
            port: 1080,
            username: Some("u"),
            password: Some("p"),
            ..Default::default()
        })
        .unwrap();

        let fetched = repo.get_proxy("px_1").unwrap().unwrap();
        assert_eq!(
            fetched.to_uri_with_password(fetched.password.as_deref()),
            "socks5://u:p@1.2.3.4:1080"
        );
        assert_eq!(fetched.redacted_uri(), "socks5://***@1.2.3.4:1080");

        repo.update_probe_result("px_1", Some("US"), 120, "alive")
            .unwrap();
        assert_eq!(repo.get_proxy("px_1").unwrap().unwrap().status, "alive");
        assert_eq!(repo.delete_proxy("px_1").unwrap(), 1);
    }
}
