//! Program rules definition, TOML deserialization, and safe configuration injection.

mod apply;
mod inject;
mod loader;
mod patch_ini;
mod patch_json;
#[cfg(test)]
mod patch_json_test;
mod patch_marker;
#[cfg(test)]
mod patch_test;
mod safety;
#[cfg(test)]
#[path = "mod_test.rs"]
mod tests;

pub use inject::inject_import_cow;
use safety::sanitize_rule_id;
pub use safety::{HookTrustLevel, PathSafetyContext, classify_reload_cmd};

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::config::AppPaths;
use crate::error::{Result, TermonetError};

/// Position where the import line should be injected into target config file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ImportPosition {
    #[default]
    Top,
    Bottom,
}

/// How an extra rule file target in `[[files]]` is written to disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum WriteMode {
    #[default]
    Overwrite,
    CreateIfMissing,
}

impl WriteMode {
    /// Returns the display tag for non-default write modes.
    #[must_use]
    pub const fn tag(self) -> Option<&'static str> {
        match self {
            Self::Overwrite => None,
            Self::CreateIfMissing => Some("[create_if_missing]"),
        }
    }
}

/// Theme mode condition gating when an extra file target or patch applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeCondition {
    #[default]
    Always,
    Dark,
    Light,
}

impl ThemeCondition {
    /// Returns `true` when this condition matches the active dark/light mode.
    #[must_use]
    pub const fn matches(self, is_dark: bool) -> bool {
        match self {
            Self::Always => true,
            Self::Dark => is_dark,
            Self::Light => !is_dark,
        }
    }

    /// Returns the display tag for non-default theme conditions.
    #[must_use]
    pub const fn tag(self) -> Option<&'static str> {
        match self {
            Self::Always => None,
            Self::Dark => Some("[dark]"),
            Self::Light => Some("[light]"),
        }
    }
}

/// Supported structured or marker-delimited patch formats for existing config files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PatchFormat {
    Ini,
    Json,
    MarkerBlock,
}

impl PatchFormat {
    /// Returns the display tag identifying the patch format.
    #[must_use]
    pub const fn tag(self) -> &'static str {
        match self {
            Self::Ini => "[patch:ini]",
            Self::Json => "[patch:json]",
            Self::MarkerBlock => "[patch:marker]",
        }
    }
}

/// Formats an extra file target path with non-default write mode and theme condition tags.
#[must_use]
pub fn format_file_target_summary(
    output_path: &str,
    write_mode: WriteMode,
    when: ThemeCondition,
) -> String {
    let mut out = output_path.to_string();
    if let Some(tag) = write_mode.tag() {
        out.push(' ');
        out.push_str(tag);
    }
    if let Some(tag) = when.tag() {
        out.push(' ');
        out.push_str(tag);
    }
    out
}

/// Formats a patch target path with format, creation policy, and theme condition tags.
#[must_use]
pub fn format_patch_target_summary(
    path: &str,
    format: PatchFormat,
    create_if_missing: bool,
    when: ThemeCondition,
) -> String {
    let mut out = format!("{path} {}", format.tag());
    if !create_if_missing {
        out.push_str(" [create_if_missing=false]");
    }
    if let Some(tag) = when.tag() {
        out.push(' ');
        out.push_str(tag);
    }
    out
}

/// Formats a patch target path, collapsing multiple identical patch entries into ` xN` inside the tag.
#[must_use]
pub fn format_grouped_patch_summary(
    path: &str,
    format: PatchFormat,
    create_if_missing: bool,
    when: ThemeCondition,
    count: usize,
) -> String {
    if count <= 1 {
        return format_patch_target_summary(path, format, create_if_missing, when);
    }
    let raw_tag = format.tag();
    let grouped_tag = raw_tag.strip_suffix(']').map_or_else(
        || format!("{raw_tag} x{count}"),
        |prefix| format!("{prefix} x{count}]"),
    );
    let mut out = format!("{path} {grouped_tag}");
    if !create_if_missing {
        out.push_str(" [create_if_missing=false]");
    }
    if let Some(tag) = when.tag() {
        out.push(' ');
        out.push_str(tag);
    }
    out
}

