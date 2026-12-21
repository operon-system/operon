use anyhow::{Result, anyhow};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as B64;
use futures::FutureExt;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{RwLock, Semaphore, watch};

const MAX_CONCURRENT_FORWARDER_CONNS: usize = 512;
const SOCKS5_MAX_PKT_LEN: usize = 4 + 1 + 255 + 2;

async fn read_socks5_addr_packet(
    stream: &mut TcpStream,
    head: [u8; 4],
    out: &mut [u8; SOCKS5_MAX_PKT_LEN],
    kind: &str,
) -> Result<usize> {
    out[..4].copy_from_slice(&head);
    let addr_len = match head[3] {
        0x01 => {
            stream.read_exact(&mut out[4..8]).await?;
            4
        }
        0x03 => {
            let mut len = [0u8; 1];
            stream.read_exact(&mut len).await?;
            out[4] = len[0];
            let dlen = len[0] as usize;
            stream.read_exact(&mut out[5..5 + dlen]).await?;
            1 + dlen
        }
        0x04 => {
            stream.read_exact(&mut out[4..20]).await?;
            16
        }
        other => return Err(anyhow!("Unsupported SOCKS5 {} ATYP: {}", kind, other)),
    };
    let end = 4 + addr_len + 2;
    stream.read_exact(&mut out[4 + addr_len..end]).await?;
    Ok(end)
}

type ForwarderMap = Arc<RwLock<HashMap<String, Arc<ProxyForwarder>>>>;

