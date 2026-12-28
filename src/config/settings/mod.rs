//! Application configuration schemas and persistence.

#[cfg(test)]
#[path = "mod_test.rs"]
mod tests;
mod toml;

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::config::AppPaths;
use crate::core::presets::{is_preset_clear_keyword, validate_preset_name};
use crate::core::{HolidayMode, PaletteOptions, SchemeVariant};
use crate::error::{Result, TermonetError};

/// Supported interface languages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Ru,
    #[default]
    En,
}

impl std::fmt::Display for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::En => f.write_str("en"),
            Self::Ru => f.write_str("ru"),
        }
    }
}

impl std::str::FromStr for Language {
    type Err = TermonetError;

    fn from_str(s: &str) -> Result<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "en" => Ok(Self::En),
            "ru" => Ok(Self::Ru),
            _ => Err(TermonetError::Config(crate::i18n::render_tpl(
                crate::i18n::current().err.cli.invalid_lang,
                &[("{val}", s)],
            ))),
        }
    }
}

/// Visual surface and layout style for the interactive TUI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum TuiStyle {
    /// Full Material 3 Expressive canvas with switches, clean contours, and typographic hints.
    #[default]
    Expressive,
    /// Classic transparent console borders (preserves terminal opacity and compositor blur).
    Classic,
}

/// TUI visual theme variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum TuiTheme {
    #[default]
    Dark,
    Light,
    System,
}

impl TuiTheme {
    /// Resolves whether this theme setting effectively corresponds to Dark mode.
    #[must_use]
    pub fn is_dark(&self) -> bool {
        match self {
            Self::Dark => true,
            Self::Light => false,
            Self::System => is_system_dark(),
        }
    }
}

/// Parses `dbus-send` stdout for XDG portal `color-scheme` via exact whitespace tokens.
/// Returns `Some(true)` for `uint32 1` (`prefer-dark`), `Some(false)` for `uint32 2` (`prefer-light`).
#[cfg(any(all(feature = "de", target_os = "linux"), test))]
pub(crate) fn parse_dbus_color_scheme(raw: &str) -> Option<bool> {
    let mut tokens = raw.split_whitespace();
    while let Some(tok) = tokens.next() {
        if tok == "uint32" {
            return match tokens.next() {
                Some("2") => Some(false),
                Some("1") => Some(true),
                _ => None,
            };
        }
    }
    None
}

/// Detects if dark mode is preferred in the desktop environment (GNOME/Wayland portal).
#[must_use]
pub fn is_system_dark() -> bool {
    #[cfg(all(feature = "de", target_os = "linux"))]
    {
        let timeout = std::time::Duration::from_millis(1500);

        // 1. Check GNOME / Freedesktop gsettings interface
        let mut gs_cmd = std::process::Command::new("gsettings");
        gs_cmd.args(["get", "org.gnome.desktop.interface", "color-scheme"]);
        if let Ok(out) = crate::process::run_command_with_timeout(&mut gs_cmd, timeout)
            && out.status.success()
        {
            let s = String::from_utf8_lossy(&out.stdout);
            let trimmed = s.trim().trim_matches('\'');
            if trimmed == "prefer-light" {
                return false;
            }
            if trimmed == "prefer-dark" {
                return true;
            }
        }

        // 2. Check XDG Desktop Portal via dbus-send
        let mut dbus_cmd = std::process::Command::new("dbus-send");
        dbus_cmd.args([
            "--session",
            "--print-reply=literal",
            "--dest=org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings.Read",
            "string:org.freedesktop.appearance",
            "string:color-scheme",
        ]);
        if let Ok(out) = crate::process::run_command_with_timeout(&mut dbus_cmd, timeout)
            && out.status.success()
        {
            let s = String::from_utf8_lossy(&out.stdout);
            if let Some(is_dark) = parse_dbus_color_scheme(&s) {
                return is_dark;
            }
        }
    }

    // Default to dark theme for terminal environments
    true
}

/// Header font rendering mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum FontMode {
    /// 5px bitmap pixel font rendered with half-blocks.
    #[default]
    Pixel,
    /// Standard single-line terminal text.
    Standard,
}

/// Display server type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DisplayServer {
    #[default]
    Wayland,
    X11,
}

const WAYLAND_BACKENDS: &[WallpaperBackend] = &[
    #[cfg(feature = "wallpaper")]
    WallpaperBackend::Auto,
    #[cfg(feature = "wayland")]
    WallpaperBackend::Swww,
    #[cfg(feature = "wayland")]
    WallpaperBackend::Hyprpaper,
    #[cfg(feature = "wayland")]
    WallpaperBackend::Awww,
    #[cfg(feature = "wayland")]
    WallpaperBackend::Wpaperd,
    #[cfg(feature = "wayland")]
    WallpaperBackend::Swaybg,
    #[cfg(feature = "wayland")]
    WallpaperBackend::Mpvpaper,
    #[cfg(feature = "de")]
    WallpaperBackend::Gnome,
    #[cfg(feature = "de")]
    WallpaperBackend::Kde,
    #[cfg(feature = "images")]
    WallpaperBackend::Manual,
];

