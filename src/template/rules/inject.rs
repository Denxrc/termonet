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

/// Replaces an existing marker-delimited block in place, returning `Ok(Some(Cow::Borrowed(content)))`
/// when identical or `Ok(None)` when the opening marker is absent.
pub(super) fn replace_marker_block_in_place<'a>(
    content: &'a str,
    begin_marker: &str,
    end_marker: &str,
    block: &str,
) -> Result<Option<Cow<'a, str>>> {
    let Some(begin_idx) = content.find(begin_marker) else {
        return Ok(None);
    };
    let Some(end_rel_idx) = content[begin_idx..].find(end_marker) else {
        return Err(TermonetError::Template(crate::i18n::render_tpl(
            crate::i18n::current().err.template.unclosed_marker,
            &[("{begin}", begin_marker), ("{end}", end_marker)],
        )));
    };
    let end_idx = begin_idx + end_rel_idx + end_marker.len();
    if content[begin_idx..end_idx] == *block {
        return Ok(Some(Cow::Borrowed(content)));
    }
    let old_block_len = end_idx - begin_idx;
    let mut result = String::with_capacity(content.len() + block.len() - old_block_len);
    result.push_str(&content[..begin_idx]);
    result.push_str(block);
    result.push_str(&content[end_idx..]);
    Ok(Some(Cow::Owned(result)))
}

/// Inserts a fresh marker block at `Top` (preserving a leading `#!` shebang) or `Bottom`.
pub(super) fn insert_block_at_position(
    content: &str,
    block: &str,
    eol: &str,
    position: ImportPosition,
) -> String {
    match position {
        ImportPosition::Top => {
            if content.starts_with("#!") {
                if let Some(first_nl) = content.find('\n') {
                    let shebang = &content[..=first_nl];
                    let rest = &content[first_nl + 1..];
                    return format!("{shebang}{block}{eol}{rest}");
                }
                return format!("{content}{eol}{block}{eol}");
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
    }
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
    if let Some(updated) = replace_marker_block_in_place(content, begin_marker, end_marker, &block)?
    {
        return Ok(updated);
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
    Ok(Cow::Owned(insert_block_at_position(
        content, &block, eol, position,
    )))
}
