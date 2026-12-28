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
        let _ = rustls_rustcrypto::provider().install_default();

        let https_agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(5)))
            .timeout_recv_response(Some(Duration::from_secs(10)))
            .timeout_global(Some(Duration::from_secs(30)))
            .https_only(true)
            .max_redirects(0)
            .user_agent(concat!("termonet/", env!("CARGO_PKG_VERSION")))
            .build();

        let local_agent = ureq::Agent::config_builder()
            .timeout_connect(Some(Duration::from_secs(5)))
            .timeout_recv_response(Some(Duration::from_secs(10)))
            .timeout_global(Some(Duration::from_secs(30)))
            .proxy(None)
            .max_redirects(0)
            .user_agent(concat!("termonet/", env!("CARGO_PKG_VERSION")))
            .build();

        Self {
            https_agent: https_agent.into(),
            local_agent: local_agent.into(),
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
        return Err(TermonetError::Registry(crate::i18n::render_tpl(
            crate::i18n::current().err.registry.redirect_missing_target,
            &[("{url}", &sanitize_url_for_error(current_url))],
        )));
    }
    if loc.contains("://") {
        return Ok(loc.to_string());
    }
    if loc.starts_with("//") {
        let scheme_end = current_url.find("://").ok_or_else(|| {
            TermonetError::Registry(
                crate::i18n::current()
                    .err
                    .registry
                    .redirect_invalid_proto_rel_base
                    .to_string(),
            )
        })?;
        return Ok(format!("{}:{loc}", &current_url[..scheme_end]));
    }
    let scheme_end = current_url.find("://").ok_or_else(|| {
        TermonetError::Registry(
            crate::i18n::current()
                .err
                .registry
                .redirect_invalid_rel_base
                .to_string(),
        )
    })?;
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
                    return Err(TermonetError::Registry(crate::i18n::render_tpl(
                        crate::i18n::current().err.registry.https_only,
                        &[("{url}", &safe_url)],
                    )));
                };

                let resp = agent.get(&current_url).call().map_err(|err| match err {
                    ureq::Error::StatusCode(code) => {
                        TermonetError::Registry(crate::i18n::render_tpl(
                            crate::i18n::current().err.registry.http_status,
                            &[("{code}", &code.to_string()), ("{url}", &safe_url)],
                        ))
                    }
                    other => TermonetError::Registry(crate::i18n::render_tpl(
                        crate::i18n::current().err.registry.http_transport,
                        &[("{err}", &other.to_string()), ("{url}", &safe_url)],
                    )),
                })?;

                if resp.status().is_redirection() {
                    if hop == MAX_REDIRECTS {
                        return Err(TermonetError::Registry(crate::i18n::render_tpl(
                            crate::i18n::current().err.registry.too_many_redirects,
                            &[("{url}", &safe_url)],
                        )));
                    }
                    let location = resp
                        .headers()
                        .get("location")
                        .and_then(|v| v.to_str().ok())
                        .ok_or_else(|| {
                            TermonetError::Registry(crate::i18n::render_tpl(
                                crate::i18n::current().err.registry.redirect_missing_header,
                                &[
                                    ("{status}", &resp.status().to_string()),
                                    ("{url}", &safe_url),
                                ],
                            ))
                        })?;
                    let next_url = resolve_redirect_url(&current_url, location)?;
                    if started_https && !is_https_url(&next_url) {
                        return Err(TermonetError::Registry(crate::i18n::render_tpl(
                            crate::i18n::current().err.registry.insecure_redirect,
                            &[("{url}", &sanitize_url_for_error(&next_url))],
                        )));
                    }
                    current_url = next_url;
                    continue;
                }

                final_resp = Some(resp);
                break;
            }
            final_resp.ok_or_else(|| {
                TermonetError::Registry(crate::i18n::render_tpl(
                    crate::i18n::current().err.registry.too_many_redirects,
                    &[("{url}", &sanitize_url_for_error(&current_url))],
                ))
            })?
        };

        let safe_url = sanitize_url_for_error(&current_url);
        let declared_len: Option<usize> = resp
            .headers()
            .get("content-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|len_str| len_str.trim().parse::<usize>().ok());
        if let Some(len) = declared_len
            && len > max_bytes
        {
            return Err(TermonetError::Registry(crate::i18n::render_tpl(
                crate::i18n::current()
                    .err
                    .registry
                    .response_declared_too_large,
                &[
                    ("{url}", &safe_url),
                    ("{len}", &len.to_string()),
                    ("{max}", &max_bytes.to_string()),
                ],
            )));
        }

        let mut buf = Vec::with_capacity(declared_len.unwrap_or(0).min(max_bytes));
        let limit = (max_bytes as u64).saturating_add(1);
        resp.into_body()
            .into_reader()
            .take(limit)
            .read_to_end(&mut buf)
            .map_err(|err| {
                TermonetError::Registry(crate::i18n::render_tpl(
                    crate::i18n::current().err.registry.response_read_failed,
                    &[("{url}", &safe_url), ("{err}", &err.to_string())],
                ))
            })?;
        if buf.len() > max_bytes {
            return Err(TermonetError::Registry(crate::i18n::render_tpl(
                crate::i18n::current().err.registry.response_too_large,
                &[("{url}", &safe_url), ("{max}", &max_bytes.to_string())],
            )));
        }

        let text = String::from_utf8(buf).map_err(|err| {
            TermonetError::Registry(crate::i18n::render_tpl(
                crate::i18n::current().err.registry.response_invalid_utf8,
                &[("{url}", &safe_url), ("{err}", &err.to_string())],
            ))
        })?;
        if text.trim().is_empty() {
            return Err(TermonetError::Registry(crate::i18n::render_tpl(
                crate::i18n::current().err.registry.response_empty,
                &[("{url}", &safe_url)],
            )));
        }
        Ok(text)
    }
}

#[cfg(test)]
#[path = "client_test.rs"]
mod tests;