/// Comment syntax variant used for enclosing Termonet marker blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CommentStyle {
    #[default]
    Hash, // #
    BlockCss,   // /* ... */
    Slash,      // //
    DoubleDash, // -- (Lua, SQL, Haskell)
}

impl CommentStyle {
    /// Determines the appropriate comment style from a file path or extension.
    #[must_use]
    pub fn from_path<P: AsRef<Path>>(path: P) -> Self {
        let p = path.as_ref();
        match p.extension().and_then(|ext| ext.to_str()).unwrap_or("") {
            "css" | "rasi" => Self::BlockCss,
            "js" | "ts" | "jsonc" => Self::Slash,
            "lua" => Self::DoubleDash,
            _ => Self::Hash,
        }
    }

    /// Formats the opening block marker.
    #[must_use]
    pub fn begin_marker(self) -> &'static str {
        match self {
            Self::Hash => "# >>> termonet colors >>>",
            Self::BlockCss => "/* >>> termonet colors >>> */",
            Self::Slash => "// >>> termonet colors >>>",
            Self::DoubleDash => "-- >>> termonet colors >>>",
        }
    }

    /// Formats the closing block marker.
    #[must_use]
    pub fn end_marker(self) -> &'static str {
        match self {
            Self::Hash => "# <<< termonet colors <<<",
            Self::BlockCss => "/* <<< termonet colors <<< */",
            Self::Slash => "// <<< termonet colors <<<",
            Self::DoubleDash => "-- <<< termonet colors <<<",
        }
    }

    /// Formats an opening block marker with a custom label.
    #[must_use]
    pub fn begin_marker_for(self, label: &str) -> String {
        match self {
            Self::Hash => format!("# >>> {label} >>>"),
            Self::BlockCss => format!("/* >>> {label} >>> */"),
            Self::Slash => format!("// >>> {label} >>>"),
            Self::DoubleDash => format!("-- >>> {label} >>>"),
        }
    }

    /// Formats a closing block marker with a custom label.
    #[must_use]
    pub fn end_marker_for(self, label: &str) -> String {
        match self {
            Self::Hash => format!("# <<< {label} <<<"),
            Self::BlockCss => format!("/* <<< {label} <<< */"),
            Self::Slash => format!("// <<< {label} <<<"),
            Self::DoubleDash => format!("-- <<< {label} <<<"),
        }
    }
}

fn default_rule_version() -> u32 {
    1
}

fn default_true() -> bool {
    true
}

/// Additional file output target defined in `[[files]]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleFileTarget {
    /// Filename of the external MiniJinja template (mutually exclusive with `content`).
    pub template: Option<String>,
    /// Inline template or static content string (mutually exclusive with `template`).
    pub content: Option<String>,
    /// Destination path where the rendered or static content should be saved.
    pub output_path: PathBuf,
    /// Write mode policy when the target file already exists.
    #[serde(default)]
    pub write_mode: WriteMode,
    /// Theme mode condition gating when this file target is applied.
    #[serde(default)]
    pub when: ThemeCondition,
    /// Optional target configuration file to inject `import_line` into.
    pub target_config: Option<PathBuf>,
    /// Optional import directive injected into `target_config`.
    pub import_line: Option<String>,
    /// Where to place `import_line` if not already present.
    #[serde(default)]
    pub import_position: ImportPosition,
    /// Explicit comment style override. If `None`, deduced from `target_config` extension.
    pub comment_style: Option<CommentStyle>,
}

/// Structured or marker-delimited patch operation defined in `[[patches]]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RulePatch {
    /// Patch format (`ini`, `json`, or `marker_block`).
    pub format: PatchFormat,
    /// Target configuration file path to patch.
    pub path: PathBuf,
    /// Whether to create the target file if it does not exist yet (defaults to `true`).
    #[serde(default = "default_true")]
    pub create_if_missing: bool,
    /// Theme mode condition gating when this patch is applied.
    #[serde(default)]
    pub when: ThemeCondition,
    /// Optional INI section header name (for `ini` format).
    pub section: Option<String>,
    /// Key-value pairs to assign (for `ini` and `json` formats).
    #[serde(default)]
    pub set: BTreeMap<String, toml::Value>,
    /// Filename of the external MiniJinja template (for `marker_block` format).
    pub template: Option<String>,
    /// Inline template or static content string (for `marker_block` format).
    pub content: Option<String>,
    /// Placement when inserting a fresh `marker_block`.
    #[serde(default)]
    pub position: ImportPosition,
    /// Explicit comment style override for `marker_block`.
    pub comment_style: Option<CommentStyle>,
    /// Optional marker identifier label for `marker_block`.
    pub marker_id: Option<String>,
}

