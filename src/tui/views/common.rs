//! Shared view formatting helpers used across multiple TUI tabs, modals, and wizard steps.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders},
};

use crate::config::{TuiStyle, WallpaperBackend};
use crate::core::color::RgbColor;
use crate::i18n::Translations;
use crate::tui::app::AppState;

/// Surface and accent tokens resolved for either `TuiStyle::Expressive` (clean flat Material 3
/// canvas with rounded outline hierarchy) or `TuiStyle::Classic` (transparent console borders
/// preserving compositor blur).
pub(crate) struct UiTokens {
    pub is_expressive: bool,
    pub canvas_bg: Option<Color>,
    pub border_quiet: Color,
    pub border_active: Color,
    pub pill_active_bg: Color,
    pub pill_active_fg: Color,
}

impl UiTokens {
    #[must_use]
    pub fn from_state(state: &AppState) -> Self {
        let (primary_color, secondary_color) = state.ui_colors();
        let is_dark = state.is_dark_mode();
        let scheme = state.active_scheme();

        if state.config.tui_style == TuiStyle::Classic {
            let border_quiet = scheme
                .map(|s| Color::from(s.outline))
                .unwrap_or(secondary_color);
            let pill_active_fg = scheme
                .map(|s| Color::from(s.on_primary))
                .unwrap_or(if is_dark { Color::Black } else { Color::White });
            return Self {
                is_expressive: false,
                canvas_bg: None,
                border_quiet,
                border_active: primary_color,
                pill_active_bg: primary_color,
                pill_active_fg,
            };
        }

        if let Some(s) = scheme {
            let border_quiet = Color::from(mix_rgb(s.background, s.outline, 0.55));
            return Self {
                is_expressive: true,
                canvas_bg: Some(Color::from(s.background)),
                border_quiet,
                border_active: Color::from(s.primary),
                pill_active_bg: Color::from(s.primary),
                pill_active_fg: Color::from(s.on_primary),
            };
        }

        let (canvas, quiet, pill_fg) = if is_dark {
            (
                Color::Rgb(16, 18, 24),
                Color::Rgb(74, 80, 96),
                Color::Rgb(12, 24, 48),
            )
        } else {
            (
                Color::Rgb(246, 247, 251),
                Color::Rgb(150, 158, 174),
                Color::White,
            )
        };

        Self {
            is_expressive: true,
            canvas_bg: Some(canvas),
            border_quiet: quiet,
            border_active: primary_color,
            pill_active_bg: primary_color,
            pill_active_fg: pill_fg,
        }
    }

    #[must_use]
    pub const fn cursor_marker(&self) -> &'static str {
        if self.is_expressive { " ● " } else { " ➔ " }
    }

    #[must_use]
    pub const fn wizard_cursor_marker(&self) -> &'static str {
        if self.is_expressive {
            "   ●  "
        } else {
            "   ➔  "
        }
    }

    #[must_use]
    pub const fn radio_marker(&self, is_active: bool) -> &'static str {
        match (self.is_expressive, is_active) {
            (true, true) => "(●) ",
            (true, false) => "( ) ",
            (false, true) => "[●] ",
            (false, false) => "[ ] ",
        }
    }

    #[must_use]
    pub const fn toggle_marker(&self, enabled: bool) -> &'static str {
        match (self.is_expressive, enabled) {
            (true, true) => "━●  ",
            (true, false) => "○━  ",
            (false, true) => "[x] ",
            (false, false) => "[ ] ",
        }
    }

    #[cfg(feature = "registry")]
    #[must_use]
    pub const fn download_marker(&self) -> &'static str {
        if self.is_expressive {
            " ↓  "
        } else {
            "[↓] "
        }
    }

    #[must_use]
    pub const fn incompat_marker(&self) -> &'static str {
        if self.is_expressive { " !  " } else { "[!] " }
    }
}

