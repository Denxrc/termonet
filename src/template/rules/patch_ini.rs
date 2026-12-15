//! Non-destructive, line-preserving INI configuration patcher.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
#[cfg(test)]
use std::fs;
#[cfg(test)]
use std::io::ErrorKind;
#[cfg(test)]
use std::path::Path;

use crate::error::{Result, TermonetError};
#[cfg(test)]
use crate::template::backup::{ensure_master_backup, safe_write};
use crate::template::engine::TemplateEngine;

use super::RulePatch;

fn parse_section_header(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    let rest = trimmed.strip_prefix('[')?;
    let close_idx = rest.find(']')?;
    let after = rest[close_idx + 1..].trim();
    if !after.is_empty() && !after.starts_with(';') && !after.starts_with('#') {
        return None;
    }
    Some(rest[..close_idx].trim())
}

fn validate_ini_key_and_value(key: &str, val: &str) -> Result<()> {
    if key.trim().is_empty() || key.contains('=') || key.contains('\r') || key.contains('\n') {
        return Err(TermonetError::Config(format!(
            "Invalid INI key '{key}': must be non-empty and cannot contain '=', '\\r', or '\\n'"
        )));
    }
    if val.contains('\r') || val.contains('\n') {
        return Err(TermonetError::Config(format!(
            "INI value for key '{key}' cannot contain newline characters"
        )));
    }
    Ok(())
}

fn render_ini_scalar(
    key: &str,
    val: &toml::Value,
    engine: &TemplateEngine,
    ctx: &minijinja::Value,
) -> Result<String> {
    match val {
        toml::Value::String(s) => engine.render_string_with_context(s, ctx),
        toml::Value::Integer(i) => Ok(i.to_string()),
        toml::Value::Float(f) => {
            if !f.is_finite() {
                return Err(TermonetError::Config(format!(
                    "INI value for key '{key}' must be a finite number"
                )));
            }
            Ok(f.to_string())
        }
        toml::Value::Boolean(b) => Ok(b.to_string()),
        toml::Value::Datetime(dt) => Ok(dt.to_string()),
        toml::Value::Array(_) | toml::Value::Table(_) => Err(TermonetError::Config(format!(
            "INI key '{key}' cannot hold a nested table or array"
        ))),
    }
}

