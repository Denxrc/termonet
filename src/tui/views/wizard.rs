//! First-run interactive setup wizard view.

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
};

use crate::config::{DisplayServer, FontMode, Language, TuiTheme, WallpaperBackend};
use crate::i18n::get_translations;
use crate::tui::app::{AppState, EnvSubStep, WizardStep};
use crate::tui::font::PixelFont;

const SPACES: &str = "                          ";

fn scroll_for_cursor(inner_height: u16, cursor_row: u16) -> u16 {
    if inner_height > 0 && cursor_row >= inner_height {
        cursor_row.saturating_add(1).saturating_sub(inner_height)
    } else {
        0
    }
}

fn summary_item_line<'a>(
    label: &'static str,
    val: &'a str,
    val_style: Style,
    text_muted: Color,
) -> Line<'a> {
    let pad_len = 26usize
        .saturating_sub(label.chars().count())
        .min(SPACES.len());
    Line::from(vec![
        Span::styled("      • ", Style::default().fg(text_muted)),
        Span::styled(label, Style::default().fg(text_muted)),
        Span::raw(&SPACES[..pad_len]),
        Span::styled(val, val_style),
    ])
}

#[allow(clippy::too_many_arguments)]
fn radio_option_line<'a>(
    label: &'a str,
    extra_spans: Vec<Span<'a>>,
    is_current_cursor: bool,
    is_selected: bool,
    primary_color: Color,
    text_color: Color,
    text_muted: Color,
    text_dim: Color,
) -> Line<'a> {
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

    let label_style = if is_current_cursor {
        Style::default()
            .fg(text_color)
            .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
    } else if is_selected {
        Style::default().fg(text_color).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(text_muted)
    };

    let mut spans = vec![cursor_span, radio_span, Span::styled(label, label_style)];
    for extra in extra_spans {
        spans.push(Span::styled(extra.content, label_style));
    }
    Line::from(spans)
}

