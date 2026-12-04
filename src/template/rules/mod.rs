//! Program rules definition, TOML deserialization, and safe configuration injection.

mod apply;
mod inject;
mod loader;
mod safety;
#[cfg(test)]
mod tests;

pub use inject::{inject_import, inject_import_cow};
pub use loader::extract_template_version;
use safety::sanitize_rule_id;
pub use safety::{
    HookTrustLevel, PathSafetyContext, check_target_path_safety, classify_reload_cmd,
};

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

use crate::config::AppPaths;
use crate::error::Result;

/// Position where the import line should be injected into target config file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ImportPosition {
    #[default]
    Top,
    Bottom,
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
}

fn default_rule_version() -> u32 {
    1
}

/// Rule definition for an individual target application.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    pub template: String,

    /// Destination path where the rendered color palette should be saved.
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
}

impl ProgramRule {
    /// Parses a single rule from TOML string.
    pub fn from_toml(content: &str) -> Result<Self> {
        let rule: Self = toml::from_str(content)?;
        Ok(rule)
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