/// Applies key-value updates to an INI document while preserving comments, blank lines,
/// unrelated keys, line endings, and `=` spacing around updated keys.
///
/// Returns `Cow::Borrowed(original)` when no modifications are required.
pub(super) fn patch_ini_content<'a>(
    original: &'a str,
    section: Option<&str>,
    updates: &BTreeMap<String, String>,
) -> Result<Cow<'a, str>> {
    let target_section = match section {
        Some(sec) => {
            if sec.trim().is_empty()
                || sec.contains('\n')
                || sec.contains('\r')
                || sec.contains('[')
                || sec.contains(']')
            {
                return Err(TermonetError::Config(format!(
                    "Invalid INI section name '{sec}'"
                )));
            }
            Some(sec.trim())
        }
        None => None,
    };

    let mut normalized_updates: BTreeMap<&str, &str> = BTreeMap::new();
    for (key, val) in updates {
        validate_ini_key_and_value(key, val)?;
        normalized_updates.insert(key.trim(), val.trim());
    }

    if normalized_updates.is_empty() {
        return Ok(Cow::Borrowed(original));
    }

    let eol = if original.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let had_trailing_newline = original.ends_with('\n');
    let mut lines: Vec<String> = original.lines().map(str::to_string).collect();

    let mut current_section: Option<String> = None;
    let mut target_section_found = target_section.is_none();
    let mut first_target_last_non_blank: Option<usize> = None;
    let mut first_target_locked = false;
    let mut applied_keys: HashSet<String> = HashSet::new();
    let mut changed = false;

    for (idx, line) in lines.iter_mut().enumerate() {
        if let Some(sec_name) = parse_section_header(line) {
            if current_section.as_deref() == target_section && Some(sec_name) != target_section {
                first_target_locked = true;
            }
            current_section = Some(sec_name.to_string());
            if current_section.as_deref() == target_section && !target_section_found {
                target_section_found = true;
                first_target_last_non_blank = Some(idx);
            }
            continue;
        }

        let in_target = current_section.as_deref() == target_section;
        if !in_target {
            continue;
        }

        let trimmed = line.trim();
        if !first_target_locked && !trimmed.is_empty() {
            first_target_last_non_blank = Some(idx);
        }

        if trimmed.is_empty() || trimmed.starts_with(';') || trimmed.starts_with('#') {
            continue;
        }

        let Some(eq_idx) = line.find('=') else {
            continue;
        };
        let key = line[..eq_idx].trim();
        let Some(&new_val) = normalized_updates.get(key) else {
            continue;
        };

        // First occurrence wins if the same key appears multiple times in one section
        if !applied_keys.insert(key.to_string()) {
            continue;
        }

        let after_eq = &line[eq_idx + 1..];
        if after_eq.trim() != new_val {
            let post_eq_ws_len = after_eq.len() - after_eq.trim_start_matches([' ', '\t']).len();
            let mut updated_line =
                String::with_capacity(eq_idx + 1 + post_eq_ws_len + new_val.len());
            updated_line.push_str(&line[..=eq_idx]);
            updated_line.push_str(&after_eq[..post_eq_ws_len]);
            updated_line.push_str(new_val);
            *line = updated_line;
            changed = true;
        }
    }

    let missing_lines: Vec<String> = normalized_updates
        .iter()
        .filter(|(k, _)| !applied_keys.contains(**k))
        .map(|(k, v)| format!("{k}={v}"))
        .collect();

    let mut appended_at_eof = false;
    if !missing_lines.is_empty() {
        changed = true;
        if target_section_found {
            let insert_at = first_target_last_non_blank.map_or(0, |idx| idx + 1);
            lines.splice(insert_at..insert_at, missing_lines);
        } else if let Some(sec) = target_section {
            if !lines.is_empty() && lines.last().is_some_and(|l| !l.trim().is_empty()) {
                lines.push(String::new());
            }
            lines.push(format!("[{sec}]"));
            lines.extend(missing_lines);
            appended_at_eof = true;
        }
    }

    if !changed {
        return Ok(Cow::Borrowed(original));
    }

    let mut out = lines.join(eol);
    if original.is_empty() || had_trailing_newline || appended_at_eof {
        out.push_str(eol);
    }
    Ok(Cow::Owned(out))
}

/// Renders and applies a structured INI `[[patches]]` entry to `original` in memory.
pub(super) fn render_and_patch_ini<'a>(
    original: &'a str,
    patch: &RulePatch,
    engine: &TemplateEngine,
    ctx: &minijinja::Value,
) -> Result<Cow<'a, str>> {
    let mut rendered_updates = BTreeMap::new();
    for (raw_key, raw_val) in &patch.set {
        let rendered_key = engine.render_string_with_context(raw_key, ctx)?;
        let rendered_val = render_ini_scalar(&rendered_key, raw_val, engine, ctx)?;
        validate_ini_key_and_value(&rendered_key, &rendered_val)?;
        rendered_updates.insert(rendered_key.trim().to_string(), rendered_val);
    }

    patch_ini_content(original, patch.section.as_deref(), &rendered_updates)
}

/// Renders and applies a structured INI `[[patches]]` entry to `dest`.
///
/// Creates an immutable `.original` master backup prior to the first mutation when
/// `create_backups` is `true`, and skips writing when the resulting file is byte-identical.
#[cfg(test)]
pub(super) fn apply_ini_patch(
    patch: &RulePatch,
    dest: &Path,
    engine: &TemplateEngine,
    ctx: &minijinja::Value,
    create_backups: bool,
) -> Result<()> {
    let (existed, original) = match fs::symlink_metadata(dest) {
        Ok(meta) => {
            if meta.is_dir() || fs::metadata(dest).is_ok_and(|m| m.is_dir()) {
                return Err(TermonetError::Config(format!(
                    "Cannot patch INI file: destination {} is a directory",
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

    let updated = render_and_patch_ini(&original, patch, engine, ctx)?;
    if !(existed && matches!(updated, Cow::Borrowed(_))) {
        if existed {
            ensure_master_backup(dest, create_backups)?;
        }
        safe_write(dest, &updated, create_backups)?;
    }

    Ok(())
}