const X11_BACKENDS: &[WallpaperBackend] = &[
    #[cfg(feature = "wallpaper")]
    WallpaperBackend::Auto,
    #[cfg(feature = "x11")]
    WallpaperBackend::Feh,
    #[cfg(feature = "x11")]
    WallpaperBackend::Nitrogen,
    #[cfg(feature = "de")]
    WallpaperBackend::Gnome,
    #[cfg(feature = "de")]
    WallpaperBackend::Kde,
    #[cfg(feature = "images")]
    WallpaperBackend::Manual,
];

impl DisplayServer {
    /// Returns the list of wallpaper backends supported by this display server
    /// and enabled by the active compile-time feature flags.
    #[must_use]
    pub const fn supported_backends(&self) -> &'static [WallpaperBackend] {
        match self {
            Self::Wayland => WAYLAND_BACKENDS,
            Self::X11 => X11_BACKENDS,
        }
    }
}

/// Known wallpaper backends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum WallpaperBackend {
    #[default]
    Auto,
    Swww,
    Awww,
    Hyprpaper,
    Wpaperd,
    Swaybg,
    Mpvpaper,
    Gnome,
    Kde,
    Feh,
    Nitrogen,
    Manual,
}

/// Current configuration schema version.
pub(super) const CONFIG_SCHEMA_VERSION: u32 = 7;

fn default_auto_update_rules() -> bool {
    true
}

/// Global Termonet configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AppConfig {
    #[serde(default)]
    pub language: Language,
    #[serde(default)]
    pub tui_theme: TuiTheme,
    #[serde(default)]
    pub tui_style: TuiStyle,
    #[serde(default)]
    pub font_mode: FontMode,
    #[serde(default)]
    pub holiday_mode: HolidayMode,
    #[serde(default)]
    pub display_server: DisplayServer,
    #[serde(default)]
    pub wallpaper_backend: WallpaperBackend,
    #[serde(default)]
    pub primary_monitor: Option<String>,
    #[serde(default)]
    pub enabled_programs: Vec<String>,
    #[serde(default)]
    pub manual_wallpaper_path: Option<String>,
    #[serde(default)]
    pub create_backups: bool,
    #[serde(default = "default_auto_update_rules")]
    pub auto_update_rules: bool,
    #[serde(default)]
    pub scheme_variant: SchemeVariant,
    #[serde(default)]
    pub contrast_level: f64,
    #[serde(default)]
    pub preset: Option<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            language: Language::En,
            tui_theme: TuiTheme::Dark,
            tui_style: TuiStyle::Expressive,
            font_mode: FontMode::Pixel,
            holiday_mode: HolidayMode::Auto,
            display_server: DisplayServer::Wayland,
            wallpaper_backend: WallpaperBackend::Auto,
            primary_monitor: None,
            enabled_programs: Vec::new(),
            manual_wallpaper_path: None,
            create_backups: false,
            auto_update_rules: default_auto_update_rules(),
            scheme_variant: SchemeVariant::Content,
            contrast_level: 0.0,
            preset: None,
        }
    }
}

impl AppConfig {
    /// Checks whether an auto-generated configuration file on disk needs an automatic migration/sync.
    /// Custom minimal user configs without Termonet's generated header are left untouched.
    #[must_use]
    pub fn needs_migration(content: &str) -> bool {
        let header_lines: Vec<&str> = content
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .take(5)
            .collect();
        let is_generated = header_lines.contains(&"# Termonet Configuration");
        let schema_marker = format!("# Schema Version: {CONFIG_SCHEMA_VERSION}");
        let has_current_schema = header_lines.contains(&schema_marker.as_str());
        is_generated && !has_current_schema
    }

    /// Validates and normalizes color engine and preset settings in-place.
    pub fn validate(&mut self) -> Result<()> {
        self.contrast_level = PaletteOptions::validate_contrast(self.contrast_level)?;
        if let Some(raw) = self.preset.take() {
            if raw.trim().is_empty() || is_preset_clear_keyword(&raw) {
                self.preset = None;
            } else {
                self.preset = Some(validate_preset_name(&raw)?);
            }
        }
        Ok(())
    }