/// Rule definition for an individual target application.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgramRule {
    /// Canonical lowercase program identifier derived from `<id>.toml` filename (runtime metadata).
    #[serde(skip)]
    pub id: String,

    /// Schema and content version for auto-migration and updates.
    #[serde(default = "default_rule_version")]
    pub version: u32,

    /// Identifier or display name of the program (e.g. "Kitty", "Waybar").
    pub name: String,

    /// Filename of the minijinja template (e.g. "kitty.tmpl").
    #[serde(default)]
    pub template: String,

    /// Destination path where the rendered color palette should be saved.
    #[serde(default)]
    pub output_path: PathBuf,

    /// Optional target main configuration file to inject `import_line` into.
    pub target_config: Option<PathBuf>,

    /// Optional import directive (e.g. "include colors-termonet.conf" or "@import 'colors.css';").
    pub import_line: Option<String>,

    /// Where to place `import_line` if not already present.
    #[serde(default)]
    pub import_position: ImportPosition,

    /// Shell command to reload the application without restarting it.
    pub reload_cmd: Option<String>,

    /// Explicit comment style override. If `None`, deduced from `target_config` extension.
    pub comment_style: Option<CommentStyle>,

    /// Additional file output targets applied alongside or instead of the primary target.
    #[serde(default)]
    pub files: Vec<RuleFileTarget>,

    /// Structured or marker-block patches applied to existing configuration files.
    #[serde(default)]
    pub patches: Vec<RulePatch>,
}

fn is_valid_marker_id(id: &str) -> bool {
    !id.is_empty()
        && !id.trim().is_empty()
        && id.len() <= 48
        && id
            .bytes()
            .all(|b| matches!(b, b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b' ' | b'_' | b'-'))
}

fn validate_template_or_content(
    rule_name: &str,
    scope: &str,
    template: Option<&str>,
    content: Option<&str>,
) -> Result<()> {
    let te = &crate::i18n::current().err.template;
    match (template, content) {
        (Some(_), Some(_)) => Err(TermonetError::Config(crate::i18n::render_tpl(
            te.rule_both_tpl_and_content,
            &[("{rule}", rule_name), ("{scope}", scope)],
        ))),
        (None, None) => Err(TermonetError::Config(crate::i18n::render_tpl(
            te.rule_need_tpl_or_content,
            &[("{rule}", rule_name), ("{scope}", scope)],
        ))),
        (Some(tpl), None) if tpl.trim().is_empty() => {
            Err(TermonetError::Config(crate::i18n::render_tpl(
                te.rule_empty_field,
                &[
                    ("{rule}", rule_name),
                    ("{scope}", scope),
                    ("{field}", "template"),
                ],
            )))
        }
        _ => Ok(()),
    }
}

fn validate_file_target(rule_name: &str, idx: usize, file: &RuleFileTarget) -> Result<()> {
    let te = &crate::i18n::current().err.template;
    let scope = format!("[[files]][{idx}]");
    if file.output_path.to_string_lossy().trim().is_empty() {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            te.rule_non_empty_field,
            &[
                ("{rule}", rule_name),
                ("{scope}", &scope),
                ("{field}", "output_path"),
            ],
        )));
    }
    validate_template_or_content(
        rule_name,
        &scope,
        file.template.as_deref(),
        file.content.as_deref(),
    )?;

    match (&file.target_config, &file.import_line) {
        (Some(target), Some(import_line)) => {
            if target.to_string_lossy().trim().is_empty() {
                return Err(TermonetError::Config(crate::i18n::render_tpl(
                    te.rule_empty_field,
                    &[
                        ("{rule}", rule_name),
                        ("{scope}", &scope),
                        ("{field}", "target_config"),
                    ],
                )));
            }
            if import_line.trim().is_empty() {
                return Err(TermonetError::Config(crate::i18n::render_tpl(
                    te.rule_empty_field,
                    &[
                        ("{rule}", rule_name),
                        ("{scope}", &scope),
                        ("{field}", "import_line"),
                    ],
                )));
            }
        }
        (None, None) => {}
        _ => {
            return Err(TermonetError::Config(crate::i18n::render_tpl(
                te.rule_target_import_pair,
                &[("{rule}", rule_name), ("{scope}", &scope)],
            )));
        }
    }

    Ok(())
}

