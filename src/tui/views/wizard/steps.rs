//! Step-by-step wizard screen renderers.

use super::{SPACES, radio_option_line, scroll_for_cursor, summary_item_line};
use crate::config::{DisplayServer, FontMode, Language, TuiTheme, WallpaperBackend};
use crate::i18n::Translations;
use crate::tui::app::{AppState, WizardState};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
};

pub(super) fn render_step_language(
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
        .border_style(Style::default().fg(primary_color))
        .title(t.wizard_lang_title);

    let options = [
        (t.wizard_lang_ru, Language::Ru),
        (t.wizard_lang_en, Language::En),
    ];

    let mut lines = vec![
        Line::raw(""),
        Line::from(vec![
            Span::raw("   "),
            Span::styled(
                t.wizard_lang_prompt,
                Style::default()
                    .fg(secondary_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
        ]),
        Line::raw(""),
    ];

    for (idx, (label, lang)) in options.into_iter().enumerate() {
        lines.push(radio_option_line(
            label,
            Vec::new(),
            wizard.selected_idx == idx,
            wizard.config.language == lang,
            primary_color,
            text_color,
            text_muted,
            text_dim,
        ));
        lines.push(Line::raw(""));
    }

    lines.push(Line::from(vec![
        Span::raw("   "),
        Span::styled(t.wizard_lang_hint, Style::default().fg(text_dim)),
    ]));

    let lang_cursor_row = 3u16.saturating_add((wizard.selected_idx as u16).saturating_mul(2));
    let scroll_y = scroll_for_cursor(area.height.saturating_sub(2), lang_cursor_row);
    frame.render_widget(
        Paragraph::new(lines).block(block).scroll((scroll_y, 0)),
        area,
    );
}

pub(super) fn render_step_appearance(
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
        .border_style(Style::default().fg(primary_color))
        .title(t.wizard_appearance_title);

    let mut lines = vec![
        Line::raw(""),
        Line::from(vec![
            Span::raw("   ── "),
            Span::styled(
                t.wizard_theme_sec,
                Style::default()
                    .fg(secondary_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                " ──────────────────────────────────",
                Style::default()
                    .fg(secondary_color)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::raw(""),
    ];

    let theme_options = [
        (t.wizard_theme_dark, TuiTheme::Dark),
        (t.wizard_theme_light, TuiTheme::Light),
        (t.wizard_theme_system, TuiTheme::System),
    ];

    for (idx, (label, theme)) in theme_options.into_iter().enumerate() {
        lines.push(radio_option_line(
            label,
            Vec::new(),
            wizard.selected_idx == idx,
            wizard.config.tui_theme == theme,
            primary_color,
            text_color,
            text_muted,
            text_dim,
        ));
    }

    lines.push(Line::raw(""));
    lines.push(Line::from(vec![
        Span::raw("   ── "),
        Span::styled(
            t.wizard_font_sec,
            Style::default()
                .fg(secondary_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            " ────────────────────────────────────────",
            Style::default()
                .fg(secondary_color)
                .add_modifier(Modifier::BOLD),
        ),
    ]));
    lines.push(Line::raw(""));

    let font_options = [
        (t.wizard_font_pixel, FontMode::Pixel),
        (t.wizard_font_standard, FontMode::Standard),
    ];

    for (offset, (label, mode)) in font_options.into_iter().enumerate() {
        let idx = 3 + offset;
        lines.push(radio_option_line(
            label,
            Vec::new(),
            wizard.selected_idx == idx,
            wizard.config.font_mode == mode,
            primary_color,
            text_color,
            text_muted,
            text_dim,
        ));
    }

    let app_cursor_row = if wizard.selected_idx < 3 {
        3u16.saturating_add(wizard.selected_idx as u16)
    } else {
        5u16.saturating_add(wizard.selected_idx as u16)
    };
    let scroll_y = scroll_for_cursor(area.height.saturating_sub(2), app_cursor_row);
    frame.render_widget(
        Paragraph::new(lines).block(block).scroll((scroll_y, 0)),
        area,
    );
}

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

pub(super) fn render_step_programs(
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
        .border_style(Style::default().fg(primary_color))
        .title(t.wizard_programs_title);

    let catalog = &wizard.catalog;

    let mut lines = vec![
        Line::raw(""),
        Line::from(vec![
            Span::raw("   "),
            Span::styled(
                t.wizard_programs_desc,
                Style::default()
                    .fg(secondary_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
        ]),
    ];

    #[cfg(feature = "registry")]
    if let Some(ref notice) = state.registry_notice {
        lines.push(Line::from(vec![
            Span::raw("   "),
            Span::styled(notice.as_str(), Style::default().fg(Color::Yellow)),
        ]));
    }
    lines.push(Line::raw(""));

    if catalog.is_empty() {
        lines.push(Line::from(vec![
            Span::raw("   "),
            Span::styled(t.programs_empty, Style::default().fg(text_muted)),
        ]));
    }

    for (idx, entry) in catalog.iter().enumerate() {
        let is_current_cursor = wizard.selected_idx == idx;
        let is_checked = wizard
            .config
            .enabled_programs
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&entry.id) || p.eq_ignore_ascii_case(&entry.name));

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

        #[cfg(feature = "registry")]
        let is_incompatible = matches!(
            entry.status,
            crate::registry::CatalogStatus::Available {
                compatible: false,
                ..
            }
        );
        #[cfg(not(feature = "registry"))]
        let is_incompatible = false;

        let check_span = if is_incompatible {
            Span::styled("[✕] ", Style::default().fg(Color::LightRed))
        } else if is_checked {
            Span::styled(
                "[✔] ",
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Span::styled("[ ] ", Style::default().fg(text_dim))
        };

        let name_style = if is_current_cursor {
            Style::default()
                .fg(text_color)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else if is_checked {
            Style::default().fg(text_color).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(text_dim)
        };

        let pad_len = 14usize
            .saturating_sub(entry.name.chars().count())
            .min(SPACES.len());
        let mut detail_spans: Vec<Span<'_>> = Vec::new();
        match &entry.status {
            #[cfg(feature = "registry")]
            crate::registry::CatalogStatus::Installed { repo, .. } => {
                detail_spans.push(Span::styled(
                    format!("[{repo}] "),
                    Style::default().fg(secondary_color),
                ));
                if let Some(ref p) = entry.output_path {
                    detail_spans.push(Span::styled(p.as_str(), Style::default().fg(text_muted)));
                }
            }
            #[cfg(feature = "registry")]
            crate::registry::CatalogStatus::Available {
                repo,
                compatible: true,
            } => {
                if is_checked {
                    detail_spans.push(Span::styled(
                        format!("[{} · {repo}]", t.wizard_prog_badge_download),
                        Style::default()
                            .fg(Color::LightGreen)
                            .add_modifier(Modifier::BOLD),
                    ));
                } else {
                    detail_spans.push(Span::styled(
                        format!("[↓ {repo}]"),
                        Style::default().fg(secondary_color),
                    ));
                }
                let desc = match state.config.language {
                    Language::Ru if !entry.description_ru.is_empty() => &entry.description_ru,
                    _ => &entry.description,
                };
                if !desc.is_empty() {
                    detail_spans.push(Span::styled(
                        format!(" {desc}"),
                        Style::default().fg(text_muted),
                    ));
                }
            }
            #[cfg(feature = "registry")]
            crate::registry::CatalogStatus::Available {
                repo,
                compatible: false,
            } => {
                detail_spans.push(Span::styled(
                    format!("[{repo}] {}", t.programs_badge_incompatible),
                    Style::default().fg(Color::LightRed),
                ));
            }
            crate::registry::CatalogStatus::LocalCustom => {
                detail_spans.push(Span::styled(
                    format!("{} ", t.programs_badge_local),
                    Style::default().fg(secondary_color),
                ));
                if let Some(ref p) = entry.output_path {
                    detail_spans.push(Span::styled(p.as_str(), Style::default().fg(text_muted)));
                }
            }
            #[cfg(not(feature = "registry"))]
            _ => {}
        }

        let mut row_spans = vec![
            cursor_span,
            check_span,
            Span::raw(" "),
            Span::styled(&entry.name, name_style),
            Span::raw(&SPACES[..pad_len]),
            Span::styled(" ➔  ", Style::default().fg(secondary_color)),
        ];
        row_spans.extend(detail_spans);
        lines.push(Line::from(row_spans));
    }

    #[cfg(feature = "registry")]
    let has_notice = state.registry_notice.is_some();
    #[cfg(not(feature = "registry"))]
    let has_notice = false;
    let base_row = if has_notice { 4u16 } else { 3u16 };
    let inner_height = area.height.saturating_sub(2);
    let cursor_row = base_row.saturating_add(wizard.selected_idx as u16);
    let scroll_y = scroll_for_cursor(inner_height, cursor_row);

    frame.render_widget(
        Paragraph::new(lines).block(block).scroll((scroll_y, 0)),
        area,
    );
}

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
        summary_item_line(
            t.wizard_summary_programs,
            &programs_str,
            val_bold,
            text_muted,
        ),
        summary_item_line(
            t.wizard_summary_config_path,
            config_path,
            Style::default().fg(path_color),
            text_muted,
        ),
        Line::raw(""),
        Line::from(vec![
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
        ]),
    ];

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
        0 => 10u16,
        1 => 11u16,
        _ => btn_row.saturating_add(1),
    };
    let scroll_y = scroll_for_cursor(area.height.saturating_sub(2), finish_cursor_row);
    frame.render_widget(
        Paragraph::new(lines).block(block).scroll((scroll_y, 0)),
        area,
    );
}
