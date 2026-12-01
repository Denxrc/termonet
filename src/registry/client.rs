//! Network transport abstraction and bounded HTTPS client for registry fetches.

use crate::error::{Result, TermonetError};
use std::io::Read;
use std::time::Duration;

/// Maximum payload size for `registry.toml` (2 MiB).
pub const MAX_MANIFEST_BYTES: usize = 2 * 1024 * 1024;
/// Maximum payload size for individual rule/template files (512 KiB).
pub const MAX_ASSET_BYTES: usize = 512 * 1024;

/// Abstraction over HTTP text fetching to enable deterministic offline tests.
pub trait RegistryTransport: Send + Sync {
    /// Fetches UTF-8 text from `url`, enforcing a strict maximum byte limit.
    fn fetch_text(&self, url: &str, max_bytes: usize) -> Result<String>;
}

/// Production synchronous HTTPS client powered by `ureq` + `rustls`.
#[derive(Debug, Clone)]
pub struct HttpTransport {
    https_agent: ureq::Agent,
    local_agent: ureq::Agent,
}

const MAX_REDIRECTS: usize = 3;

impl HttpTransport {
    /// Creates a new transport with 5s connect / 10s read / 30s total timeouts.
    #[must_use]
    pub fn new() -> Self {
        let https_agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(5))
            .timeout_read(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .https_only(true)
            .redirects(0)
            .user_agent(concat!("termonet/", env!("CARGO_PKG_VERSION")))
            .build();

        let local_agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(5))
            .timeout_read(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .redirects(0)
            .user_agent(concat!("termonet/", env!("CARGO_PKG_VERSION")))
            .build();

        Self {
            https_agent,
            local_agent,
        }
    }
}

impl Default for HttpTransport {
    fn default() -> Self {
        Self::new()
    }
}

/// Strips userinfo, query parameters, and fragments before embedding a URL in error messages.
fn sanitize_url_for_error(url: &str) -> String {
    let without_query_frag = url.split(&['?', '#'][..]).next().unwrap_or("");
    let Some(scheme_end) = without_query_frag.find("://") else {
        return without_query_frag.to_string();
    };
    let (scheme, after_scheme) = without_query_frag.split_at(scheme_end + 3);
    let (authority, path) = match after_scheme.find('/') {
        Some(idx) => after_scheme.split_at(idx),
        None => (after_scheme, ""),
    };
    let clean_authority = match authority.rsplit_once('@') {
        Some((_, host)) => host,
        None => authority,
    };
    format!("{scheme}{clean_authority}{path}")
}

fn is_https_url(url: &str) -> bool {
    url.get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("https://"))
}

fn is_allowed_local_http(url: &str) -> bool {
    if !url
        .get(..7)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("http://"))
    {
        return false;
    }
    let rest = &url[7..];
    let authority = rest.split(&['/', '?', '#'][..]).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    if let Some(bracketed) = authority.strip_prefix("[::1]") {
        bracketed.is_empty()
            || bracketed
                .strip_prefix(':')
                .is_some_and(|port| !port.is_empty() && port.parse::<u16>().is_ok_and(|p| p > 0))
    } else if let Some((host, port)) = authority.split_once(':') {
        (host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1")
            && !port.is_empty()
            && port.parse::<u16>().is_ok_and(|p| p > 0)
    } else {
        authority.eq_ignore_ascii_case("localhost") || authority == "127.0.0.1"
    }
}

fn resolve_redirect_url(current_url: &str, location: &str) -> Result<String> {
    let loc = location.trim();
    if loc.is_empty() {
        return Err(TermonetError::Registry(format!(
            "Redirect from '{}' is missing a Location target",
            sanitize_url_for_error(current_url)
        )));
    }
    if loc.contains("://") {
        return Ok(loc.to_string());
    }
    if loc.starts_with("//") {
        let scheme_end = current_url.find("://").ok_or_else(|| {
            TermonetError::Registry("Invalid base URL for protocol-relative redirect".into())
        })?;
        return Ok(format!("{}:{loc}", &current_url[..scheme_end]));
    }
    let scheme_end = current_url
        .find("://")
        .ok_or_else(|| TermonetError::Registry("Invalid base URL for relative redirect".into()))?;
    let after_scheme = &current_url[scheme_end + 3..];
    let authority_end = after_scheme
        .find(&['/', '?', '#'][..])
        .unwrap_or(after_scheme.len());
    let origin = &current_url[..scheme_end + 3 + authority_end];
    if loc.starts_with('/') {
        Ok(format!("{origin}{loc}"))
    } else {
        let base_path = current_url
            .split(&['?', '#'][..])
            .next()
            .unwrap_or(current_url);
        let dir_end = base_path.rfind('/').unwrap_or(origin.len());
        let dir = if dir_end >= origin.len() {
            &base_path[..=dir_end]
        } else {
            origin
        };
        if dir.ends_with('/') {
            Ok(format!("{dir}{loc}"))
        } else {
            Ok(format!("{dir}/{loc}"))
        }
    }
}