fn validate_patch(rule_name: &str, idx: usize, patch: &RulePatch) -> Result<()> {
    let te = &crate::i18n::current().err.template;
    let scope = format!("[[patches]][{idx}]");
    if patch.path.to_string_lossy().trim().is_empty() {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            te.rule_non_empty_field,
            &[
                ("{rule}", rule_name),
                ("{scope}", &scope),
                ("{field}", "path"),
            ],
        )));
    }

    if let Some(ref marker_id) = patch.marker_id
        && !is_valid_marker_id(marker_id)
    {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            te.rule_invalid_marker_id,
            &[("{rule}", rule_name), ("{scope}", &scope)],
        )));
    }

    match patch.format {
        PatchFormat::Ini => validate_ini_patch(rule_name, &scope, patch),
        PatchFormat::Json => validate_json_patch(rule_name, &scope, patch),
        PatchFormat::MarkerBlock => validate_marker_patch(rule_name, &scope, patch),
    }
}

fn validate_ini_patch(rule_name: &str, scope: &str, patch: &RulePatch) -> Result<()> {
    let te = &crate::i18n::current().err.template;
    if patch.marker_id.is_some() {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            te.rule_patch_forbids_field,
            &[
                ("{rule}", rule_name),
                ("{scope}", scope),
                ("{fmt}", "ini"),
                ("{field}", "marker_id"),
            ],
        )));
    }
    if patch.set.is_empty() {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            te.rule_patch_empty_set,
            &[("{rule}", rule_name), ("{scope}", scope), ("{fmt}", "ini")],
        )));
    }
    if patch.template.is_some() || patch.content.is_some() {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            te.rule_patch_forbids_tpl_content,
            &[("{rule}", rule_name), ("{scope}", scope), ("{fmt}", "ini")],
        )));
    }
    if let Some(ref section) = patch.section
        && (section.trim().is_empty()
            || section.contains('\n')
            || section.contains('\r')
            || section.contains('[')
            || section.contains(']'))
    {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            te.rule_patch_invalid_section,
            &[("{rule}", rule_name), ("{scope}", scope), ("{fmt}", "ini")],
        )));
    }
    for (key, val) in &patch.set {
        if key.trim().is_empty() || key.contains('=') || key.contains('\n') || key.contains('\r') {
            return Err(TermonetError::Config(crate::i18n::render_tpl(
                te.rule_patch_invalid_key,
                &[
                    ("{rule}", rule_name),
                    ("{scope}", scope),
                    ("{fmt}", "ini"),
                    ("{key}", key),
                ],
            )));
        }
        if matches!(val, toml::Value::Table(_) | toml::Value::Array(_)) {
            return Err(TermonetError::Config(crate::i18n::render_tpl(
                te.rule_patch_nested_value,
                &[
                    ("{rule}", rule_name),
                    ("{scope}", scope),
                    ("{fmt}", "ini"),
                    ("{key}", key),
                ],
            )));
        }
    }
    Ok(())
}

