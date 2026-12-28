//! Comment-preserving JSON / JSONC configuration patcher.

use std::borrow::Cow;
use std::collections::HashSet;

use crate::error::{Result, TermonetError};
use crate::template::engine::TemplateEngine;

use super::RulePatch;

#[derive(Debug, Clone)]
struct TextEdit {
    start: usize,
    end: usize,
    replacement: String,
}

#[derive(Debug, Clone)]
struct ObjectMember {
    key: String,
    key_start: usize,
    value_span: (usize, usize),
}

#[derive(Debug, Clone)]
struct ObjectScan {
    members: Vec<ObjectMember>,
    has_trailing_comma: bool,
    last_comma_pos: Option<usize>,
    last_member_end: Option<usize>,
}

fn scan_string_end(bytes: &[u8], start: usize) -> Result<usize> {
    let mut j = start + 1;
    while j < bytes.len() {
        if bytes[j] == b'\\' {
            j += 1;
            if j < bytes.len() {
                j += 1;
            }
        } else if bytes[j] == b'"' {
            return Ok(j + 1);
        } else {
            j += 1;
        }
    }
    Err(TermonetError::Config(
        crate::i18n::current()
            .err
            .template
            .json_unterminated_string
            .to_string(),
    ))
}

fn scan_block_comment_end(bytes: &[u8], start: usize, limit: usize) -> Result<usize> {
    let mut pos = start + 2;
    while pos + 1 < limit {
        if bytes[pos] == b'*' && bytes[pos + 1] == b'/' {
            return Ok(pos + 2);
        }
        pos += 1;
    }
    Err(TermonetError::Config(
        crate::i18n::current()
            .err
            .template
            .json_unterminated_comment
            .to_string(),
    ))
}

fn skip_ws_and_comments(bytes: &[u8], mut pos: usize, limit: usize) -> Result<usize> {
    while pos < limit {
        if matches!(bytes[pos], b' ' | b'\t' | b'\r' | b'\n') {
            pos += 1;
        } else if pos + 1 < limit && bytes[pos] == b'/' && bytes[pos + 1] == b'/' {
            pos += 2;
            while pos < limit && bytes[pos] != b'\n' {
                pos += 1;
            }
        } else if pos + 1 < limit && bytes[pos] == b'/' && bytes[pos + 1] == b'*' {
            pos = scan_block_comment_end(bytes, pos, limit)?;
        } else {
            break;
        }
    }
    Ok(pos)
}

/// Strips JSONC comments (`// ...`, `/* ... */`) and trailing commas into strict JSON.
///
/// Preserves string literals and escape sequences verbatim, and fails with
/// `TermonetError::Config` on unterminated block comments or strings.
pub(super) fn strip_jsonc_to_json(input: &str) -> Result<String> {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut copy_start = 0;
    let mut i = 0;

    while i < bytes.len() {
        match bytes[i] {
            b'"' => {
                i = scan_string_end(bytes, i)?;
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => {
                out.push_str(&input[copy_start..i]);
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                copy_start = i;
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'*' => {
                out.push_str(&input[copy_start..i]);
                i = scan_block_comment_end(bytes, i, bytes.len())?;
                out.push(' ');
                copy_start = i;
            }
            b',' => {
                // Only elide commas that actually follow a value, so malformed inputs like `[,]`
                // or `[1,,]` remain invalid for serde_json instead of collapsing to empty.
                let prev_non_ws = input[copy_start..i]
                    .trim_end()
                    .bytes()
                    .next_back()
                    .or_else(|| out.trim_end().bytes().next_back());
                let preceded_by_value =
                    !matches!(prev_non_ws, None | Some(b'{' | b'[' | b',' | b':'));
                if preceded_by_value {
                    let next_token = skip_ws_and_comments(bytes, i + 1, bytes.len())?;
                    if next_token < bytes.len() && matches!(bytes[next_token], b'}' | b']') {
                        out.push_str(&input[copy_start..i]);
                        i += 1;
                        copy_start = i;
                        continue;
                    }
                }
                i += 1;
            }
            _ => {
                i += 1;
            }
        }
    }

    out.push_str(&input[copy_start..]);
    Ok(out)
}

/// Recursively converts a `toml::Value` into `serde_json::Value`, rendering all string leaves
/// and nested table keys through the MiniJinja template engine.
pub(super) fn render_toml_value_to_json(
    val: &toml::Value,
    engine: &TemplateEngine,
    ctx: &minijinja::Value,
) -> Result<serde_json::Value> {
    match val {
        toml::Value::String(s) => {
            let rendered = engine.render_string_with_context(s, ctx)?;
            Ok(serde_json::Value::String(rendered))
        }
        toml::Value::Integer(i) => Ok(serde_json::Value::Number(serde_json::Number::from(*i))),
        toml::Value::Float(f) => {
            if !f.is_finite() {
                return Err(TermonetError::Config(crate::i18n::render_tpl(
                    crate::i18n::current().err.template.json_non_finite_float,
                    &[("{val}", &f.to_string())],
                )));
            }
            let num = serde_json::Number::from_f64(*f).ok_or_else(|| {
                TermonetError::Config(crate::i18n::render_tpl(
                    crate::i18n::current()
                        .err
                        .template
                        .json_unrepresentable_float,
                    &[("{val}", &f.to_string())],
                ))
            })?;
            Ok(serde_json::Value::Number(num))
        }
        toml::Value::Boolean(b) => Ok(serde_json::Value::Bool(*b)),
        toml::Value::Datetime(dt) => Ok(serde_json::Value::String(dt.to_string())),
        toml::Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(render_toml_value_to_json(item, engine, ctx)?);
            }
            Ok(serde_json::Value::Array(out))
        }
        toml::Value::Table(table) => {
            let mut map = serde_json::Map::new();
            for (k, v) in table {
                let rendered_key = engine.render_string_with_context(k, ctx)?;
                map.insert(rendered_key, render_toml_value_to_json(v, engine, ctx)?);
            }
            Ok(serde_json::Value::Object(map))
        }
    }
}