fn mix_rgb(a: RgbColor, b: RgbColor, t: f32) -> RgbColor {
    let t = t.clamp(0.0, 1.0);
    let blend = |x: u8, y: u8| -> u8 {
        let v = f32::from(x) + (f32::from(y) - f32::from(x)) * t;
        v.round().clamp(0.0, 255.0) as u8
    };
    RgbColor::new(blend(a.r, b.r), blend(a.g, b.g), blend(a.b, b.b))
}

/// Paints the full-screen tonal canvas background in `Expressive` mode (no-op in `Classic`).
pub(crate) fn fill_canvas(frame: &mut Frame, area: Rect, tokens: &UiTokens) {
    if let Some(bg) = tokens.canvas_bg {
        frame.render_widget(Block::default().style(Style::default().bg(bg)), area);
    }
}

/// Builds a clean rounded card block on the canvas background (no rectangular title patches
/// or mismatched border cell backgrounds).
pub(crate) fn card_block_titled<'a>(
    title: &str,
    focused: bool,
    tokens: &UiTokens,
    text_muted: Color,
) -> Block<'a> {
    let border_fg = if focused {
        tokens.border_active
    } else {
        tokens.border_quiet
    };

    if tokens.is_expressive {
        let trimmed = title.trim();
        let mut base_style = Style::default();
        let mut border_style = Style::default().fg(border_fg);
        if let Some(bg) = tokens.canvas_bg {
            base_style = base_style.bg(bg);
            border_style = border_style.bg(bg);
        }

        let title_line = if focused {
            let mut style = Style::default()
                .fg(tokens.border_active)
                .add_modifier(Modifier::BOLD);
            if let Some(bg) = tokens.canvas_bg {
                style = style.bg(bg);
            }
            Line::from(Span::styled(format!(" ● {trimmed} "), style))
        } else {
            let mut style = Style::default().fg(text_muted);
            if let Some(bg) = tokens.canvas_bg {
                style = style.bg(bg);
            }
            Line::from(Span::styled(format!(" {trimmed} "), style))
        };

        Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .style(base_style)
            .border_style(border_style)
            .title(title_line)
    } else {
        Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(border_fg))
            .title(title.to_string())
    }
}

/// Formats a `[Key] Label` hint string into clean typographic `Key Label · ...` spans
/// for `Expressive` mode, preserving the original bracketed string in `Classic` mode.
pub(crate) fn modal_hint_line<'a>(
    hint: &'a str,
    tokens: &UiTokens,
    key_color: Color,
    label_color: Color,
    dim_color: Color,
    classic_style: Style,
) -> Line<'a> {
    if !tokens.is_expressive {
        return Line::from(Span::styled(hint, classic_style));
    }

    let key_style = Style::default().fg(key_color).add_modifier(Modifier::BOLD);
    let label_style = Style::default().fg(label_color);
    let sep_style = Style::default().fg(dim_color);

    let mut spans = Vec::new();
    let mut rest = hint;
    let mut parsed_any = false;
    while let Some(open_idx) = rest.find('[') {
        let after_open = &rest[open_idx + 1..];
        let Some(close_idx) = after_open.find(']') else {
            break;
        };
        let key = after_open[..close_idx].trim();
        let after_close = &after_open[close_idx + 1..];
        let next_open = after_close.find('[').unwrap_or(after_close.len());
        let label = after_close[..next_open].trim();

        if parsed_any {
            spans.push(Span::styled(" · ", sep_style));
        }
        parsed_any = true;
        spans.push(Span::styled(key, key_style));
        if !label.is_empty() {
            spans.push(Span::raw(" "));
            spans.push(Span::styled(label, label_style));
        }
        rest = &after_close[next_open..];
    }

    if !parsed_any {
        return Line::from(Span::styled(hint, label_style));
    }
    Line::from(spans)
}

/// Returns a short display label for the selected wallpaper backend.
#[must_use]
pub(super) fn backend_short_label(backend: WallpaperBackend, t: &Translations) -> &str {
    match backend {
        WallpaperBackend::Auto => t.tui.settings_val_auto,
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
        WallpaperBackend::Manual => t.wizard.backend_manual,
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
