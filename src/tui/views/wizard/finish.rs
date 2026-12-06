//! Wizard step 4: configuration summary, backup preference, and finish confirmation.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph},
};

use crate::config::{DisplayServer, FontMode, Language, TuiTheme, WallpaperBackend};
use crate::core::SchemeVariant;
use crate::i18n::Translations;
use crate::tui::app::{AppState, WizardState};

use super::{radio_option_line, scroll_for_cursor, summary_item_line};

pub(super) fn render_step_finish(
    frame: &mut Frame,
    area: Rect,
    wizard: &WizardState,
    t: &Translations,
    state: &AppState,
    primary_color: Color,
    secondary_color: Color,
) {
    let text_color = state.text_color();
    let text_muted = state.text_muted();
    let text_dim = state.text_dim();
    let path_color = if state.is_dark_mode() {
        Color::Rgb(255, 204, 102)
    } else if let Some(scheme) = state.active_scheme() {
        Color::from(scheme.tertiary)
    } else {
        Color::Rgb(180, 100, 20)
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(primary_color))
        .title(t.wizard_finish_title);

    let config_path = wizard.config_file_display.as_str();

    let lang_str = match wizard.config.language {
        Language::Ru => "Русский",
        Language::En => "English",
    };

    let theme_str = match wizard.config.tui_theme {
        TuiTheme::Dark => t.val_dark,
        TuiTheme::Light => t.val_light,
        TuiTheme::System => t.val_system,
    };

    let font_str = match wizard.config.font_mode {
        FontMode::Pixel => t.val_pixel_font,
        FontMode::Standard => t.val_standard_font,
    };

    let server_str = match wizard.config.display_server {
        DisplayServer::Wayland => "Wayland",
        DisplayServer::X11 => "X11",
    };

    let backend_str = match wizard.config.wallpaper_backend {
        WallpaperBackend::Auto => t.wizard_backend_auto,
        WallpaperBackend::Swww => "swww",
        WallpaperBackend::Hyprpaper => "hyprpaper",
        WallpaperBackend::Awww => "awww",
        WallpaperBackend::Wpaperd => "wpaperd",
        WallpaperBackend::Swaybg => "swaybg",
        WallpaperBackend::Gnome => "GNOME",
        WallpaperBackend::Kde => "KDE Plasma",
        WallpaperBackend::Feh => "feh",
        WallpaperBackend::Nitrogen => "nitrogen",
        WallpaperBackend::Manual => t.wizard_backend_manual,
    };

    let programs_str = if wizard.config.enabled_programs.is_empty() {
        t.wizard_summary_programs_empty.to_string()
    } else {
        format!(
            "{} {} ({})",
            wizard.config.enabled_programs.len(),
            t.wizard_summary_programs_count,
            wizard.config.enabled_programs.join(", ")
        )
    };

    let backup_options = [(t.wizard_backup_clean, false), (t.wizard_backup_safe, true)];

    let contrast_str = format!("{:+.2}", wizard.config.contrast_level);

    let val_bold = Style::default().fg(text_color).add_modifier(Modifier::BOLD);
    let mut lines = vec![
        Line::from(vec![
            Span::raw("   ── "),
            Span::styled(
                t.wizard_summary_sec,
                Style::default()
                    .fg(secondary_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                " ──────────────────────────",
                Style::default()
                    .fg(secondary_color)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        summary_item_line(t.wizard_summary_lang, lang_str, val_bold, text_muted),
        summary_item_line(t.wizard_summary_theme, theme_str, val_bold, text_muted),
        summary_item_line(t.wizard_summary_font, font_str, val_bold, text_muted),
        summary_item_line(t.wizard_summary_server, server_str, val_bold, text_muted),
        summary_item_line(t.wizard_summary_backend, backend_str, val_bold, text_muted),
    ];

    if let Some(ref preset) = wizard.config.preset {
        lines.push(summary_item_line(
            t.preset_source,
            preset.as_str(),
            val_bold,
            text_muted,
        ));
    } else {
        if wizard.config.scheme_variant != SchemeVariant::default() {
            lines.push(summary_item_line(
                t.theme_row_variant,
                wizard.config.scheme_variant.as_str(),
                val_bold,
                text_muted,
            ));
        }
        if wizard.config.contrast_level.abs() >= 0.005 {
            lines.push(summary_item_line(
                t.theme_row_contrast,
                &contrast_str,
                val_bold,
                text_muted,
            ));
        }
    }

    lines.push(summary_item_line(
        t.wizard_summary_programs,
        &programs_str,
        val_bold,
        text_muted,
    ));
    lines.push(summary_item_line(
        t.wizard_summary_config_path,
        config_path,
        Style::default().fg(path_color),
        text_muted,
    ));
    lines.push(Line::raw(""));
    lines.push(Line::from(vec![
        Span::raw("   ── "),
        Span::styled(
            t.wizard_backup_sec,
            Style::default()
                .fg(secondary_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            " ──────────────────",
            Style::default()
                .fg(secondary_color)
                .add_modifier(Modifier::BOLD),
        ),
    ]));

    let backup_first_row = lines.len() as u16;

    for (idx, (label, is_backup_enabled)) in backup_options.into_iter().enumerate() {
        lines.push(radio_option_line(
            label,
            Vec::new(),
            wizard.selected_idx == idx,
            wizard.config.create_backups == is_backup_enabled,
            primary_color,
            text_color,
            text_muted,
            text_dim,
        ));
    }

    lines.push(Line::raw(""));

    #[cfg(feature = "registry")]
    {
        if !wizard.pending_downloads.is_empty() {
            lines.push(Line::from(vec![
                Span::raw("      • "),
                Span::styled(t.wizard_pending_downloads, Style::default().fg(text_muted)),
                Span::raw(" "),
                Span::styled(
                    wizard.pending_downloads.join(", "),
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                ),
            ]));
            lines.push(Line::from(vec![
                Span::raw("        "),
                Span::styled(t.wizard_pending_warning, Style::default().fg(text_dim)),
            ]));
            lines.push(Line::raw(""));
        }
    }

    if let Some(ref msg) = state.status_message {
        let color = if state.status_is_error {
            Color::LightRed
        } else {
            Color::LightGreen
        };
        lines.push(Line::from(vec![
            Span::raw("      "),
            Span::styled(
                msg.as_str(),
                Style::default().fg(color).add_modifier(Modifier::BOLD),
            ),
        ]));
        lines.push(Line::raw(""));
    }

    let is_btn_cursor = wizard.selected_idx == 2;
    let btn_cursor = if is_btn_cursor { "   ➔  " } else { "      " };
    let unselected_btn_bg = if state.is_dark_mode() {
        Color::Rgb(50, 55, 60)
    } else {
        Color::Rgb(215, 220, 225)
    };

    let btn_fg = state
        .active_scheme()
        .map(|s| Color::from(s.on_primary))
        .unwrap_or(if state.is_dark_mode() {
            Color::Black
        } else {
            Color::White
        });

    let btn_style = if is_btn_cursor {
        Style::default()
            .fg(btn_fg)
            .bg(primary_color)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default()
            .fg(text_color)
            .bg(unselected_btn_bg)
            .add_modifier(Modifier::BOLD)
    };

    let btn_row = lines.len() as u16;
    lines.push(Line::from(vec![
        Span::styled(
            btn_cursor,
            Style::default()
                .fg(primary_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(t.wizard_finish_btn, btn_style),
        Span::raw(" "),
    ]));
    lines.push(Line::raw(""));
    lines.push(Line::from(vec![
        Span::raw("   "),
        Span::styled(t.wizard_finish_hint, Style::default().fg(text_dim)),
    ]));

    let finish_cursor_row = match wizard.selected_idx {
        0 => backup_first_row,
        1 => backup_first_row.saturating_add(1),
        _ => btn_row.saturating_add(1),
    };
    let scroll_y = scroll_for_cursor(area.height.saturating_sub(2), finish_cursor_row);
    frame.render_widget(
        Paragraph::new(lines).block(block).scroll((scroll_y, 0)),
        area,
    );
}