impl RegistryTransport for HttpTransport {
    fn fetch_text(&self, url: &str, max_bytes: usize) -> Result<String> {
        let mut current_url = url.trim().to_string();
        let started_https = is_https_url(&current_url);

        let resp = {
            let mut final_resp = None;
            for hop in 0..=MAX_REDIRECTS {
                let safe_url = sanitize_url_for_error(&current_url);
                let agent = if is_https_url(&current_url) {
                    &self.https_agent
                } else if !started_https && is_allowed_local_http(&current_url) {
                    &self.local_agent
                } else {
                    return Err(TermonetError::Registry(format!(
                        "Only HTTPS repository URLs are allowed (rejected '{safe_url}')"
                    )));
                };

                let resp = agent.get(&current_url).call().map_err(|err| match err {
                    ureq::Error::Status(code, _) => TermonetError::Registry(format!(
                        "HTTP status {code} returned for '{safe_url}'"
                    )),
                    ureq::Error::Transport(t) => TermonetError::Registry(format!(
                        "HTTP transport error ({:?}) for '{safe_url}'",
                        t.kind()
                    )),
                })?;

                if (300..=399).contains(&resp.status()) {
                    if hop == MAX_REDIRECTS {
                        return Err(TermonetError::Registry(format!(
                            "Too many HTTP redirects for '{safe_url}'"
                        )));
                    }
                    let location = resp.header("Location").ok_or_else(|| {
                        TermonetError::Registry(format!(
                            "Redirect {} for '{safe_url}' is missing a Location header",
                            resp.status()
                        ))
                    })?;
                    let next_url = resolve_redirect_url(&current_url, location)?;
                    if started_https && !is_https_url(&next_url) {
                        return Err(TermonetError::Registry(format!(
                            "Refusing insecure redirect target '{}'",
                            sanitize_url_for_error(&next_url)
                        )));
                    }
                    current_url = next_url;
                    continue;
                }

                final_resp = Some(resp);
                break;
            }
            final_resp.ok_or_else(|| {
                TermonetError::Registry(format!(
                    "Too many HTTP redirects for '{}'",
                    sanitize_url_for_error(&current_url)
                ))
            })?
        };

        let safe_url = sanitize_url_for_error(&current_url);
        let declared_len = resp
            .header("Content-Length")
            .and_then(|len_str| len_str.trim().parse::<usize>().ok());
        if let Some(len) = declared_len
            && len > max_bytes
        {
            return Err(TermonetError::Registry(format!(
                "Response from '{safe_url}' ({len} bytes) exceeds maximum allowed size ({max_bytes} bytes)"
            )));
        }

        let mut buf = Vec::with_capacity(declared_len.unwrap_or(0).min(max_bytes));
        let limit = (max_bytes as u64).saturating_add(1);
        resp.into_reader()
            .take(limit)
            .read_to_end(&mut buf)
            .map_err(|err| {
                TermonetError::Registry(format!("Failed reading body from '{safe_url}': {err}"))
            })?;

        if buf.len() > max_bytes {
            return Err(TermonetError::Registry(format!(
                "Response from '{safe_url}' exceeds maximum allowed size ({max_bytes} bytes)"
            )));
        }

        let text = String::from_utf8(buf).map_err(|err| {
            TermonetError::Registry(format!("Invalid UTF-8 payload from '{safe_url}': {err}"))
        })?;
        if text.trim().is_empty() {
            return Err(TermonetError::Registry(format!(
                "Received empty response payload from '{safe_url}'"
            )));
        }
        Ok(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::{TcpListener, TcpStream};

    #[test]
    fn test_http_transport_rejects_insecure_url() {
        let transport = HttpTransport::new();
        let res = transport.fetch_text("http://example.com/registry.toml", MAX_MANIFEST_BYTES);
        assert!(res.is_err());
        let err = res.unwrap_err().to_string();
        assert!(err.contains("HTTPS"), "Unexpected error: {err}");
    }

    #[test]
    fn test_http_transport_rejects_oversized_payload() {
        let transport = HttpTransport::new();
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind local test listener");
        let addr = listener.local_addr().unwrap();

        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut req_buf = [0u8; 512];
                let _ = stream.read(&mut req_buf);
                let body = "A".repeat(256);
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        });

        let url = format!("http://{}/registry.toml", addr);
        let oversized = transport.fetch_text(&url, 128);
        let _ = TcpStream::connect_timeout(&addr, Duration::from_millis(100));
        let _ = handle.join();

        assert!(oversized.is_err());
        let err_msg = oversized.unwrap_err().to_string();
        assert!(
            err_msg.contains("exceeds maximum allowed size"),
            "Unexpected error message: {err_msg}"
        );
    }

