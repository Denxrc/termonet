//! Unified path sanitization, percent-decoding, and filesystem validation.

use crate::config::paths::AppPaths;
pub use crate::core::image::{SUPPORTED_RASTER_EXTENSIONS, SUPPORTED_VIDEO_EXTENSIONS};
use std::path::{Path, PathBuf};

/// Supported playlist extensions whose active item may be inspected via `/proc/<pid>/fd`.
pub const SUPPORTED_PLAYLIST_EXTENSIONS: &[&str] = &["m3u", "m3u8", "pls", "xspf", "asx", "txt"];

fn has_extension_in(path: &Path, allowed: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| allowed.iter().any(|cand| ext.eq_ignore_ascii_case(cand)))
}

/// Returns `true` if `path` has a supported raster or video wallpaper extension.
#[must_use]
pub fn is_supported_wallpaper_extension(path: &Path) -> bool {
    has_extension_in(path, SUPPORTED_RASTER_EXTENSIONS)
        || has_extension_in(path, SUPPORTED_VIDEO_EXTENSIONS)
}

/// Returns `true` if `path` has a recognized playlist extension.
#[must_use]
pub fn is_playlist_extension(path: &Path) -> bool {
    has_extension_in(path, SUPPORTED_PLAYLIST_EXTENSIONS)
}

/// Decodes percent-encoded URI bytes (`%20` -> `0x20`) without UTF-8 lossy replacement.
#[must_use]
pub fn percent_decode_bytes(input: &str) -> Vec<u8> {
    if !input.contains('%') {
        return input.as_bytes().to_vec();
    }

    let bytes = input.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(v1), Some(v2)) = (hex_digit(bytes[i + 1]), hex_digit(bytes[i + 2]))
        {
            decoded.push((v1 << 4) | v2);
            i += 3;
            continue;
        }
        decoded.push(bytes[i]);
        i += 1;
    }
    decoded
}

/// Helper function to decode percent-encoded URI strings (e.g. `%20` -> ` `).
#[must_use]
pub fn percent_decode(input: &str) -> String {
    String::from_utf8_lossy(&percent_decode_bytes(input)).into_owned()
}

fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Expands environment variables like `$HOME` or `${HOME}` (on token boundaries) and user tilde `~`.
#[must_use]
pub fn expand_env_and_tilde(input: &str) -> PathBuf {
    let mut res = input.to_string();
    if (res.contains("${HOME}") || res.contains("$HOME"))
        && let Some(home) = AppPaths::home_dir()
    {
        let home_str = home.to_string_lossy();
        if res.contains("${HOME}") {
            res = res.replace("${HOME}", &home_str);
        }
        if res.contains("$HOME") {
            let mut out = String::with_capacity(res.len());
            let mut rest = res.as_str();
            while let Some(idx) = rest.find("$HOME") {
                out.push_str(&rest[..idx]);
                let after = &rest[idx + "$HOME".len()..];
                let next_is_ident = after
                    .chars()
                    .next()
                    .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
                if next_is_ident {
                    out.push_str("$HOME");
                } else {
                    out.push_str(&home_str);
                }
                rest = after;
            }
            out.push_str(rest);
            res = out;
        }
    }
    AppPaths::expand_tilde(&res)
}