fn scan_compound_end(bytes: &[u8], start: usize, limit: usize) -> Result<usize> {
    let mut depth = 0usize;
    let mut pos = start;

    while pos < limit {
        match bytes[pos] {
            b'"' => {
                pos = scan_string_end(bytes, pos)?;
            }
            b'/' if pos + 1 < limit && bytes[pos + 1] == b'/' => {
                pos += 2;
                while pos < limit && bytes[pos] != b'\n' {
                    pos += 1;
                }
            }
            b'/' if pos + 1 < limit && bytes[pos + 1] == b'*' => {
                pos = scan_block_comment_end(bytes, pos, limit)?;
            }
            b'{' | b'[' => {
                depth += 1;
                pos += 1;
            }
            b'}' | b']' => {
                if depth == 0 {
                    return Err(TermonetError::Config(
                        crate::i18n::current()
                            .err
                            .template
                            .json_unexpected_closing
                            .to_string(),
                    ));
                }
                depth -= 1;
                pos += 1;
                if depth == 0 {
                    return Ok(pos);
                }
            }
            _ => {
                pos += 1;
            }
        }
    }

    Err(TermonetError::Config(
        crate::i18n::current()
            .err
            .template
            .json_unterminated_container
            .to_string(),
    ))
}

fn scan_value_end(bytes: &[u8], start: usize, limit: usize) -> Result<usize> {
    if start >= limit {
        return Err(TermonetError::Config(
            crate::i18n::current()
                .err
                .template
                .json_unexpected_eof
                .to_string(),
        ));
    }
    if bytes[start] == b'"' {
        return scan_string_end(bytes, start);
    }
    if matches!(bytes[start], b'{' | b'[') {
        return scan_compound_end(bytes, start, limit);
    }

    let mut pos = start;
    while pos < limit {
        if matches!(
            bytes[pos],
            b' ' | b'\t' | b'\r' | b'\n' | b',' | b'}' | b']'
        ) {
            break;
        }
        if pos + 1 < limit && bytes[pos] == b'/' && matches!(bytes[pos + 1], b'/' | b'*') {
            break;
        }
        pos += 1;
    }
    Ok(pos)
}