/// Global registry tracking session-scoped local proxy forwarders by browser ID.
pub fn browser_forwarders() -> &'static ForwarderMap {
    static FORWARDERS: OnceLock<ForwarderMap> = OnceLock::new();
    FORWARDERS.get_or_init(|| Arc::new(RwLock::new(HashMap::new())))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyEndpoint {
    pub scheme: String,
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
    pub password: Option<String>,
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            )
        {
            out.push(((hi << 4) | lo) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn split_host_port(authority: &str, default_port: u16) -> Result<(String, u16)> {
    let clean = authority.split('/').next().unwrap_or(authority).trim();
    if clean.is_empty() {
        return Err(anyhow!("Missing proxy host"));
    }

    if let Some(rest) = clean.strip_prefix('[') {
        let end_bracket = rest
            .find(']')
            .ok_or_else(|| anyhow!("Malformed IPv6 proxy host"))?;
        let host = format!("[{}]", &rest[..end_bracket]);
        let after = rest[end_bracket + 1..].trim();
        let port = if let Some(p) = after.strip_prefix(':') {
            p.parse::<u16>()
                .map_err(|_| anyhow!("Invalid proxy port '{}'", p))?
        } else {
            default_port
        };
        return Ok((host, port));
    }

    if let Some((host, port_str)) = clean.rsplit_once(':') {
        if host.is_empty() {
            return Err(anyhow!("Missing proxy host before port"));
        }
        let port = port_str
            .parse::<u16>()
            .map_err(|_| anyhow!("Invalid proxy port '{}'", port_str))?;
        Ok((host.to_string(), port))
    } else {
        Ok((clean.to_string(), default_port))
    }
}

impl ProxyEndpoint {
    pub fn parse(raw: &str) -> Result<Self> {
        let trimmed = raw.trim();
        let (scheme_raw, rest) = trimmed.split_once("://").ok_or_else(|| {
            anyhow!("Missing proxy scheme (expected http://, https://, socks5://, or socks5h://)")
        })?;
        let scheme = scheme_raw.to_ascii_lowercase();
        let default_port = match scheme.as_str() {
            "http" => 8080,
            "https" => 443,
            "socks5" | "socks5h" => 1080,
            other => return Err(anyhow!("Unsupported proxy scheme '{}'", other)),
        };

        let (userinfo, host_part) = match rest.rsplit_once('@') {
            Some((ui, hp)) => (Some(ui), hp),
            None => (None, rest),
        };

        let (username, password) = if let Some(ui) = userinfo {
            match ui.split_once(':') {
                Some((u, p)) => (Some(percent_decode(u)), Some(percent_decode(p))),
                None => (Some(percent_decode(ui)), Some(String::new())),
            }
        } else {
            (None, None)
        };

        let (host, port) = split_host_port(host_part, default_port)?;
        Ok(Self {
            scheme,
            host,
            port,
            username,
            password,
        })
    }

    pub fn has_credentials(&self) -> bool {
        self.username.as_ref().is_some_and(|u| !u.is_empty())
            || self.password.as_ref().is_some_and(|p| !p.is_empty())
    }

    pub fn connect_addr(&self) -> String {
        format!("{}:{}", self.host, self.port)
    }

    pub fn redacted_url(&self) -> String {
        if self.has_credentials() {
            format!("{}://***@{}:{}", self.scheme, self.host, self.port)
        } else {
            format!("{}://{}:{}", self.scheme, self.host, self.port)
        }
    }
}

/// Redacts embedded userinfo in proxy URLs before logging.
pub fn redact_proxy_url(raw: &str) -> String {
    match ProxyEndpoint::parse(raw) {
        Ok(ep) => ep.redacted_url(),
        Err(_) => "<invalid-proxy-url>".to_string(),
    }
}

/// Session-scoped local proxy bridge converting unauthenticated local Chromium
/// traffic into authenticated HTTP CONNECT or SOCKS5 RFC 1929 upstream sessions.
pub struct ProxyForwarder {
    local_port: u16,
    local_scheme: String,
    redacted_upstream: String,
    shutdown: watch::Sender<bool>,
}

impl ProxyForwarder {
    pub async fn start(upstream_url: &str) -> Result<Self> {
        let upstream = Arc::new(ProxyEndpoint::parse(upstream_url)?);
        if upstream.scheme.eq_ignore_ascii_case("https") {
            return Err(anyhow!(
                "HTTPS upstream proxy is not supported without TLS wrapping; use http:// or socks5://"
            ));
        }
        let local_scheme = match upstream.scheme.as_str() {
            "socks5" | "socks5h" => "socks5".to_string(),
            _ => "http".to_string(),
        };

        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let local_port = listener.local_addr()?.port();
        let redacted_upstream = upstream.redacted_url();
        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);

        tracing::info!(
            "[ProxyForwarder] Listening on {}://127.0.0.1:{} -> {}",
            local_scheme,
            local_port,
            redacted_upstream
        );

        let is_socks5 = local_scheme == "socks5";
        let conn_semaphore = Arc::new(Semaphore::new(MAX_CONCURRENT_FORWARDER_CONNS));
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    changed = shutdown_rx.changed() => {
                        if changed.is_err() || *shutdown_rx.borrow() {
                            break;
                        }
                    }
                    accept_res = listener.accept() => {
                        match accept_res {
                            Ok((stream, _)) => {
                                let permit = tokio::select! {
                                    changed = shutdown_rx.changed() => {
                                        if changed.is_err() || *shutdown_rx.borrow() {
                                            break;
                                        }
                                        continue;
                                    }
                                    res = Arc::clone(&conn_semaphore).acquire_owned() => {
                                        let Ok(permit) = res else {
                                            break;
                                        };
                                        permit
                                    }
                                };
                                let up = Arc::clone(&upstream);
                                let mut conn_rx = shutdown_rx.clone();
                                tokio::spawn(async move {
                                    let _permit = permit;
                                    let task = if is_socks5 {
                                        handle_socks5_client(stream, up).boxed()
                                    } else {
                                        handle_http_client(stream, up).boxed()
                                    };
                                    tokio::select! {
                                        res = task => {
                                            if let Err(e) = res {
                                                tracing::debug!("[ProxyForwarder] Connection closed: {}", e);
                                            }
                                        }
                                        _ = conn_rx.changed() => {}
                                    }
                                });
                            }
                            Err(e) => {
                                tracing::warn!("[ProxyForwarder] Accept error: {}", e);
                                break;
                            }
                        }
                    }
                }
            }
        });

        Ok(Self {
            local_port,
            local_scheme,
            redacted_upstream,
            shutdown: shutdown_tx,
        })
    }

    pub fn local_port(&self) -> u16 {
        self.local_port
    }

    pub fn local_proxy_url(&self) -> String {
        format!("{}://127.0.0.1:{}", self.local_scheme, self.local_port)
    }

    pub fn redacted_upstream(&self) -> &str {
        &self.redacted_upstream
    }

    pub fn shutdown(&self) {
        let _ = self.shutdown.send(true);
    }
}