fn validate_json_patch(rule_name: &str, scope: &str, patch: &RulePatch) -> Result<()> {
    let te = &crate::i18n::current().err.template;
    if patch.marker_id.is_some() {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            te.rule_patch_forbids_field,
            &[
                ("{rule}", rule_name),
                ("{scope}", scope),
                ("{fmt}", "json"),
                ("{field}", "marker_id"),
            ],
        )));
    }
    if patch.section.is_some() {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            te.rule_patch_forbids_field,
            &[
                ("{rule}", rule_name),
                ("{scope}", scope),
                ("{fmt}", "json"),
                ("{field}", "section"),
            ],
        )));
    }
    if patch.template.is_some() || patch.content.is_some() {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            te.rule_patch_forbids_tpl_content,
            &[("{rule}", rule_name), ("{scope}", scope), ("{fmt}", "json")],
        )));
    }
    if patch.set.is_empty() {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            te.rule_patch_empty_set,
            &[("{rule}", rule_name), ("{scope}", scope), ("{fmt}", "json")],
        )));
    }
    for key in patch.set.keys() {
        if key.is_empty() {
            return Err(TermonetError::Config(crate::i18n::render_tpl(
                te.rule_patch_empty_key,
                &[("{rule}", rule_name), ("{scope}", scope), ("{fmt}", "json")],
            )));
        }
    }
    Ok(())
}

fn validate_marker_patch(rule_name: &str, scope: &str, patch: &RulePatch) -> Result<()> {
    let te = &crate::i18n::current().err.template;
    if !patch.set.is_empty() {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            te.rule_patch_forbids_field,
            &[
                ("{rule}", rule_name),
                ("{scope}", scope),
                ("{fmt}", "marker_block"),
                ("{field}", "set"),
            ],
        )));
    }
    if patch.section.is_some() {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            te.rule_patch_forbids_field,
            &[
                ("{rule}", rule_name),
                ("{scope}", scope),
                ("{fmt}", "marker_block"),
                ("{field}", "section"),
            ],
        )));
    }
    validate_template_or_content(
        rule_name,
        scope,
        patch.template.as_deref(),
        patch.content.as_deref(),
    )
}

impl ProgramRule {
    /// Parses and validates a single rule from TOML string.
    pub fn from_toml(content: &str) -> Result<Self> {
        let rule: Self = toml::from_str(content)?;
        rule.validate()?;
        Ok(rule)
    }

    /// Returns `true` if this rule configures a top-level primary `template` and `output_path`.
    #[must_use]
    pub fn has_primary_target(&self) -> bool {
        !self.template.trim().is_empty() && !self.output_path.to_string_lossy().trim().is_empty()
    }

    /// Validates rule schema invariants across primary target, `[[files]]`, and `[[patches]]`.
    pub fn validate(&self) -> Result<()> {
        let te = &crate::i18n::current().err.template;
        if self.name.trim().is_empty() {
            return Err(TermonetError::Config(te.rule_name_empty.to_string()));
        }

        let has_template = !self.template.trim().is_empty();
        let has_output = !self.output_path.to_string_lossy().trim().is_empty();
        if has_template != has_output {
            return Err(TermonetError::Config(crate::i18n::render_tpl(
                te.rule_primary_pair,
                &[("{rule}", &self.name)],
            )));
        }

        if !has_template && (self.target_config.is_some() || self.import_line.is_some()) {
            return Err(TermonetError::Config(crate::i18n::render_tpl(
                te.rule_toplevel_import_without_primary,
                &[("{rule}", &self.name)],
            )));
        }

        if let Some(ref target) = self.target_config
            && target.to_string_lossy().trim().is_empty()
        {
            return Err(TermonetError::Config(crate::i18n::render_tpl(
                te.rule_empty_toplevel_field,
                &[("{rule}", &self.name), ("{field}", "target_config")],
            )));
        }
        if let Some(ref import_line) = self.import_line {
            if import_line.trim().is_empty() {
                return Err(TermonetError::Config(crate::i18n::render_tpl(
                    te.rule_empty_toplevel_field,
                    &[("{rule}", &self.name), ("{field}", "import_line")],
                )));
            }
            if self.target_config.is_none() {
                return Err(TermonetError::Config(crate::i18n::render_tpl(
                    te.rule_import_without_target,
                    &[("{rule}", &self.name)],
                )));
            }
        }

        if !has_template && self.files.is_empty() && self.patches.is_empty() {
            return Err(TermonetError::Config(crate::i18n::render_tpl(
                te.rule_no_targets,
                &[("{rule}", &self.name)],
            )));
        }

        for (idx, file) in self.files.iter().enumerate() {
            validate_file_target(&self.name, idx, file)?;
        }
        for (idx, patch) in self.patches.iter().enumerate() {
            validate_patch(&self.name, idx, patch)?;
        }

        Ok(())
    }