/// Sanitizes an input string to extract a candidate wallpaper file path without performing disk I/O.
///
/// Steps:
/// 1. Strips leading and trailing whitespace and quotes (`'`, `"`).
/// 2. Rejects solid color indicators (`color:`, `#`, `0x`, `rgb:`).
/// 3. Safely strips `file://` scheme prefix.
/// 4. Strips trailing geometry or filter tags like `(scale: 1.0)`.
/// 5. Applies URL percent-decoding (`%20` -> space, UTF-8 sequences).
/// 6. Expands `~` and environment variables (`$HOME`), and resolves relative paths against `base_dir` if given.
#[must_use]
pub fn sanitize_wallpaper_path_with_base(raw: &str, base_dir: Option<&Path>) -> Option<PathBuf> {
    let mut trimmed = raw.trim().trim_matches(|c| c == '\'' || c == '"');
    if trimmed.is_empty() {
        return None;
    }

    // Reject solid color definitions or keywords
    if trimmed
        .get(..6)
        .is_some_and(|p| p.eq_ignore_ascii_case("color:"))
        || trimmed.starts_with('#')
        || trimmed
            .get(..2)
            .is_some_and(|p| p.eq_ignore_ascii_case("0x"))
        || trimmed
            .get(..4)
            .is_some_and(|p| p.eq_ignore_ascii_case("rgb:"))
        || trimmed.eq_ignore_ascii_case("none")
    {
        return None;
    }

    // Safely remove `file://localhost` or `file://` prefix
    if trimmed.starts_with("file://localhost/") {
        // Keep the leading `/` of the local path
        trimmed = &trimmed["file://localhost".len()..];
    } else if let Some(without_file) = trimmed.strip_prefix("file://") {
        if without_file.trim_matches('/').is_empty() {
            return None;
        }
        trimmed = without_file;
    }

    // Strip trailing tags like (scale: 1.0) only if the string ends with a tag in parentheses
    if trimmed.ends_with(')')
        && let Some((before_paren, tag)) = trimmed.rsplit_once('(')
    {
        let tag_inner = tag.trim_end_matches(')').trim();
        if tag_inner.starts_with("scale:")
            || tag_inner.starts_with("fit:")
            || tag_inner.starts_with("mode:")
            || tag_inner.contains(':')
        {
            let before_trimmed = before_paren.trim();
            if !before_trimmed.is_empty() {
                trimmed = before_trimmed;
            }
        }
    }

    // Percent-decode while preserving raw non-UTF-8 Unix bytes
    let decoded_bytes = percent_decode_bytes(trimmed);
    if decoded_bytes.contains(&0) {
        return None;
    }
    let Ok(decoded) = std::str::from_utf8(&decoded_bytes) else {
        #[cfg(unix)]
        {
            use std::ffi::OsString;
            use std::os::unix::ffi::OsStringExt;

            let mut slice = decoded_bytes.as_slice();
            while let Some((&b, rest)) = slice.split_first() {
                if b.is_ascii_whitespace() || b == b'\'' || b == b'"' {
                    slice = rest;
                } else {
                    break;
                }
            }
            while let Some((&b, rest)) = slice.split_last() {
                if b.is_ascii_whitespace() || b == b'\'' || b == b'"' {
                    slice = rest;
                } else {
                    break;
                }
            }
            if slice.is_empty() {
                return None;
            }
            if let Some(rel) = slice.strip_prefix(b"~/")
                && let Some(home) = AppPaths::home_dir()
            {
                let rel_trimmed = {
                    let mut r = rel;
                    while let Some(next) = r.strip_prefix(b"/") {
                        r = next;
                    }
                    r
                };
                let mut buf = home.into_os_string().into_vec();
                if !rel_trimmed.is_empty() {
                    if !buf.ends_with(b"/") {
                        buf.push(b'/');
                    }
                    buf.extend_from_slice(rel_trimmed);
                }
                return Some(AppPaths::normalize_lexical(&PathBuf::from(
                    OsString::from_vec(buf),
                )));
            }
            let raw_path = PathBuf::from(OsString::from_vec(slice.to_vec()));
            let resolved = if raw_path.is_relative()
                && let Some(base) = base_dir
            {
                base.join(raw_path)
            } else {
                raw_path
            };
            return Some(AppPaths::normalize_lexical(&resolved));
        }
        #[cfg(not(unix))]
        {
            let lossy = String::from_utf8_lossy(&decoded_bytes);
            let clean = lossy.trim().trim_matches(|c| c == '\'' || c == '"');
            if clean.is_empty() {
                return None;
            }
            let expanded = expand_env_and_tilde(clean);
            let joined = if expanded.is_relative()
                && let Some(base) = base_dir
            {
                base.join(expanded)
            } else {
                expanded
            };
            return Some(AppPaths::normalize_lexical(&joined));
        }
    };

    let mut clean = decoded.trim().trim_matches(|c| c == '\'' || c == '"');

    // If candidate contains crop / scaling flags (e.g. `crop:center Lanczos3 /path/to/wall.png`)
    if !clean.starts_with('/')
        && !clean.starts_with('~')
        && !clean.starts_with("$HOME")
        && !clean.starts_with("${HOME}")
        && !clean.starts_with("./")
        && !clean.starts_with("../")
    {
        let path_start_idx = [
            clean.find("~/"),
            clean.find(" /").map(|i| i + 1),
            clean.find("'/").map(|i| i + 1),
            clean.find("\"/").map(|i| i + 1),
            clean.find(":/").map(|i| i + 1),
            clean.find(": /").map(|i| i + 2),
            clean.find("$HOME"),
            clean.find("${HOME}"),
        ]
        .into_iter()
        .flatten()
        .min();
        if let Some(idx) = path_start_idx {
            clean = clean[idx..].trim_matches(|c| c == '\'' || c == '"' || c == ' ');
        }
    }

    if clean.is_empty() {
        return None;
    }

    let expanded = expand_env_and_tilde(clean);
    if let Some(base) = base_dir {
        let resolved = if expanded.is_relative() {
            base.join(expanded)
        } else {
            expanded
        };
        Some(AppPaths::normalize_lexical(&resolved))
    } else {
        Some(expanded)
    }
}

/// Sanitizes an input string to extract a candidate wallpaper file path without resolving relative paths.
#[must_use]
pub fn sanitize_wallpaper_path(raw: &str) -> Option<PathBuf> {
    sanitize_wallpaper_path_with_base(raw, None)
}

/// Tokenizes a shell command line respecting single quotes, double quotes, and backslash escapes.
#[cfg(any(feature = "wayland", feature = "x11"))]
#[must_use]
pub(crate) fn tokenize_shell_words(raw: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    let mut escape = false;

    for ch in raw.chars() {
        if escape {
            current.push(ch);
            in_token = true;
            escape = false;
            continue;
        }
        match quote {
            Some('\'') => {
                if ch == '\'' {
                    quote = None;
                } else {
                    current.push(ch);
                }
                in_token = true;
            }
            Some('"') => {
                if ch == '"' {
                    quote = None;
                } else if ch == '\\' {
                    escape = true;
                } else {
                    current.push(ch);
                }
                in_token = true;
            }
            None => {
                if ch.is_whitespace() {
                    if in_token {
                        tokens.push(std::mem::take(&mut current));
                        in_token = false;
                    }
                } else if ch == '\\' {
                    escape = true;
                    in_token = true;
                } else if ch == '\'' || ch == '"' {
                    quote = Some(ch);
                    in_token = true;
                } else {
                    current.push(ch);
                    in_token = true;
                }
            }
            _ => {}
        }
    }
    if escape {
        current.push('\\');
    }
    if in_token {
        tokens.push(current);
    }
    tokens
}

/// Validates whether a given path physically exists on disk and is a regular file.
#[must_use]
pub fn validate_wallpaper_path(path: &Path) -> bool {
    path.is_file()
}

/// Executes full sanitization and filesystem validation pipeline.
#[must_use]
pub fn clean_wallpaper_path(raw: &str) -> Option<PathBuf> {
    sanitize_wallpaper_path(raw).filter(|p| validate_wallpaper_path(p))
}

#[cfg(test)]
#[path = "path_test.rs"]
mod tests;