impl Drop for ProxyForwarder {
    fn drop(&mut self) {
        let _ = self.shutdown.send(true);
    }
}

async fn handle_socks5_client(mut client: TcpStream, upstream: Arc<ProxyEndpoint>) -> Result<()> {
    // 1. Read client greeting (Chromium speaks NO AUTH) with timeout
    let (full_req, full_req_len) =
        tokio::time::timeout(std::time::Duration::from_secs(15), async {
            let mut head = [0u8; 2];
            client.read_exact(&mut head).await?;
            if head[0] != 0x05 {
                return Err(anyhow!("Invalid SOCKS version from local client"));
            }
            let nmethods = head[1] as usize;
            let mut methods = [0u8; 255];
            client.read_exact(&mut methods[..nmethods]).await?;

            // Reply NO AUTH (0x00) to Chromium
            client.write_all(&[0x05, 0x00]).await?;

            // 2. Read Chromium's CONNECT request into stack buffer
            let mut req_head = [0u8; 4];
            client.read_exact(&mut req_head).await?;
            if req_head[0] != 0x05 {
                return Err(anyhow!("Invalid SOCKS5 request version"));
            }
            if req_head[1] != 0x01 {
                let _ = client
                    .write_all(&[0x05, 0x07, 0x00, 0x01, 0, 0, 0, 0, 0, 0])
                    .await;
                let _ = client.shutdown().await;
                return Err(anyhow!("Unsupported SOCKS5 command ({})", req_head[1]));
            }
            let mut full_req = [0u8; SOCKS5_MAX_PKT_LEN];
            let full_req_len =
                read_socks5_addr_packet(&mut client, req_head, &mut full_req, "request").await?;
            Ok::<_, anyhow::Error>((full_req, full_req_len))
        })
        .await
        .map_err(|_| anyhow!("Local SOCKS5 client handshake timed out after 15s"))??;

    // 3. Connect upstream and perform RFC 1928 + RFC 1929 auth
    let mut up = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        let mut up = TcpStream::connect(upstream.connect_addr()).await?;
        if upstream.has_credentials() {
            up.write_all(&[0x05, 0x02, 0x00, 0x02]).await?;
        } else {
            up.write_all(&[0x05, 0x01, 0x00]).await?;
        }

        let mut up_choice = [0u8; 2];
        up.read_exact(&mut up_choice).await?;
        if up_choice[0] != 0x05 {
            return Err(anyhow!("Upstream did not speak SOCKS5"));
        }
        if up_choice[1] == 0x02 {
            let user = upstream.username.as_deref().unwrap_or("").as_bytes();
            let pass = upstream.password.as_deref().unwrap_or("").as_bytes();
            if user.len() > 255 || pass.len() > 255 {
                return Err(anyhow!("SOCKS5 credentials exceed 255 bytes"));
            }
            let mut auth_pkt = [0u8; 3 + 255 + 255];
            auth_pkt[0] = 0x01;
            auth_pkt[1] = user.len() as u8;
            auth_pkt[2..2 + user.len()].copy_from_slice(user);
            let pass_idx = 2 + user.len();
            auth_pkt[pass_idx] = pass.len() as u8;
            let auth_end = pass_idx + 1 + pass.len();
            auth_pkt[pass_idx + 1..auth_end].copy_from_slice(pass);
            up.write_all(&auth_pkt[..auth_end]).await?;

            let mut auth_resp = [0u8; 2];
            up.read_exact(&mut auth_resp).await?;
            if auth_resp[1] != 0x00 {
                return Err(anyhow!("Upstream SOCKS5 authentication rejected"));
            }
        } else if up_choice[1] != 0x00 {
            return Err(anyhow!(
                "Upstream SOCKS5 rejected auth method ({})",
                up_choice[1]
            ));
        }

        // 4. Forward Chromium's CONNECT request and read upstream reply into stack buffer
        up.write_all(&full_req[..full_req_len]).await?;
        let mut rep_head = [0u8; 4];
        up.read_exact(&mut rep_head).await?;
        let mut full_rep = [0u8; SOCKS5_MAX_PKT_LEN];
        let full_rep_len =
            read_socks5_addr_packet(&mut up, rep_head, &mut full_rep, "reply").await?;
        client.write_all(&full_rep[..full_rep_len]).await?;

        if rep_head[1] != 0x00 {
            return Err(anyhow!("Upstream SOCKS5 connect status {}", rep_head[1]));
        }

        Ok::<TcpStream, anyhow::Error>(up)
    })
    .await
    .map_err(|_| anyhow!("Upstream SOCKS5 handshake timed out after 15s"))??;

    let _ = tokio::io::copy_bidirectional(&mut client, &mut up).await;
    Ok(())
}

