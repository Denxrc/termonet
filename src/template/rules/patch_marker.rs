//! Comment-delimited multi-line marker block patcher.

use std::borrow::Cow;
use std::path::Path;

use crate::error::{Result, TermonetError};
use crate::template::engine::TemplateEngine;

use super::inject::{insert_block_at_position, replace_marker_block_in_place};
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

    if let Some(updated) =
        replace_marker_block_in_place(content, &begin_marker, &end_marker, &block)?
    {
        return Ok(updated);
    }

    Ok(Cow::Owned(insert_block_at_position(
        content, &block, eol, position,
    )))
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
            let scope = format!("marker_block ({})", dest.display());
            return Err(TermonetError::Config(crate::i18n::render_tpl(
                crate::i18n::current().err.template.rule_need_tpl_or_content,
                &[("{rule}", rule_id), ("{scope}", &scope)],
            )));
        }
    };

    let style = patch
        .comment_style
        .unwrap_or_else(|| CommentStyle::from_path(dest));
    let marker_id = patch.marker_id.as_deref().unwrap_or("termonet colors");
    inject_marker_block_cow(original, &rendered, patch.position, style, marker_id)
}
