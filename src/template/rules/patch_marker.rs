//! Comment-delimited multi-line marker block patcher.

use std::borrow::Cow;
#[cfg(test)]
use std::fs;
#[cfg(test)]
use std::io::ErrorKind;
use std::path::Path;

use crate::error::{Result, TermonetError};
#[cfg(test)]
use crate::template::backup::{ensure_master_backup, safe_write};
use crate::template::engine::TemplateEngine;

use super::loader::load_named_template_content_with_canon;
use super::{CommentStyle, ImportPosition, RulePatch};

fn normalize_body_line_endings<'a>(body: &'a str, eol: &str) -> Cow<'a, str> {
    let trimmed = body.trim_end_matches(['\r', '\n']);
    if !trimmed.contains('\r') && (eol == "\n" || !trimmed.contains('\n')) {
        return Cow::Borrowed(trimmed);
    }

    let lf_normalized = if trimmed.contains('\r') {
        Cow::Owned(trimmed.replace("\r\n", "\n").replace('\r', "\n"))
    } else {
        Cow::Borrowed(trimmed)
    };

    if eol == "\r\n" {
        Cow::Owned(lf_normalized.replace('\n', "\r\n"))
    } else {
        lf_normalized
    }
}

/// Injects or updates a multi-line body wrapped in custom Termonet comment markers.
///
/// Unlike `inject_import_cow`, this function never runs legacy Pywal single-line
/// replacement heuristics and returns `Cow::Borrowed(content)` when identical.
///
/// # Errors
/// Returns `TermonetError::Template` if an opening marker exists without a matching closing marker.
pub(super) fn inject_marker_block_cow<'a>(
    content: &'a str,
    body: &str,
    position: ImportPosition,
    style: CommentStyle,
    marker_id: &str,
) -> Result<Cow<'a, str>> {
    let eol = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let begin_marker = style.begin_marker_for(marker_id);
    let end_marker = style.end_marker_for(marker_id);
    let normalized_body = normalize_body_line_endings(body, eol);
    let block = format!("{begin_marker}{eol}{normalized_body}{eol}{end_marker}");

    if let Some(begin_idx) = content.find(&begin_marker) {
        let Some(end_rel_idx) = content[begin_idx..].find(&end_marker) else {
            return Err(TermonetError::Template(format!(
                "Found opening marker '{begin_marker}' without matching closing marker '{end_marker}'"
            )));
        };
        let end_idx = begin_idx + end_rel_idx + end_marker.len();
        if content[begin_idx..end_idx] == block {
            return Ok(Cow::Borrowed(content));
        }

        let mut result = String::with_capacity(content.len() + block.len() - (end_idx - begin_idx));
        result.push_str(&content[..begin_idx]);
        result.push_str(&block);
        result.push_str(&content[end_idx..]);
        return Ok(Cow::Owned(result));
    }

    let out = match position {
        ImportPosition::Top => {
            if content.starts_with("#!") {
                // Keep shebang at line 0 when inserting at the top of scripts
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

/// Renders and applies a `marker_block` `[[patches]]` entry to `original` in memory.
#[allow(clippy::too_many_arguments)]
pub(super) fn render_and_patch_marker_block<'a>(
    original: &'a str,
    rule_id: &str,
    patch: &RulePatch,
    dest: &Path,
    engine: &TemplateEngine,
    ctx: &minijinja::Value,
    templates_dir: Option<&Path>,
    canon_tpl_dir: Option<&Path>,
) -> Result<Cow<'a, str>> {
    let rendered = match (&patch.template, &patch.content) {
        (Some(tpl_name), None) => {
            let tpl_src = load_named_template_content_with_canon(
                rule_id,
                tpl_name,
                templates_dir,
                canon_tpl_dir,
            )?;
            engine.render_string_with_context(&tpl_src, ctx)?
        }
        (None, Some(inline)) => engine.render_string_with_context(inline, ctx)?,
        _ => {
            return Err(TermonetError::Config(format!(
                "Rule '{rule_id}' marker_block patch for {} must specify either 'template' or 'content'",
                dest.display()
            )));
        }
    };

    let style = patch
        .comment_style
        .unwrap_or_else(|| CommentStyle::from_path(dest));
    let marker_id = patch.marker_id.as_deref().unwrap_or("termonet colors");
    inject_marker_block_cow(original, &rendered, patch.position, style, marker_id)
}

/// Renders and applies a `marker_block` `[[patches]]` entry to `dest`.
///
/// Creates an immutable `.original` master backup prior to the first mutation when
/// `create_backups` is `true`, and skips writing when the resulting file is byte-identical.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_marker_block_patch(
    rule_id: &str,
    patch: &RulePatch,
    dest: &Path,
    engine: &TemplateEngine,
    ctx: &minijinja::Value,
    templates_dir: Option<&Path>,
    canon_tpl_dir: Option<&Path>,
    create_backups: bool,
) -> Result<()> {
    let (existed, original) = match fs::symlink_metadata(dest) {
        Ok(meta) => {
            if meta.is_dir() || fs::metadata(dest).is_ok_and(|m| m.is_dir()) {
                return Err(TermonetError::Config(format!(
                    "Cannot patch marker block: destination {} is a directory",
                    dest.display()
                )));
            }
            (true, fs::read_to_string(dest)?)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {
            if !patch.create_if_missing {
                return Ok(());
            }
            (false, String::new())
        }
        Err(e) => return Err(e.into()),
    };

    let updated = render_and_patch_marker_block(
        &original,
        rule_id,
        patch,
        dest,
        engine,
        ctx,
        templates_dir,
        canon_tpl_dir,
    )?;

    if !(existed && matches!(updated, Cow::Borrowed(_))) {
        if existed {
            ensure_master_backup(dest, create_backups)?;
        }
        safe_write(dest, &updated, create_backups)?;
    }

    Ok(())
}