async fn handle_http_client(mut client: TcpStream, upstream: Arc<ProxyEndpoint>) -> Result<()> {
    let mut buf = Vec::with_capacity(2048);
    let mut tmp = [0u8; 1024];
    let header_end = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        loop {
            let n = client.read(&mut tmp).await?;
            if n == 0 {
                return Ok::<Option<usize>, anyhow::Error>(None);
            }
            buf.extend_from_slice(&tmp[..n]);
            if let Some(pos) = find_header_end(&buf) {
                return Ok(Some(pos));
            }
            if buf.len() > 65536 {
                return Err(anyhow!("HTTP proxy request header too large"));
            }
        }
    })
    .await
    .map_err(|_| anyhow!("Local HTTP proxy header read timed out after 15s"))??;
    let Some(header_end) = header_end else {
        return Ok(());
    };

    let raw_headers = String::from_utf8_lossy(&buf[..header_end]);
    let trailing = &buf[header_end + 4..];

    let mut lines = raw_headers.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let is_connect = request_line
        .split_whitespace()
        .next()
        .is_some_and(|method| method.eq_ignore_ascii_case("CONNECT"));
    let mut rewritten = String::with_capacity(raw_headers.len() + 128);
    rewritten.push_str(request_line);
    rewritten.push_str("\r\n");

    for line in lines {
        if line.is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("proxy-authorization:")
            || (!is_connect
                && (lower.starts_with("proxy-connection:") || lower.starts_with("connection:")))
        {
            continue;
        }
        rewritten.push_str(line);
        rewritten.push_str("\r\n");
    }

    if !is_connect {
        // Force close per request so Chromium opens a fresh socket and re-injects Proxy-Authorization on every plain HTTP request.
        rewritten.push_str("Connection: close\r\n");
        rewritten.push_str("Proxy-Connection: close\r\n");
    }

    if upstream.has_credentials() {
        let user = upstream.username.as_deref().unwrap_or("");
        let pass = upstream.password.as_deref().unwrap_or("");
        let creds = B64.encode(format!("{}:{}", user, pass));
        rewritten.push_str(&format!("Proxy-Authorization: Basic {}\r\n", creds));
    }
    rewritten.push_str("\r\n");

    let mut up = tokio::time::timeout(
        std::time::Duration::from_secs(15),
        TcpStream::connect(upstream.connect_addr()),
    )
    .await
    .map_err(|_| anyhow!("Upstream proxy connect timed out after 15s"))??;
    up.write_all(rewritten.as_bytes()).await?;
    if !trailing.is_empty() {
        up.write_all(trailing).await?;
    }

    let _ = tokio::io::copy_bidirectional(&mut client, &mut up).await;
    Ok(())
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_proxy_urls_handles_auth_ipv6_and_redaction() {
        let p = ProxyEndpoint::parse("socks5h://alice:p%40ss@10.0.0.2:1080").unwrap();
        assert_eq!(p.scheme, "socks5h");
        assert_eq!(p.host, "10.0.0.2");
        assert_eq!(p.port, 1080);
        assert_eq!(p.username.as_deref(), Some("alice"));
        assert_eq!(p.password.as_deref(), Some("p@ss"));
        assert!(p.has_credentials());
        assert_eq!(p.redacted_url(), "socks5h://***@10.0.0.2:1080");

        let ipv6 = ProxyEndpoint::parse("http://[::1]:8888").unwrap();
        assert_eq!(ipv6.host, "[::1]");
        assert_eq!(ipv6.port, 8888);
        assert!(!ipv6.has_credentials());
        assert_eq!(
            redact_proxy_url("http://u:secret@1.2.3.4:8080"),
            "http://***@1.2.3.4:8080"
        );
    }

    #[tokio::test]
    async fn socks5_forwarder_bridges_rfc1929_auth_to_mock_upstream() {
        let mock_up = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let up_port = mock_up.local_addr().unwrap().port();

        let server_task = tokio::spawn(async move {
            let (mut sock, _) = mock_up.accept().await.unwrap();
            let mut g = [0u8; 4];
            sock.read_exact(&mut g).await.unwrap();
            assert_eq!(g[0], 0x05);
            // Select USERNAME/PASSWORD auth (0x02)
            sock.write_all(&[0x05, 0x02]).await.unwrap();

            let mut ah = [0u8; 2];
            sock.read_exact(&mut ah).await.unwrap();
            assert_eq!(ah[0], 0x01);
            let mut u = vec![0u8; ah[1] as usize];
            sock.read_exact(&mut u).await.unwrap();
            let mut pl = [0u8; 1];
            sock.read_exact(&mut pl).await.unwrap();
            let mut p = vec![0u8; pl[0] as usize];
            sock.read_exact(&mut p).await.unwrap();
            assert_eq!(String::from_utf8_lossy(&u), "opnuser");
            assert_eq!(String::from_utf8_lossy(&p), "opnpass");
            sock.write_all(&[0x01, 0x00]).await.unwrap();

            // Read CONNECT request: 0x05 0x01 0x00 0x01 + 4 ip + 2 port = 10 bytes
            let mut req = [0u8; 10];
            sock.read_exact(&mut req).await.unwrap();
            assert_eq!(req[1], 0x01);
            sock.write_all(&[0x05, 0x00, 0x00, 0x01, 127, 0, 0, 1, 0, 80])
                .await
                .unwrap();

            let mut echo = [0u8; 4];
            sock.read_exact(&mut echo).await.unwrap();
            sock.write_all(&echo).await.unwrap();
        });

        let fwd = ProxyForwarder::start(&format!("socks5://opnuser:opnpass@127.0.0.1:{}", up_port))
            .await
            .unwrap();

        let mut client = TcpStream::connect(format!("127.0.0.1:{}", fwd.local_port()))
            .await
            .unwrap();
        client.write_all(&[0x05, 0x01, 0x00]).await.unwrap();
        let mut choice = [0u8; 2];
        client.read_exact(&mut choice).await.unwrap();
        assert_eq!(choice, [0x05, 0x00]);

        client
            .write_all(&[0x05, 0x01, 0x00, 0x01, 93, 184, 216, 34, 0, 80])
            .await
            .unwrap();
        let mut rep = [0u8; 10];
        client.read_exact(&mut rep).await.unwrap();
        assert_eq!(rep[1], 0x00);

        client.write_all(b"ping").await.unwrap();
        let mut pong = [0u8; 4];
        client.read_exact(&mut pong).await.unwrap();
        assert_eq!(&pong, b"ping");

        fwd.shutdown();
        server_task.await.unwrap();
    }

    #[tokio::test]
    async fn http_connect_forwarder_injects_proxy_authorization_header() {
        let mock_up = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let up_port = mock_up.local_addr().unwrap().port();

        let server_task = tokio::spawn(async move {
            let (mut sock, _) = mock_up.accept().await.unwrap();
            let mut buf = Vec::new();
            let mut tmp = [0u8; 512];
            loop {
                let n = sock.read(&mut tmp).await.unwrap();
                buf.extend_from_slice(&tmp[..n]);
                if find_header_end(&buf).is_some() {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&buf);
            let expected_auth =
                format!("Proxy-Authorization: Basic {}", B64.encode("alice:secret"));
            assert!(
                text.contains(&expected_auth),
                "Missing auth header in:\n{}",
                text
            );
            assert!(
                !text.to_ascii_lowercase().contains("connection: close"),
                "CONNECT tunnel must not inject Connection: close:\n{}",
                text
            );

            sock.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .await
                .unwrap();
            let mut data = [0u8; 5];
            sock.read_exact(&mut data).await.unwrap();
            sock.write_all(&data).await.unwrap();
        });

        let fwd = ProxyForwarder::start(&format!("http://alice:secret@127.0.0.1:{}", up_port))
            .await
            .unwrap();

        let mut client = TcpStream::connect(format!("127.0.0.1:{}", fwd.local_port()))
            .await
            .unwrap();
        client
            .write_all(b"CONNECT example.com:443 HTTP/1.1\r\nHost: example.com:443\r\n\r\n")
            .await
            .unwrap();

        let mut resp = [0u8; 39];
        client.read_exact(&mut resp).await.unwrap();
        assert!(String::from_utf8_lossy(&resp).contains("200 Connection Established"));

        client.write_all(b"hello").await.unwrap();
        let mut echoed = [0u8; 5];
        client.read_exact(&mut echoed).await.unwrap();
        assert_eq!(&echoed, b"hello");

        fwd.shutdown();
        server_task.await.unwrap();
    }

    #[tokio::test]
    async fn http_plain_request_injects_connection_close_and_auth() {
        let mock_up = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let up_port = mock_up.local_addr().unwrap().port();

        let server_task = tokio::spawn(async move {
            let (mut sock, _) = mock_up.accept().await.unwrap();
            let mut buf = Vec::new();
            let mut tmp = [0u8; 512];
            loop {
                let n = sock.read(&mut tmp).await.unwrap();
                buf.extend_from_slice(&tmp[..n]);
                if find_header_end(&buf).is_some() {
                    break;
                }
            }
            let text = String::from_utf8_lossy(&buf);
            let expected_auth =
                format!("Proxy-Authorization: Basic {}", B64.encode("alice:secret"));
            assert!(
                text.contains(&expected_auth),
                "Missing auth header:\n{}",
                text
            );
            assert!(
                text.contains("Connection: close\r\n"),
                "Plain HTTP should set Connection: close:\n{}",
                text
            );
            assert!(
                text.contains("Proxy-Connection: close\r\n"),
                "Plain HTTP should set Proxy-Connection: close:\n{}",
                text
            );
            sock.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                .await
                .unwrap();
        });

        let fwd = ProxyForwarder::start(&format!("http://alice:secret@127.0.0.1:{}", up_port))
            .await
            .unwrap();

        let mut client = TcpStream::connect(format!("127.0.0.1:{}", fwd.local_port()))
            .await
            .unwrap();
        client
            .write_all(
                b"GET http://example.com/ HTTP/1.1\r\nHost: example.com\r\nProxy-Connection: keep-alive\r\n\r\n",
            )
            .await
            .unwrap();

        let mut resp = Vec::new();
        client.read_to_end(&mut resp).await.unwrap();
        assert!(String::from_utf8_lossy(&resp).ends_with("ok"));

        fwd.shutdown();
        server_task.await.unwrap();
    }

    #[tokio::test]
    async fn socks5_forwarder_rejects_non_connect_commands() {
        let fwd = ProxyForwarder::start("socks5://user:pass@127.0.0.1:1080")
            .await
            .unwrap();
        let mut client = TcpStream::connect(format!("127.0.0.1:{}", fwd.local_port()))
            .await
            .unwrap();
        client.write_all(&[0x05, 0x01, 0x00]).await.unwrap();
        let mut greeting = [0u8; 2];
        client.read_exact(&mut greeting).await.unwrap();
        assert_eq!(greeting, [0x05, 0x00]);

        // BIND (0x02) must be rejected with command-not-supported (0x07).
        client
            .write_all(&[0x05, 0x02, 0x00, 0x01, 127, 0, 0, 1, 0, 80])
            .await
            .unwrap();
        let mut rep = [0u8; 10];
        client.read_exact(&mut rep).await.unwrap();
        assert_eq!(rep[1], 0x07);
        fwd.shutdown();
    }
}