fn scan_object_members(src: &str, obj_start: usize, obj_end: usize) -> Result<ObjectScan> {
    let bytes = src.as_bytes();
    let mut members = Vec::new();
    let mut has_trailing_comma = false;
    let mut last_comma_pos = None;
    let mut last_member_end = None;

    let mut pos = skip_ws_and_comments(bytes, obj_start + 1, obj_end)?;
    while pos < obj_end {
        if bytes[pos] != b'"' {
            return Err(TermonetError::Config(
                crate::i18n::current()
                    .err
                    .template
                    .json_expected_key
                    .to_string(),
            ));
        }
        let key_start = pos;
        let key_end = scan_string_end(bytes, key_start)?;
        let key: String = serde_json::from_str(&src[key_start..key_end]).map_err(|e| {
            TermonetError::Config(crate::i18n::render_tpl(
                crate::i18n::current().err.template.json_invalid_key_literal,
                &[("{err}", &e.to_string())],
            ))
        })?;

        pos = skip_ws_and_comments(bytes, key_end, obj_end)?;
        if pos >= obj_end || bytes[pos] != b':' {
            return Err(TermonetError::Config(crate::i18n::render_tpl(
                crate::i18n::current().err.template.json_expected_colon,
                &[("{key}", &key)],
            )));
        }

        pos = skip_ws_and_comments(bytes, pos + 1, obj_end)?;
        let val_start = pos;
        let val_end = scan_value_end(bytes, val_start, obj_end)?;

        members.push(ObjectMember {
            key,
            key_start,
            value_span: (val_start, val_end),
        });
        last_member_end = Some(val_end);

        pos = skip_ws_and_comments(bytes, val_end, obj_end)?;
        if pos < obj_end && bytes[pos] == b',' {
            let comma_pos = pos;
            pos = skip_ws_and_comments(bytes, pos + 1, obj_end)?;
            if pos == obj_end {
                has_trailing_comma = true;
                last_comma_pos = Some(comma_pos);
                break;
            }
            has_trailing_comma = false;
            last_comma_pos = None;
        } else if pos == obj_end {
            has_trailing_comma = false;
            break;
        } else {
            return Err(TermonetError::Config(
                crate::i18n::current()
                    .err
                    .template
                    .json_expected_comma_or_end
                    .to_string(),
            ));
        }
    }

    Ok(ObjectScan {
        members,
        has_trailing_comma,
        last_comma_pos,
        last_member_end,
    })
}

fn line_start_at(src: &str, pos: usize) -> usize {
    src[..pos].rfind('\n').map_or(0, |idx| idx + 1)
}

fn line_indent_at(src: &str, pos: usize) -> &str {
    let start = line_start_at(src, pos);
    let prefix = &src[start..pos];
    let ws_len = prefix.len() - prefix.trim_start_matches([' ', '\t']).len();
    &prefix[..ws_len]
}

fn member_own_line_indent(src: &str, key_start: usize) -> Option<&str> {
    let start = line_start_at(src, key_start);
    let prefix = &src[start..key_start];
    if prefix.bytes().all(|b| matches!(b, b' ' | b'\t')) {
        Some(prefix)
    } else {
        None
    }
}

fn format_json_value(
    val: &serde_json::Value,
    indent: &str,
    eol: &str,
    single_line: bool,
) -> Result<String> {
    let is_compact = single_line
        || matches!(
            val,
            serde_json::Value::Null
                | serde_json::Value::Bool(_)
                | serde_json::Value::Number(_)
                | serde_json::Value::String(_)
        )
        || val.as_array().is_some_and(Vec::is_empty)
        || val.as_object().is_some_and(serde_json::Map::is_empty);

    if is_compact {
        return serde_json::to_string(val).map_err(|e| {
            TermonetError::Config(crate::i18n::render_tpl(
                crate::i18n::current().err.template.json_serialize_value,
                &[("{err}", &e.to_string())],
            ))
        });
    }

    let pretty = serde_json::to_string_pretty(val).map_err(|e| {
        TermonetError::Config(crate::i18n::render_tpl(
            crate::i18n::current().err.template.json_serialize_value,
            &[("{err}", &e.to_string())],
        ))
    })?;
    let mut out = String::with_capacity(pretty.len() + indent.len() * 4);
    for (idx, line) in pretty.lines().enumerate() {
        if idx > 0 {
            out.push_str(eol);
            out.push_str(indent);
        }
        out.push_str(line);
    }
    Ok(out)
}

fn format_json_member(
    key: &str,
    val: &serde_json::Value,
    indent: &str,
    eol: &str,
    single_line: bool,
) -> Result<String> {
    let key_json = serde_json::to_string(key).map_err(|e| {
        TermonetError::Config(crate::i18n::render_tpl(
            crate::i18n::current().err.template.json_serialize_key,
            &[("{key}", key), ("{err}", &e.to_string())],
        ))
    })?;
    let val_json = format_json_value(val, indent, eol, single_line)?;
    Ok(format!("{key_json}: {val_json}"))
}

fn insert_anchor_after_member(src: &str, anchor: usize, obj_end: usize) -> Result<usize> {
    let bytes = src.as_bytes();
    let mut pos = anchor;

    while pos < obj_end {
        match bytes[pos] {
            b' ' | b'\t' => pos += 1,
            b'/' if pos + 1 < obj_end && bytes[pos + 1] == b'/' => {
                pos += 2;
                while pos < obj_end && !matches!(bytes[pos], b'\r' | b'\n') {
                    pos += 1;
                }
                break;
            }
            b'/' if pos + 1 < obj_end && bytes[pos + 1] == b'*' => {
                let comment_end = scan_block_comment_end(bytes, pos, obj_end)?;
                if src[pos..comment_end].contains('\n') {
                    pos = comment_end;
                    break;
                }
                pos = comment_end;
            }
            b'\r' | b'\n' => break,
            _ => break,
        }
    }

    Ok(pos)
}

