//! Marker-enclosed import injection and legacy color import replacement.

use std::borrow::Cow;

use crate::error::{Result, TermonetError};

use super::{CommentStyle, ImportPosition};

fn strip_block_comments_on_line<'a>(line: &'a str, in_block_comment: &mut bool) -> Cow<'a, str> {
    // Fast-path: no active block comment and no opening delimiter on this line
    if !*in_block_comment && !line.contains("/*") {
        return Cow::Borrowed(line);
    }

    let mut active = String::with_capacity(line.len());
    let mut rest = line;
    while !rest.is_empty() {
        if *in_block_comment {
            if let Some(end_idx) = rest.find("*/") {
                *in_block_comment = false;
                rest = &rest[end_idx + 2..];
            } else {
                break;
            }
        } else if let Some(start_idx) = rest.find("/*") {
            active.push_str(&rest[..start_idx]);
            *in_block_comment = true;
            rest = &rest[start_idx + 2..];
        } else {
            active.push_str(rest);
            break;
        }
    }
    Cow::Owned(active)
}

/// Injects or updates an import line within the content string, returning `Cow::Borrowed(content)`
/// with zero full-file allocations when an identical Termonet marker block already exists.
///
/// # Errors
/// Returns `TermonetError::Template` if an opening Termonet marker exists without a matching closing marker.
pub fn inject_import_cow<'a>(
    content: &'a str,
    import_line: &str,
    position: ImportPosition,
    style: CommentStyle,
) -> Result<Cow<'a, str>> {
    let eol = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let begin_marker = style.begin_marker();
    let end_marker = style.end_marker();
    let block = format!("{begin_marker}{eol}{import_line}{eol}{end_marker}");

    // Case 1: Termonet block already exists -> short-circuit if identical, else replace in-place
    if let Some(begin_idx) = content.find(begin_marker) {
        let Some(end_rel_idx) = content[begin_idx..].find(end_marker) else {
            return Err(TermonetError::Template(format!(
                "Found opening marker '{begin_marker}' without matching closing marker '{end_marker}'"
            )));
        };
        let end_idx = begin_idx + end_rel_idx + end_marker.len();
        if content[begin_idx..end_idx] == block {
            return Ok(Cow::Borrowed(content));
        }
        let old_block_len = end_idx - begin_idx;
        let needed_cap = content.len() + block.len() - old_block_len;
        let mut result = String::with_capacity(needed_cap);
        result.push_str(&content[..begin_idx]);
        result.push_str(&block);
        result.push_str(&content[end_idx..]);
        return Ok(Cow::Owned(result));
    }

    // Case 2: Check for foreign / legacy color imports (e.g. pywal, old color includes)
    let starts_with_directive = |line: &str, kw: &str| -> bool {
        line.strip_prefix(kw).is_some_and(|rest| {
            rest.is_empty()
                || rest.starts_with(char::is_whitespace)
                || rest.starts_with('=')
                || rest.starts_with('(')
        })
    };

    let mut replaced = false;
    let mut in_block_comment = false;
    let mut result = String::with_capacity(content.len() + block.len() + 8);

    for line in content.lines() {
        let active = strip_block_comments_on_line(line, &mut in_block_comment);
        let active_trimmed = active.trim();
        let is_comment = active_trimmed.is_empty()
            || active_trimmed.starts_with('#')
            || active_trimmed.starts_with("//")
            || active_trimmed.starts_with("--");

        let is_legacy_color_import = if !is_comment && !in_block_comment {
            let lower = active_trimmed.to_ascii_lowercase();
            let has_color_target = lower.contains("termonet")
                || lower.contains("pywal")
                || lower.contains("/wal/")
                || lower.contains("\\wal\\")
                || lower.contains("colors-")
                || lower.contains("colors.")
                || lower.contains("\"colors\"")
                || lower.contains("'colors'");

            has_color_target
                && (starts_with_directive(&lower, "include")
                    || starts_with_directive(&lower, "@import")
                    || starts_with_directive(&lower, "@theme")
                    || starts_with_directive(&lower, "source")
                    || (starts_with_directive(&lower, "local") && lower.contains("require"))
                    || lower.contains("require(")
                    || lower.contains("require \"")
                    || lower.contains("require '"))
        } else {
            false
        };

        if !replaced && is_legacy_color_import {
            result.push_str(&block);
            result.push_str(eol);
            replaced = true;
        } else {
            result.push_str(line);
            result.push_str(eol);
        }
    }

    if replaced {
        if !content.ends_with('\n') && result.ends_with(eol) {
            result.truncate(result.len() - eol.len());
        }
        return Ok(Cow::Owned(result));
    }

    // Case 3: Fresh insertion at Top or Bottom
    let out = match position {
        ImportPosition::Top => {
            if content.starts_with("#!") {
                // Keep shebang at line 0 if present
                if let Some(first_nl) = content.find('\n') {
                    let shebang = &content[..=first_nl];
                    let rest = &content[first_nl + 1..];
                    return Ok(Cow::Owned(format!("{shebang}{block}{eol}{rest}")));
                }
                return Ok(Cow::Owned(format!("{content}{eol}{block}{eol}")));
            }
            if content.is_empty() {
                format!("{block}{eol}")
            } else {
                format!("{block}{eol}{content}")
            }
        }
        ImportPosition::Bottom => {
            if content.is_empty() {
                format!("{block}{eol}")
            } else if content.ends_with('\n') {
                format!("{content}{block}{eol}")
            } else {
                format!("{content}{eol}{block}{eol}")
            }
        }
    };
    Ok(Cow::Owned(out))
}

/// Injects or updates an import line within the content string, enclosed in Termonet marker comments.
///
/// If a Termonet block already exists, it is updated in-place.
/// If an existing legacy/pywal color import line exists, it is replaced with the Termonet block.
/// Otherwise, the block is prepended or appended according to `position`.
///
/// # Errors
/// Returns `TermonetError::Template` if an opening Termonet marker exists without a matching closing marker.
pub fn inject_import(
    content: &str,
    import_line: &str,
    position: ImportPosition,
    style: CommentStyle,
) -> Result<String> {
    inject_import_cow(content, import_line, position, style).map(Cow::into_owned)
}
