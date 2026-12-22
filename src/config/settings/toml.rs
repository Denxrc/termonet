//! Commented TOML serialization template for `AppConfig`.

use super::{
    AppConfig, CONFIG_SCHEMA_VERSION, DisplayServer, FontMode, Language, TuiStyle, TuiTheme,
    WallpaperBackend,
};

impl AppConfig {
    /// Generates a well-documented, commented TOML configuration string.
    #[must_use]
    pub fn to_commented_toml(&self) -> String {
        let lang = match self.language {
            Language::Ru => "ru",
            Language::En => "en",
        };
        let theme = match self.tui_theme {
            TuiTheme::Dark => "dark",
            TuiTheme::Light => "light",
            TuiTheme::System => "system",
        };
        let style = match self.tui_style {
            TuiStyle::Expressive => "expressive",
            TuiStyle::Classic => "classic",
        };
        let font = match self.font_mode {
            FontMode::Pixel => "pixel",
            FontMode::Standard => "standard",
        };
        let holiday_mode = self.holiday_mode.as_config_str();
        let server = match self.display_server {
            DisplayServer::Wayland => "wayland",
            DisplayServer::X11 => "x11",
        };
        let backend = match self.wallpaper_backend {
            WallpaperBackend::Auto => "auto",
            WallpaperBackend::Swww => "swww",
            WallpaperBackend::Hyprpaper => "hyprpaper",
            WallpaperBackend::Awww => "awww",
            WallpaperBackend::Wpaperd => "wpaperd",
            WallpaperBackend::Swaybg => "swaybg",
            WallpaperBackend::Mpvpaper => "mpvpaper",
            WallpaperBackend::Gnome => "gnome",
            WallpaperBackend::Kde => "kde",
            WallpaperBackend::Feh => "feh",
            WallpaperBackend::Nitrogen => "nitrogen",
            WallpaperBackend::Manual => "manual",
        };

        let escape_toml_str = |s: &str| ::toml::Value::String(s.to_string()).to_string();

        let primary_mon_line = match &self.primary_monitor {
            Some(mon) => format!("primary_monitor = {}", escape_toml_str(mon)),
            None => "# primary_monitor = \"eDP-1\"".to_string(),
        };

        let manual_path_line = match &self.manual_wallpaper_path {
            Some(p) => format!("manual_wallpaper_path = {}", escape_toml_str(p)),
            None => "# manual_wallpaper_path = \"/path/to/wallpaper.png\"".to_string(),
        };

        let programs_formatted = if self.enabled_programs.is_empty() {
            String::new()
        } else {
            let items: Vec<String> = self
                .enabled_programs
                .iter()
                .map(|p| format!("    {}", escape_toml_str(p)))
                .collect();
            format!("{}\n", items.join(",\n"))
        };

        let create_backups = self.create_backups;
        let auto_update_rules = self.auto_update_rules;
        let variant = self.scheme_variant.as_str();
        let contrast_val = if self.contrast_level == 0.0 {
            0.0
        } else {
            self.contrast_level
        };
        let contrast = ::toml::Value::Float(contrast_val).to_string();
        let preset_line = match &self.preset {
            Some(p) => format!("preset = {}", escape_toml_str(p)),
            None => "# preset = \"catppuccin\"".to_string(),
        };

        format!(
            r#"# ==============================================================================
# Termonet Configuration
# Fast, Dynamic Material You System Theme & Palette Generator for Linux
# Path: ~/.config/termonet/config.toml
# Schema Version: {CONFIG_SCHEMA_VERSION}
# ==============================================================================

# [General & Interface]
# Interface language.
# Allowed options:
#   "ru" - Russian (Русский)
#   "en" - English
language = "{lang}"

# [TUI Appearance]
# Visual color theme variant for the TUI interface.
# Allowed options:
#   "dark"   - Dark theme (recommended for terminal emulators)
#   "light"  - Light theme
#   "system" - Follow desktop color-scheme (gsettings / XDG Desktop Portal)
tui_theme = "{theme}"

# TUI surface and layout style.
# Allowed options:
#   "expressive" - Material 3 Expressive solid theme canvas, switches, clean contours & typographic hints (default)
#   "classic"    - Classic transparent console borders (preserves terminal opacity and compositor blur)
tui_style = "{style}"

# Header logo rendering mode.
# Allowed options:
#   "pixel"    - 5px bitmap pixel font rendered via Unicode half-blocks (█, ▀, ▄)
#   "standard" - Compact single-line text header for smaller terminal windows
font_mode = "{font}"

# Holiday and seasonal TUI atmosphere mode (can also be overridden via TERMONET_HOLIDAY).
# Allowed options:
#   "auto"     - Automatically activate during built-in holiday windows (e.g. Dec 15 - Jan 15)
#   "off"      - Disable all holiday TUI decorations and seasonal highlighting
#   "new-year" - Always activate New Year seasonal decorations and preset highlights
holiday_mode = "{holiday_mode}"

# [Desktop Environment]
# Display server protocol running on your system.
# Allowed options:
#   "wayland" - Modern Wayland compositors (Hyprland, Sway, wlroots, GNOME Wayland)
#   "x11"     - Classic X11 window managers (i3, bspwm, XFCE, classic desktop)
display_server = "{server}"

# [Wallpaper Engine]
# Active wallpaper backend engine used to detect the current wallpaper.
# Allowed options:
#   "auto"      - Automatic detection based on running desktop / compositor
#   "awww"      - Modern Wayland animated wallpaper daemon (successor to swww)
#   "swww"      - Wayland animated wallpaper daemon (compatible with awww)
#   "hyprpaper" - Hyprland native IPC wallpaper utility
#   "wpaperd"   - Wayland wallpaper daemon (via wpaperctl CLI and symlinks)
#   "swaybg"    - Sway / wlroots wallpaper background process
#   "mpvpaper"  - mpvpaper Wayland video/animated wallpaper player
#   "gnome"     - GNOME desktop (gsettings org.gnome.desktop.background)
#   "kde"       - KDE Plasma desktop (plasma-org.kde.plasma.desktop-appletsrc)
#   "feh"       - X11 ~/.fehbg script parsing
#   "nitrogen"  - X11 ~/.config/nitrogen/bg-saved.cfg parsing
#   "manual"    - Explicit file path (uses manual_wallpaper_path below)
wallpaper_backend = "{backend}"

# Primary monitor name.
# Used when different monitors display different wallpapers to select the master screen.
# Uncomment to specify a dedicated display (e.g. "eDP-1", "DP-1", "HDMI-A-1").
{primary_mon_line}

# Manual path to a wallpaper image or video file.
# Used when wallpaper_backend = "manual", or as fallback when auto-detection is unavailable.
# Supports PNG, JPG, GIF (first frame extracted), WebP, and video containers (MP4, M4V, MOV, MKV, WebM).
{manual_path_line}

# [Color Engine & Presets]
# Material 3 dynamic color scheme variant (used when generating from wallpaper or seed HEX).
# Allowed options:
#   "content"     - Content-derived palette matching the source image (default)
#   "tonal-spot"  - Classic Material You pastel tonal palette
#   "vibrant"     - High-chroma vibrant accents
#   "expressive"  - Playful, detached accent hues
#   "fidelity"    - High fidelity to the exact seed color
#   "monochrome"  - Pure grayscale Material & ANSI palette
#   "neutral"     - Low-chroma muted neutral palette
#   "rainbow"     - Chromatic accents with neutral surfaces
#   "fruit-salad" - Playful multi-hue accents
scheme_variant = "{variant}"

# Continuous contrast scaling level in range -1.0..=1.0 (0.0 = standard, 0.5 = medium, 1.0 = high).
contrast_level = {contrast}

# Active static color preset (overrides dynamic wallpaper/seed generation when set).
# Run `termonet --list-presets` to inspect built-in presets and custom files in ~/.config/termonet/presets/.
# Clear with `termonet --preset none --save` or comment out this line.
{preset_line}

# [Target Applications]
# List of installed application IDs for which Termonet will generate Material You themes.
# Manage repository apps via `termonet --list-rules` / `--install <id>` or inside the TUI.
# Custom repositories can be added by placing `.toml` files in ~/.config/termonet/repos/.
# Local custom rules can be authored in ~/.config/termonet/rules/ and ~/.config/termonet/templates/.
enabled_programs = [
{programs_formatted}]

# [Template Registry & Updates]
# Automatically check connected repositories once every 7 days on TUI startup or `--apply`
# to update unmodified installed rules/templates (never runs on `--toggle-theme` or `--theme`).
auto_update_rules = {auto_update_rules}

# [Safety & Backups]
# Create backup copies (.bak, .original) before modifying target configurations and templates.
# When set to false, files are updated directly without littering your config directories with old versions.
create_backups = {create_backups}
"#
        )
    }
}
