//! Shared view formatting helpers used across multiple TUI tabs, modals, and wizard steps.

use ratatui::style::Color;

use crate::config::WallpaperBackend;
use crate::i18n::Translations;
use crate::tui::app::AppState;

/// Returns a short display label for the selected wallpaper backend.
#[must_use]
pub(super) fn backend_short_label(backend: WallpaperBackend, t: &Translations) -> &str {
    match backend {
        WallpaperBackend::Auto => t.wizard_backend_auto,
        WallpaperBackend::Swww => "swww",
        WallpaperBackend::Hyprpaper => "hyprpaper",
        WallpaperBackend::Awww => "awww",
        WallpaperBackend::Wpaperd => "wpaperd",
        WallpaperBackend::Swaybg => "swaybg",
        WallpaperBackend::Mpvpaper => "mpvpaper",
        WallpaperBackend::Gnome => "GNOME",
        WallpaperBackend::Kde => "KDE Plasma",
        WallpaperBackend::Feh => "feh",
        WallpaperBackend::Nitrogen => "nitrogen",
        WallpaperBackend::Manual => t.wizard_backend_manual,
    }
}

/// Returns the accent color used to highlight reload hook commands across TUI cards.
#[must_use]
pub(super) fn accent_cmd_color(state: &AppState) -> Color {
    if state.is_dark_mode() {
        Color::Rgb(255, 204, 102)
    } else if let Some(scheme) = state.active_scheme() {
        Color::from(scheme.tertiary)
    } else {
        Color::Rgb(180, 100, 20)
    }
}
