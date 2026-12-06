//! Wizard step 2: display server, wallpaper backend, and primary monitor selection.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph},
};

use crate::config::{DisplayServer, WallpaperBackend};
use crate::i18n::Translations;
use crate::tui::app::{AppState, WizardState};

use super::{radio_option_line, scroll_for_cursor};

pub(super) fn render_step_environment(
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

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(primary_color))
        .title(t.wizard_env_title);

    let mut lines = vec![Line::from(vec![
        Span::raw("   ── "),
        Span::styled(
            t.wizard_server_sec,
            Style::default()
                .fg(secondary_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            " ─────────────────────────────────",
            Style::default()
                .fg(secondary_color)
                .add_modifier(Modifier::BOLD),
        ),
    ])];

    let server_options = [
        (t.wizard_server_wayland, DisplayServer::Wayland),
        (t.wizard_server_x11, DisplayServer::X11),
    ];

    for (idx, (label, server)) in server_options.into_iter().enumerate() {
        lines.push(radio_option_line(
            label,
            Vec::new(),
            wizard.selected_idx == idx,
            wizard.config.display_server == server,
            primary_color,
            text_color,
            text_muted,
            text_dim,
        ));
    }

    lines.push(Line::from(vec![
        Span::raw("   ── "),
        Span::styled(
            t.wizard_backend_sec,
            Style::default()
                .fg(secondary_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            " ────────────────────",
            Style::default()
                .fg(secondary_color)
                .add_modifier(Modifier::BOLD),
        ),
    ]));

    let backend_label = |b: WallpaperBackend| -> &'static str {
        match b {
            WallpaperBackend::Auto => t.wizard_backend_auto,
            WallpaperBackend::Swww => t.wizard_backend_swww,
            WallpaperBackend::Hyprpaper => t.wizard_backend_hyprpaper,
            WallpaperBackend::Awww => t.wizard_backend_awww,
            WallpaperBackend::Wpaperd => t.wizard_backend_wpaperd,
            WallpaperBackend::Swaybg => t.wizard_backend_swaybg,
            WallpaperBackend::Gnome => t.wizard_backend_gnome,
            WallpaperBackend::Kde => t.wizard_backend_kde,
            WallpaperBackend::Feh => t.wizard_backend_feh,
            WallpaperBackend::Nitrogen => t.wizard_backend_nitrogen,
            WallpaperBackend::Manual => t.wizard_backend_manual,
        }
    };

    let supported_backends = wizard.config.display_server.supported_backends();

    if supported_backends.is_empty() {
        lines.push(Line::raw(""));
        lines.push(Line::from(vec![
            Span::raw("   "),
            Span::styled(
                t.wizard_no_backends_notice,
                Style::default().fg(Color::Yellow),
            ),
        ]));
    } else {
        for (offset, &backend) in supported_backends.iter().enumerate() {
            let label = backend_label(backend);
            let idx = 2 + offset;
            let extra = if backend == WallpaperBackend::Manual {
                if let Some(ref p) = wizard.config.manual_wallpaper_path {
                    vec![Span::raw(" ("), Span::raw(p.as_str()), Span::raw(")")]
                } else {
                    vec![Span::raw(" — [w]")]
                }
            } else {
                Vec::new()
            };

            lines.push(radio_option_line(
                label,
                extra,
                wizard.selected_idx == idx,
                wizard.config.wallpaper_backend == backend,
                primary_color,
                text_color,
                text_muted,
                text_dim,
            ));
        }
    }

    let env_cursor_row = if wizard.selected_idx < 2 {
        1u16.saturating_add(wizard.selected_idx as u16)
    } else {
        2u16.saturating_add(wizard.selected_idx as u16)
    };
    let scroll_y = scroll_for_cursor(area.height.saturating_sub(2), env_cursor_row);
    frame.render_widget(
        Paragraph::new(lines).block(block).scroll((scroll_y, 0)),
        area,
    );
}

pub(super) fn render_step_monitors(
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

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(primary_color))
        .title(t.wizard_monitors_title);

    let mut lines = vec![
        Line::raw(""),
        Line::from(vec![
            Span::raw("   ── "),
            Span::styled(
                t.wizard_monitors_sec,
                Style::default()
                    .fg(secondary_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                " ─────────────────────────────────",
                Style::default()
                    .fg(secondary_color)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::raw(""),
        Line::from(vec![
            Span::raw("   "),
            Span::styled(t.wizard_monitors_desc, Style::default().fg(text_muted)),
            Span::raw(" "),
        ]),
        Line::raw(""),
    ];

    if let Some(ref monitors) = wizard.discovered_monitors {
        for (idx, (name, path)) in monitors.iter().enumerate() {
            let is_current_cursor = wizard.selected_idx == idx;
            let is_selected = wizard.config.primary_monitor.as_deref() == Some(name.as_str());

            let cursor_span = if is_current_cursor {
                Span::styled(
                    "   ➔  ",
                    Style::default()
                        .fg(primary_color)
                        .add_modifier(Modifier::BOLD),
                )
            } else {
                Span::styled("      ", Style::default())
            };

            let radio_span = if is_selected {
                Span::styled(
                    "[●] ",
                    Style::default()
                        .fg(primary_color)
                        .add_modifier(Modifier::BOLD),
                )
            } else {
                Span::styled("[ ] ", Style::default().fg(text_dim))
            };

            let name_style = if is_current_cursor {
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
            } else if is_selected {
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(text_color)
            };

            let path_str = path.to_string_lossy();

            lines.push(Line::from(vec![
                cursor_span,
                radio_span,
                Span::styled(name, name_style),
                Span::raw(" ("),
                Span::styled(path_str, Style::default().fg(text_muted)),
                Span::raw(")"),
            ]));
        }
    }

    let mon_cursor_row = 5u16.saturating_add(wizard.selected_idx as u16);
    let scroll_y = scroll_for_cursor(area.height.saturating_sub(2), mon_cursor_row);
    frame.render_widget(
        Paragraph::new(lines).block(block).scroll((scroll_y, 0)),
        area,
    );
}