    #[test]
    fn test_http_transport_reads_valid_payload() {
        let transport = HttpTransport::new();
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind local test listener");
        let addr = listener.local_addr().unwrap();

        let handle = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut req_buf = [0u8; 512];
                let _ = stream.read(&mut req_buf);
                let body = "schema_version = 1\n";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        });

        let url = format!("http://{}/registry.toml", addr);
        let body = transport.fetch_text(&url, 1024).unwrap();
        let _ = handle.join();
        assert_eq!(body, "schema_version = 1\n");
    }

    #[test]
    fn test_stress_http_transport_userinfo_bypass_and_non_utf8() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let server = std::thread::spawn(move || {
            for idx in 0..2 {
                if let Ok((mut stream, _)) = listener.accept() {
                    let mut buf = [0u8; 512];
                    let _ = stream.read(&mut buf);
                    if idx == 0 {
                        let _ = stream.write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\nConnection: close\r\n\r\nhello",
                        );
                    } else {
                        let mut resp =
                            b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\n"
                                .to_vec();
                        resp.extend_from_slice(&[0xff, 0xfe, 0xfd, 0xfc]);
                        let _ = stream.write_all(&resp);
                    }
                }
            }
        });

        let transport = HttpTransport::new();

        // Userinfo trick http://localhost:@127.0.0.1:<port> must be rejected as non-localhost authority
        let userinfo_url = format!("http://localhost:@127.0.0.1:{}/registry.toml", addr.port());
        let bypass_res = transport.fetch_text(&userinfo_url, MAX_MANIFEST_BYTES);
        assert!(
            bypass_res.is_err(),
            "HttpTransport must reject userinfo SSRF bypass URL: {bypass_res:?}"
        );

        // Non-UTF-8 payload from localhost must error cleanly
        let bad_utf8_url = format!("http://{addr}/bad_utf8");
        assert!(
            transport
                .fetch_text(&bad_utf8_url, MAX_ASSET_BYTES)
                .is_err()
        );

        let _ = std::net::TcpStream::connect_timeout(&addr, Duration::from_millis(50));
        let _ = server.join();
    }

    #[test]
    fn test_error_redacts_userinfo_and_query_tokens() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        drop(listener); // unused port refuses connection immediately

        let transport = HttpTransport::new();
        let bad_scheme = "http://user:secret_tok@example.invalid/reg.toml?token=abc#frag";
        let err1 = transport
            .fetch_text(bad_scheme, MAX_MANIFEST_BYTES)
            .unwrap_err()
            .to_string();
        assert!(!err1.contains("secret_tok"), "Leaked password: {err1}");
        assert!(!err1.contains("token=abc"), "Leaked query: {err1}");

        let conn_fail = format!(
            "https://secret_tok@127.0.0.1:{}/reg.toml?token=abc#frag",
            addr.port()
        );
        let err2 = transport
            .fetch_text(&conn_fail, MAX_MANIFEST_BYTES)
            .unwrap_err()
            .to_string();
        assert!(!err2.contains("secret_tok"), "Leaked userinfo: {err2}");
        assert!(!err2.contains("token=abc"), "Leaked query: {err2}");
    }

    #[test]
    fn test_rejects_port_zero_and_empty_body() {
        let transport = HttpTransport::new();
        assert!(
            transport
                .fetch_text("http://127.0.0.1:0/reg.toml", MAX_MANIFEST_BYTES)
                .is_err()
        );

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 512];
                let _ = stream.read(&mut buf);
                let _ = stream.write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\nConnection: close\r\n\r\n   ",
                );
            }
        });
        let url = format!("http://{addr}/empty.toml");
        let res = transport.fetch_text(&url, MAX_ASSET_BYTES);
        let _ = server.join();
        assert!(res.is_err(), "Whitespace-only payload must fail: {res:?}");
    }

    #[test]
    fn test_case_insensitive_http_scheme_and_redirect_guard() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for idx in 0..2 {
                if let Ok((mut stream, _)) = listener.accept() {
                    let mut buf = [0u8; 512];
                    let _ = stream.read(&mut buf);
                    if idx == 0 {
                        let body = "schema_version = 1\n";
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = stream.write_all(resp.as_bytes());
                    } else {
                        let _ = stream.write_all(
                            b"HTTP/1.1 302 Found\r\nLocation: http://evil.example/reg.toml\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                    }
                }
            }
        });

        let transport = HttpTransport::new();
        let upper_url = format!("HTTP://127.0.0.1:{}/registry.toml", addr.port());
        let ok_body = transport
            .fetch_text(&upper_url, MAX_MANIFEST_BYTES)
            .unwrap();
        assert_eq!(ok_body, "schema_version = 1\n");

        let redir_url = format!("http://{addr}/redirect");
        let redir_res = transport.fetch_text(&redir_url, MAX_MANIFEST_BYTES);
        let _ = server.join();
        assert!(
            redir_res.is_err(),
            "Redirect to insecure http:// must be blocked: {redir_res:?}"
        );
    }
}