    /// Loads configuration from an explicit file path.
    pub fn load_from_path(path: &std::path::Path) -> Result<Self> {
        let ce = &crate::i18n::current().err.core;
        let path_str = path.display().to_string();
        let content = std::fs::read_to_string(path).map_err(|e| {
            TermonetError::Config(crate::i18n::render_tpl(
                ce.config_read_failed,
                &[("{path}", &path_str), ("{err}", &e.to_string())],
            ))
        })?;

        let mut config: AppConfig = ::toml::from_str(&content).map_err(|e| {
            TermonetError::Config(crate::i18n::render_tpl(
                ce.config_parse_failed,
                &[("{path}", &path_str), ("{err}", &e.to_string())],
            ))
        })?;

        config.validate().map_err(|e| match e {
            TermonetError::Config(msg) => TermonetError::Config(crate::i18n::render_tpl(
                ce.config_invalid,
                &[("{path}", &path_str), ("{err}", &msg)],
            )),
            other => other,
        })?;

        Ok(config)
    }

    /// Saves configuration atomically to an explicit file path, creating parent directories if needed.
    pub fn save_to_path(&self, path: &std::path::Path) -> Result<()> {
        let toml_string = self.to_commented_toml();
        crate::template::backup::atomic_write_bytes(path, toml_string.as_bytes(), None).map_err(
            |e| {
                TermonetError::Config(crate::i18n::render_tpl(
                    crate::i18n::current().err.core.config_write_failed,
                    &[
                        ("{path}", &path.display().to_string()),
                        ("{err}", &e.display_current().to_string()),
                    ],
                ))
            },
        )
    }

    /// Loads configuration from `path`, returning `Ok(None)` if missing and automatically
    /// migrating outdated generated schemas unless the filesystem/file is read-only.
    pub(crate) fn load_with_migration_from_path(path: &std::path::Path) -> Result<Option<Self>> {
        let ce = &crate::i18n::current().err.core;
        let path_str = path.display().to_string();
        let content = match std::fs::read_to_string(path) {
            Ok(c) => c,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => {
                return Err(TermonetError::Config(crate::i18n::render_tpl(
                    ce.config_read_failed,
                    &[("{path}", &path_str), ("{err}", &e.to_string())],
                )));
            }
        };

        let mut config: AppConfig = ::toml::from_str(&content).map_err(|e| {
            TermonetError::Config(crate::i18n::render_tpl(
                ce.config_parse_failed,
                &[("{path}", &path_str), ("{err}", &e.to_string())],
            ))
        })?;

        config.validate().map_err(|e| match e {
            TermonetError::Config(msg) => TermonetError::Config(crate::i18n::render_tpl(
                ce.config_invalid,
                &[("{path}", &path_str), ("{err}", &msg)],
            )),
            other => other,
        })?;

        // Automatic config evolution: migrate outdated config files seamlessly unless read-only.
        if Self::needs_migration(&content) {
            let toml_string = config.to_commented_toml();
            if let Err(err) =
                crate::template::backup::atomic_write_bytes(path, toml_string.as_bytes(), None)
            {
                match err {
                    TermonetError::Io(ref io_err)
                        if matches!(
                            io_err.kind(),
                            std::io::ErrorKind::PermissionDenied
                                | std::io::ErrorKind::ReadOnlyFilesystem
                        ) => {}
                    other => {
                        return Err(TermonetError::Config(crate::i18n::render_tpl(
                            ce.config_write_failed,
                            &[
                                ("{path}", &path_str),
                                ("{err}", &other.display_current().to_string()),
                            ],
                        )));
                    }
                }
            }
        }

        Ok(Some(config))
    }

    /// Loads the configuration from standard XDG path (`~/.config/termonet/config.toml`).
    /// Returns `Ok(None)` if the configuration file does not exist yet.
    /// If an older configuration schema is detected, automatically migrates and syncs it in-place
    /// with the latest parameters and documentation while preserving all user customizations.
    pub fn load() -> Result<Option<Self>> {
        let path = AppPaths::config_file()?;
        Self::load_with_migration_from_path(&path)
    }

    /// Saves the configuration to standard XDG path (`~/.config/termonet/config.toml`).
    /// Automatically creates parent directories (`templates/`, `rules/`, `repos/`, `presets/`) if missing.
    pub fn save(&self) -> Result<PathBuf> {
        let path = AppPaths::config_file()?;

        // Initialize templates, rules, repos, and presets subdirectories
        for dir in [
            AppPaths::templates_dir()?,
            AppPaths::rules_dir()?,
            AppPaths::repos_dir()?,
            AppPaths::presets_dir()?,
        ] {
            std::fs::create_dir_all(&dir).map_err(|e| {
                TermonetError::Config(crate::i18n::render_tpl(
                    crate::i18n::current().err.core.config_create_dir_failed,
                    &[
                        ("{path}", &dir.display().to_string()),
                        ("{err}", &e.to_string()),
                    ],
                ))
            })?;
        }

        self.save_to_path(&path)?;
        Ok(path)
    }
}