    /// Returns a human-readable primary target path for TUI and registry display.
    #[must_use]
    pub fn primary_display_path(&self) -> String {
        if self.has_primary_target() {
            return self.output_path.to_string_lossy().into_owned();
        }
        if let Some(file) = self.files.first() {
            return file.output_path.to_string_lossy().into_owned();
        }
        if let Some(patch) = self.patches.first() {
            return patch.path.to_string_lossy().into_owned();
        }
        String::new()
    }

    /// Returns unique external template filenames referenced by `[[files]]` and `[[patches]]`.
    #[must_use]
    pub fn referenced_extra_template_names(&self) -> Vec<&str> {
        let mut names = Vec::new();
        for tpl in self
            .files
            .iter()
            .filter_map(|f| f.template.as_deref())
            .chain(self.patches.iter().filter_map(|p| p.template.as_deref()))
        {
            if !tpl.trim().is_empty() && !names.contains(&tpl) {
                names.push(tpl);
            }
        }
        names
    }

    /// Returns formatted display summaries for all secondary targets not covered by `primary_display_path()`.
    #[must_use]
    pub fn extra_display_targets(&self) -> Vec<String> {
        let file_skip = usize::from(!self.has_primary_target() && !self.files.is_empty());
        let patch_skip = usize::from(
            !self.has_primary_target() && self.files.is_empty() && !self.patches.is_empty(),
        );

        let mut targets = Vec::with_capacity(
            self.files.len().saturating_sub(file_skip)
                + self.patches.len().saturating_sub(patch_skip),
        );
        for file in self.files.iter().skip(file_skip) {
            let path = file.output_path.to_string_lossy();
            targets.push(format_file_target_summary(
                &path,
                file.write_mode,
                file.when,
            ));
        }
        let mut grouped_patches: Vec<((String, PatchFormat, bool, ThemeCondition), usize)> =
            Vec::new();
        for patch in self.patches.iter().skip(patch_skip) {
            let key = (
                patch.path.to_string_lossy().into_owned(),
                patch.format,
                patch.create_if_missing,
                patch.when,
            );
            if let Some((_, count)) = grouped_patches.iter_mut().find(|(k, _)| *k == key) {
                *count += 1;
            } else {
                grouped_patches.push((key, 1));
            }
        }
        for ((path, format, create_if_missing, when), count) in grouped_patches {
            targets.push(format_grouped_patch_summary(
                &path,
                format,
                create_if_missing,
                when,
                count,
            ));
        }
        targets
    }

    /// Returns the canonical program ID (filename stem if set, otherwise sanitized lowercased `name`).
    #[must_use]
    pub fn effective_id(&self) -> String {
        if self.id.is_empty() {
            sanitize_rule_id(&self.name)
        } else {
            sanitize_rule_id(&self.id)
        }
    }

    /// Returns `true` if `enabled_programs` contains this rule's ID or display name (case-insensitive).
    #[must_use]
    pub fn matches_enabled_list(&self, enabled_programs: &[String]) -> bool {
        let id = self.effective_id();
        enabled_programs
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&id) || p.eq_ignore_ascii_case(&self.name))
    }

    /// Resolves output path with user home tilde expansion.
    #[must_use]
    pub fn resolve_output_path(&self) -> PathBuf {
        AppPaths::expand_tilde(&self.output_path.to_string_lossy())
    }

    /// Resolves target configuration file path with user home tilde expansion.
    #[must_use]
    pub fn resolve_target_config(&self) -> Option<PathBuf> {
        self.target_config
            .as_ref()
            .map(|p| AppPaths::expand_tilde(&p.to_string_lossy()))
    }

    /// Returns the effective comment style for this rule.
    #[must_use]
    pub fn effective_comment_style(&self) -> CommentStyle {
        if let Some(style) = self.comment_style {
            return style;
        }
        if let Some(ref target) = self.target_config {
            return CommentStyle::from_path(target);
        }
        CommentStyle::Hash
    }
}