fn collect_object_edits(
    src: &str,
    obj_start: usize,
    obj_end: usize,
    updates: &serde_json::Map<String, serde_json::Value>,
    eol: &str,
    edits: &mut Vec<TextEdit>,
) -> Result<()> {
    if updates.is_empty() {
        return Ok(());
    }

    let scan = scan_object_members(src, obj_start, obj_end)?;
    let mut handled_keys: HashSet<&str> = HashSet::new();

    for (key, new_val) in updates {
        let Some(member) = scan.members.iter().rfind(|m| m.key == *key) else {
            continue;
        };
        handled_keys.insert(key.as_str());

        let (val_start, val_end) = member.value_span;
        let existing_slice = &src[val_start..val_end];

        if existing_slice.starts_with('{')
            && let Some(new_obj) = new_val.as_object()
        {
            collect_object_edits(src, val_start, val_end - 1, new_obj, eol, edits)?;
            continue;
        }

        let stripped_existing = strip_jsonc_to_json(existing_slice)?;
        let existing_parsed: serde_json::Value =
            serde_json::from_str(&stripped_existing).map_err(|e| {
                TermonetError::Config(crate::i18n::render_tpl(
                    crate::i18n::current()
                        .err
                        .template
                        .json_parse_existing_value,
                    &[("{key}", key), ("{err}", &e.to_string())],
                ))
            })?;

        if existing_parsed == *new_val {
            continue;
        }

        let member_indent = line_indent_at(src, member.key_start);
        let formatted = format_json_value(new_val, member_indent, eol, false)?;
        edits.push(TextEdit {
            start: val_start,
            end: val_end,
            replacement: formatted,
        });
    }

    let missing: Vec<(&String, &serde_json::Value)> = updates
        .iter()
        .filter(|(k, _)| !handled_keys.contains(k.as_str()))
        .collect();

    if missing.is_empty() {
        return Ok(());
    }

    let parent_indent = line_indent_at(src, obj_start);
    let child_indent = scan
        .members
        .iter()
        .find_map(|m| member_own_line_indent(src, m.key_start))
        .map_or_else(|| format!("{parent_indent}  "), str::to_string);
    let is_multiline = src[obj_start..=obj_end].contains('\n');

    if scan.members.is_empty() {
        let mut block = String::new();
        for (idx, (k, v)) in missing.iter().enumerate() {
            if idx > 0 {
                block.push(',');
                block.push_str(eol);
            }
            block.push_str(&child_indent);
            block.push_str(&format_json_member(k, v, &child_indent, eol, false)?);
        }

        let inner = &src[obj_start + 1..obj_end];
        if !is_multiline && inner.trim().is_empty() {
            edits.push(TextEdit {
                start: obj_start + 1,
                end: obj_end,
                replacement: format!("{eol}{block}{eol}{parent_indent}"),
            });
            return Ok(());
        }

        let closing_line_start = line_start_at(src, obj_end);
        if is_multiline
            && closing_line_start > obj_start
            && src[closing_line_start..obj_end].trim().is_empty()
        {
            edits.push(TextEdit {
                start: closing_line_start,
                end: closing_line_start,
                replacement: format!("{block}{eol}"),
            });
        } else {
            edits.push(TextEdit {
                start: obj_end,
                end: obj_end,
                replacement: format!("{eol}{block}{eol}{parent_indent}"),
            });
        }
        return Ok(());
    }

    let last_end = scan.last_member_end.ok_or_else(|| {
        TermonetError::Config(
            crate::i18n::current()
                .err
                .template
                .json_internal_missing_end
                .to_string(),
        )
    })?;

    if !is_multiline {
        let mut inline = String::new();
        for (k, v) in &missing {
            inline.push_str(", ");
            inline.push_str(&format_json_member(k, v, "", eol, true)?);
        }
        edits.push(TextEdit {
            start: last_end,
            end: last_end,
            replacement: inline,
        });
        return Ok(());
    }

    let anchor = scan.last_comma_pos.map_or(last_end, |c| c + 1);
    let insert_pos = insert_anchor_after_member(src, anchor, obj_end)?;

    let mut entries = String::new();
    for (idx, (k, v)) in missing.iter().enumerate() {
        entries.push_str(eol);
        entries.push_str(&child_indent);
        entries.push_str(&format_json_member(k, v, &child_indent, eol, false)?);
        let is_last = idx + 1 == missing.len();
        if !is_last || scan.has_trailing_comma {
            entries.push(',');
        }
    }
    if !src[insert_pos..obj_end].contains('\n') {
        entries.push_str(eol);
        entries.push_str(parent_indent);
    }

    if !scan.has_trailing_comma {
        if insert_pos == last_end {
            edits.push(TextEdit {
                start: last_end,
                end: last_end,
                replacement: format!(",{entries}"),
            });
            return Ok(());
        }
        edits.push(TextEdit {
            start: last_end,
            end: last_end,
            replacement: ",".to_string(),
        });
    }

    edits.push(TextEdit {
        start: insert_pos,
        end: insert_pos,
        replacement: entries,
    });

    Ok(())
}