/// Renders the complete First-Run Wizard interface.
pub fn render_wizard(frame: &mut Frame, area: Rect, state: &AppState) {
    let t = get_translations(state.config.language);

    let (primary_color, secondary_color) = state.ui_colors();
    let text_muted = state.text_muted();

    let use_pixel =
        area.height >= 24 && area.width >= 50 && state.config.font_mode == FontMode::Pixel;
    let header_height = if use_pixel { 6 } else { 3 };

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(header_height), // Header with logo & wizard steps
            Constraint::Min(12),               // Active wizard step content
            Constraint::Length(1),             // Bottom footer with key hints
        ])
        .split(area);

    // 1. Header (Logo + Wizard Step Navigation)
    render_wizard_header(frame, chunks[0], state, use_pixel);

    // 2. Main Step Card
    render_wizard_body(frame, chunks[1], state, primary_color, secondary_color);

    // 3. Footer Bar
    let is_opened_from_main = state
        .wizard_state
        .as_ref()
        .map(|w| w.opened_from_main)
        .unwrap_or(false);

    let mut footer_spans = vec![
        Span::styled(
            " [← / →] ",
            Style::default()
                .fg(primary_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(t.hint_steps_nav, Style::default().fg(text_muted)),
        Span::raw("  "),
        Span::styled(
            " [1-5] ",
            Style::default()
                .fg(primary_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(t.hint_jump, Style::default().fg(text_muted)),
        Span::raw("  "),
        Span::styled(
            " [↑/↓] ",
            Style::default()
                .fg(primary_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(t.hint_select, Style::default().fg(text_muted)),
        Span::raw("  "),
        Span::styled(
            " [Space/Enter] ",
            Style::default()
                .fg(primary_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(t.hint_choose, Style::default().fg(text_muted)),
        Span::raw("  "),
    ];

    if is_opened_from_main {
        footer_spans.push(Span::styled(
            " [Esc] ",
            Style::default()
                .fg(secondary_color)
                .add_modifier(Modifier::BOLD),
        ));
        footer_spans.push(Span::styled(t.hint_cancel, Style::default().fg(text_muted)));
        footer_spans.push(Span::raw("  "));
        footer_spans.push(Span::styled(
            " [q] ",
            Style::default()
                .fg(secondary_color)
                .add_modifier(Modifier::BOLD),
        ));
        footer_spans.push(Span::styled(t.hint_quit, Style::default().fg(text_muted)));
    } else {
        footer_spans.push(Span::styled(
            " [q/Esc] ",
            Style::default()
                .fg(secondary_color)
                .add_modifier(Modifier::BOLD),
        ));
        footer_spans.push(Span::styled(t.hint_quit, Style::default().fg(text_muted)));
    }

    frame.render_widget(
        Paragraph::new(Line::from(footer_spans)).alignment(Alignment::Center),
        chunks[2],
    );

    // 4. Render wallpaper input modal or install confirm modal over wizard if active
    if state.wallpaper_input.is_some() {
        crate::tui::views::palette::render_wallpaper_input_modal(frame, area, state);
    }
    #[cfg(feature = "registry")]
    if state.confirm_modal.is_some() {
        crate::tui::views::programs::render_confirm_modal(frame, area, state);
    }
}

fn render_wizard_header(frame: &mut Frame, area: Rect, state: &AppState, use_pixel: bool) {
    let t = get_translations(state.config.language);
    let active_step = state
        .wizard_state
        .as_ref()
        .map(|w| w.step)
        .unwrap_or_default();
    let (primary_color, secondary_color) = state.ui_colors();
    let text_color = state.text_color();

    if use_pixel {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3), // Pixel Logo
                Constraint::Length(1), // Subtitle
                Constraint::Length(2), // Step breadcrumbs
            ])
            .split(area);

        let pixel_lines = PixelFont::termonet_banner(
            Style::default()
                .fg(primary_color)
                .add_modifier(Modifier::BOLD),
        );
        frame.render_widget(
            Paragraph::new(pixel_lines.as_slice()).alignment(Alignment::Center),
            chunks[0],
        );

        let subtitle = Line::from(vec![Span::styled(
            t.wizard_title,
            Style::default()
                .fg(secondary_color)
                .add_modifier(Modifier::BOLD),
        )]);
        frame.render_widget(
            Paragraph::new(subtitle).alignment(Alignment::Center),
            chunks[1],
        );

        render_step_pills(frame, chunks[2], active_step, state);
    } else {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(1), // Title line
                Constraint::Length(2), // Step breadcrumbs
            ])
            .split(area);

        let title = Line::from(vec![
            Span::styled(
                "TERMONET ",
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled("• ", Style::default().fg(secondary_color)),
            Span::styled(t.wizard_title, Style::default().fg(text_color)),
        ]);
        frame.render_widget(
            Paragraph::new(title).alignment(Alignment::Center),
            chunks[0],
        );

        render_step_pills(frame, chunks[1], active_step, state);
    }
}

fn render_step_pills(frame: &mut Frame, area: Rect, active_step: WizardStep, state: &AppState) {
    let t = get_translations(state.config.language);
    let (primary_color, _) = state.ui_colors();
    let text_muted = state.text_muted();
    let text_dim = state.text_dim();

    let is_monitors_substep = state.wizard_state.as_ref().is_some_and(|w| {
        w.step == WizardStep::Environment && w.env_substep == EnvSubStep::Monitors
    });

    let env_label = if is_monitors_substep {
        format!("{}{}", t.wizard_step_env, t.wizard_step_monitors_tag)
    } else {
        t.wizard_step_env.to_string()
    };

    let steps = [
        (WizardStep::Language, t.wizard_step_lang.to_string()),
        (WizardStep::Appearance, t.wizard_step_appearance.to_string()),
        (WizardStep::Environment, env_label),
        (WizardStep::Programs, t.wizard_step_programs.to_string()),
        (WizardStep::Finish, t.wizard_step_finish.to_string()),
    ];

    let mut spans = Vec::new();
    for (i, (step, label)) in steps.into_iter().enumerate() {
        if i > 0 {
            spans.push(Span::styled("  ➔  ", Style::default().fg(text_dim)));
        }

        if step == active_step {
            spans.push(Span::styled(
                label,
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
            ));
        } else {
            spans.push(Span::styled(label, Style::default().fg(text_muted)));
        }
    }

    frame.render_widget(
        Paragraph::new(Line::from(spans)).alignment(Alignment::Center),
        area,
    );
}

fn render_wizard_body(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    primary_color: Color,
    secondary_color: Color,
) {
    let Some(wizard) = &state.wizard_state else {
        return;
    };
    let t = get_translations(state.config.language);

    match wizard.step {
        WizardStep::Language => render_step_language(
            frame,
            area,
            wizard,
            t,
            state,
            primary_color,
            secondary_color,
        ),
        WizardStep::Appearance => render_step_appearance(
            frame,
            area,
            wizard,
            t,
            state,
            primary_color,
            secondary_color,
        ),
        WizardStep::Environment => match wizard.env_substep {
            EnvSubStep::ServerAndBackend => render_step_environment(
                frame,
                area,
                wizard,
                t,
                state,
                primary_color,
                secondary_color,
            ),
            EnvSubStep::Monitors => render_step_monitors(
                frame,
                area,
                wizard,
                t,
                state,
                primary_color,
                secondary_color,
            ),
        },
        WizardStep::Programs => render_step_programs(
            frame,
            area,
            wizard,
            t,
            state,
            primary_color,
            secondary_color,
        ),
        WizardStep::Finish => render_step_finish(
            frame,
            area,
            wizard,
            t,
            state,
            primary_color,
            secondary_color,
        ),
    }
}

fn render_step_language(
    frame: &mut Frame,
    area: Rect,
    wizard: &crate::tui::app::WizardState,
    t: &crate::i18n::Translations,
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

fn render_step_appearance(
    frame: &mut Frame,
    area: Rect,
    wizard: &crate::tui::app::WizardState,
    t: &crate::i18n::Translations,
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

fn render_step_environment(
    frame: &mut Frame,
    area: Rect,
    wizard: &crate::tui::app::WizardState,
    t: &crate::i18n::Translations,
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

fn render_step_monitors(
    frame: &mut Frame,
    area: Rect,
    wizard: &crate::tui::app::WizardState,
    t: &crate::i18n::Translations,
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

fn render_step_programs(
    frame: &mut Frame,
    area: Rect,
    wizard: &crate::tui::app::WizardState,
    t: &crate::i18n::Translations,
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

fn render_step_finish(
    frame: &mut Frame,
    area: Rect,
    wizard: &crate::tui::app::WizardState,
    t: &crate::i18n::Translations,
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