/// Applies key-value updates to a JSON/JSONC object document while preserving `//` and `/* ... */`
/// comments, string literals, trailing comma style, and indentation.
///
/// Keys are treated as literal JSON object keys (dotted keys are never split), while nested object
/// values are recursively deep-merged. Returns `Cow::Borrowed(original)` when no changes occur.
pub(super) fn patch_jsonc_content<'a>(
    original: &'a str,
    updates: &serde_json::Map<String, serde_json::Value>,
) -> Result<Cow<'a, str>> {
    let content = original.strip_prefix('\u{feff}').unwrap_or(original);
    if content.trim().is_empty() {
        if updates.is_empty() {
            return Ok(Cow::Borrowed(original));
        }
        let patched = patch_jsonc_content("{}\n", updates)?;
        return Ok(Cow::Owned(patched.into_owned()));
    }

    let stripped = strip_jsonc_to_json(content)?;
    let parsed: serde_json::Value = serde_json::from_str(&stripped).map_err(|e| {
        TermonetError::Config(crate::i18n::render_tpl(
            crate::i18n::current().err.template.json_invalid_content,
            &[("{err}", &e.to_string())],
        ))
    })?;
    if !parsed.is_object() {
        return Err(TermonetError::Config(
            crate::i18n::current()
                .err
                .template
                .json_root_must_be_object
                .to_string(),
        ));
    }

    if updates.is_empty() {
        return Ok(Cow::Borrowed(original));
    }

    let bytes = content.as_bytes();
    let root_start = skip_ws_and_comments(bytes, 0, bytes.len())?;
    if root_start >= bytes.len() || bytes[root_start] != b'{' {
        return Err(TermonetError::Config(
            crate::i18n::current()
                .err
                .template
                .json_root_must_start_brace
                .to_string(),
        ));
    }
    let root_end_exclusive = scan_compound_end(bytes, root_start, bytes.len())?;
    let root_end = root_end_exclusive - 1;

    let eol = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut edits = Vec::new();
    collect_object_edits(content, root_start, root_end, updates, eol, &mut edits)?;

    if edits.is_empty() {
        return Ok(Cow::Borrowed(original));
    }

    edits.sort_by(|a, b| b.start.cmp(&a.start).then_with(|| b.end.cmp(&a.end)));

    let mut out = content.to_string();
    for edit in edits {
        out.replace_range(edit.start..edit.end, &edit.replacement);
    }

    if out == original {
        return Ok(Cow::Borrowed(original));
    }

    let verify_stripped = strip_jsonc_to_json(&out)?;
    let verified: serde_json::Value = serde_json::from_str(&verify_stripped).map_err(|e| {
        TermonetError::Config(crate::i18n::render_tpl(
            crate::i18n::current()
                .err
                .template
                .json_output_verify_failed,
            &[("{err}", &e.to_string())],
        ))
    })?;
    if !verified.is_object() {
        return Err(TermonetError::Config(
            crate::i18n::current()
                .err
                .template
                .json_output_root_not_object
                .to_string(),
        ));
    }

    Ok(Cow::Owned(out))
}

/// Renders and applies a structured JSON/JSONC `[[patches]]` entry to `original` in memory.
pub(super) fn render_and_patch_json<'a>(
    original: &'a str,
    patch: &RulePatch,
    engine: &TemplateEngine,
    ctx: &minijinja::Value,
) -> Result<Cow<'a, str>> {
    let mut updates = serde_json::Map::new();
    for (raw_key, raw_val) in &patch.set {
        let rendered_key = engine.render_string_with_context(raw_key, ctx)?;
        let rendered_val = render_toml_value_to_json(raw_val, engine, ctx)?;
        updates.insert(rendered_key, rendered_val);
    }

    patch_jsonc_content(original, &updates)
}
