//! Step 3 (`3. Apps`): interactive application list and dynamic details panel.

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph, Wrap},
};

use crate::i18n::get_translations;
use crate::registry::CatalogStatus;
use crate::tui::app::AppState;

/// Renders the Step 3 (`3. Apps`) view with responsive 2-column or stacked layout.
pub fn render_apps(frame: &mut Frame, area: Rect, state: &AppState) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let chunks = if area.width >= 76 {
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(44), Constraint::Percentage(56)])
            .split(area)
    } else {
        Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(area)
    };

    render_apps_list_card(frame, chunks[0], state);
    render_apps_details_card(frame, chunks[1], state);
}

fn render_apps_list_card(frame: &mut Frame, area: Rect, state: &AppState) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let t = get_translations(state.config.language);
    let (primary_color, secondary_color) = state.ui_colors();
    let text_color = state.text_color();
    let text_muted = state.text_muted();
    let text_dim = state.text_dim();

    let selected_count = state.programs.iter().filter(|p| p.enabled).count();
    let total_count = state.programs.len();

    let list_block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(primary_color))
        .title(format!(
            " {} ({}/{}) ",
            t.tab_apps, selected_count, total_count
        ));

    if state.programs.is_empty() {
        let empty = Paragraph::new(Line::from(vec![
            Span::raw("  "),
            Span::styled(t.programs_empty, Style::default().fg(text_muted)),
        ]))
        .wrap(Wrap { trim: false })
        .block(list_block);
        frame.render_widget(empty, area);
        return;
    }

    let inner_height = area.height.saturating_sub(2);
    let cursor_row = state.selected_program_idx as u16;
    let scroll_y = if inner_height > 0 && cursor_row >= inner_height {
        cursor_row.saturating_add(1).saturating_sub(inner_height)
    } else {
        0
    };

    let first_idx = (scroll_y as usize).min(state.programs.len());
    let visible_items = (inner_height as usize).saturating_add(1);
    let end_idx = first_idx
        .saturating_add(visible_items)
        .min(state.programs.len());

    let mut lines = Vec::with_capacity(end_idx.saturating_sub(first_idx));
    for (idx, program) in state.programs[first_idx..end_idx]
        .iter()
        .enumerate()
        .map(|(off, p)| (first_idx + off, p))
    {
        let is_cursor = idx == state.selected_program_idx;

        let cursor_marker = if is_cursor {
            Span::styled(
                " ➔ ",
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Span::raw("   ")
        };

        let checkbox = match &program.catalog_status {
            #[cfg(feature = "registry")]
            Some(CatalogStatus::Available {
                compatible: true, ..
            }) => Span::styled(
                "[↓] ",
                Style::default()
                    .fg(secondary_color)
                    .add_modifier(Modifier::BOLD),
            ),
            #[cfg(feature = "registry")]
            Some(CatalogStatus::Available {
                compatible: false, ..
            }) => Span::styled("[!] ", Style::default().fg(Color::LightRed)),
            _ if program.enabled => Span::styled(
                "[x] ",
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            ),
            _ => Span::styled("[ ] ", Style::default().fg(text_dim)),
        };

        let name_style = if is_cursor {
            Style::default()
                .fg(text_color)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        } else if program.enabled {
            Style::default().fg(text_color)
        } else {
            Style::default().fg(text_dim)
        };

        let mut row_spans = vec![
            cursor_marker,
            checkbox,
            Span::styled(&program.name, name_style),
        ];

        match &program.catalog_status {
            #[cfg(feature = "registry")]
            Some(CatalogStatus::Installed {
                update_available,
                locally_modified,
                ..
            }) => {
                if let Some((rv, tv)) = update_available {
                    let badge_text = if *tv == 0 {
                        format!(" [↑ v{rv}]")
                    } else {
                        format!(" [↑ v{rv}/t{tv}]")
                    };
                    row_spans.push(Span::styled(
                        badge_text,
                        Style::default()
                            .fg(Color::LightGreen)
                            .add_modifier(Modifier::BOLD),
                    ));
                }
                if *locally_modified {
                    row_spans.push(Span::raw(" "));
                    row_spans.push(Span::styled(
                        t.programs_badge_edited,
                        Style::default().fg(Color::Yellow),
                    ));
                }
            }
            #[cfg(feature = "registry")]
            Some(CatalogStatus::Available {
                compatible: false, ..
            }) => {
                row_spans.push(Span::raw(" "));
                row_spans.push(Span::styled(
                    t.programs_badge_incompatible,
                    Style::default().fg(Color::LightRed),
                ));
            }
            Some(CatalogStatus::LocalCustom) => {
                row_spans.push(Span::raw(" "));
                row_spans.push(Span::styled(
                    t.programs_badge_local,
                    Style::default().fg(secondary_color),
                ));
            }
            _ => {}
        }

        lines.push(Line::from(row_spans));
    }

    frame.render_widget(Paragraph::new(lines).block(list_block), area);
}

fn render_apps_details_card(frame: &mut Frame, area: Rect, state: &AppState) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let t = get_translations(state.config.language);
    let (primary_color, secondary_color) = state.ui_colors();
    let text_color = state.text_color();
    let text_muted = state.text_muted();
    let text_dim = state.text_dim();
    let cmd_color = if state.is_dark_mode() {
        Color::Rgb(255, 204, 102)
    } else if let Some(scheme) = state.active_scheme() {
        Color::from(scheme.tertiary)
    } else {
        Color::Rgb(180, 100, 20)
    };

    let Some(prog) = state.programs.get(state.selected_program_idx) else {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(Style::default().fg(secondary_color))
            .title(t.apps_details_title);
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::raw("  "),
                Span::styled(t.apps_details_empty, Style::default().fg(text_muted)),
            ]))
            .wrap(Wrap { trim: false })
            .block(block),
            area,
        );
        return;
    };

    let details_title = format!(" {}: {} ", t.apps_details_title.trim(), prog.name);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(secondary_color))
        .title(details_title);

    let label_style = Style::default()
        .fg(secondary_color)
        .add_modifier(Modifier::BOLD);

    let mut lines: Vec<Line<'_>> = Vec::with_capacity(prog.extra_targets.len() + 10);

    // Status row
    let mut status_spans = vec![
        Span::raw(" "),
        Span::styled(t.apps_details_status, label_style),
        Span::raw(" "),
    ];
    match &prog.catalog_status {
        #[cfg(feature = "registry")]
        Some(CatalogStatus::Installed {
            repo,
            update_available,
            locally_modified,
            ..
        }) => {
            status_spans.push(Span::styled(
                t.apps_status_installed,
                Style::default().fg(text_color).add_modifier(Modifier::BOLD),
            ));
            status_spans.push(Span::styled(
                format!(" [{repo}]"),
                Style::default().fg(secondary_color),
            ));
            if let Some((rv, tv)) = update_available {
                let badge_text = if *tv == 0 {
                    format!(" [↑ v{rv}]")
                } else {
                    format!(" [↑ v{rv}/t{tv}]")
                };
                status_spans.push(Span::styled(
                    badge_text,
                    Style::default()
                        .fg(Color::LightGreen)
                        .add_modifier(Modifier::BOLD),
                ));
            }
            if *locally_modified {
                status_spans.push(Span::raw(" "));
                status_spans.push(Span::styled(
                    t.programs_badge_edited,
                    Style::default().fg(Color::Yellow),
                ));
            }
        }
        #[cfg(feature = "registry")]
        Some(CatalogStatus::Available {
            repo,
            compatible: true,
        }) => {
            status_spans.push(Span::styled(
                t.apps_status_available,
                Style::default().fg(secondary_color),
            ));
            status_spans.push(Span::styled(
                format!(" [{repo}]"),
                Style::default().fg(text_muted),
            ));
        }
        #[cfg(feature = "registry")]
        Some(CatalogStatus::Available {
            repo,
            compatible: false,
        }) => {
            status_spans.push(Span::styled(
                t.apps_status_incompatible,
                Style::default().fg(Color::LightRed),
            ));
            status_spans.push(Span::styled(
                format!(" [{repo}]"),
                Style::default().fg(text_dim),
            ));
        }
        Some(CatalogStatus::LocalCustom) | None => {
            status_spans.push(Span::styled(
                t.apps_status_local,
                Style::default().fg(text_color),
            ));
        }
        #[cfg(not(feature = "registry"))]
        _ => {
            status_spans.push(Span::styled(
                t.apps_status_local,
                Style::default().fg(text_color),
            ));
        }
    }
    lines.push(Line::from(status_spans));

    // Output path (hidden for not-yet-installed repository items, which carry only a repo badge)
    if !matches!(prog.catalog_status, Some(CatalogStatus::Available { .. })) {
        lines.push(Line::from(vec![
            Span::raw(" "),
            Span::styled(t.apps_details_output, label_style),
            Span::raw(" "),
            Span::styled(prog.output_path.as_str(), Style::default().fg(text_color)),
        ]));
    }

    // Target config path (if defined on rule)
    if let Some(target_config) = prog
        .rule
        .as_ref()
        .and_then(|rule| rule.target_config.as_ref())
    {
        lines.push(Line::from(vec![
            Span::raw(" "),
            Span::styled(t.apps_details_target, label_style),
            Span::raw(" "),
            Span::styled(
                target_config.to_string_lossy().into_owned(),
                Style::default().fg(text_muted),
            ),
        ]));
    }

    // Extra [[files]] and [[patches]] entries
    if !prog.extra_targets.is_empty() {
        lines.push(Line::raw(""));
        lines.push(Line::from(vec![
            Span::raw(" "),
            Span::styled(t.apps_details_extra, label_style),
        ]));
        for extra in &prog.extra_targets {
            lines.push(Line::from(vec![
                Span::styled("   ↳ ", Style::default().fg(secondary_color)),
                Span::styled(extra.as_str(), Style::default().fg(text_muted)),
            ]));
        }
    }

    // Reload Hook section
    lines.push(Line::raw(""));
    if let Some(ref cmd) = prog.reload_cmd {
        let hook_active = prog.enabled && prog.hook_enabled;
        let hook_box = if hook_active {
            Span::styled(
                "[x] ",
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Span::styled("[ ] ", Style::default().fg(text_dim))
        };
        let cmd_style = if hook_active {
            Style::default().fg(cmd_color)
        } else {
            Style::default().fg(text_dim)
        };
        lines.push(Line::from(vec![
            Span::raw(" "),
            Span::styled(t.apps_details_hook, label_style),
            Span::raw(" "),
            hook_box,
            Span::styled(cmd.as_str(), cmd_style),
        ]));
        if let Some(ref desc) = prog.reload_desc {
            lines.push(Line::from(vec![
                Span::raw("   "),
                Span::styled(desc.as_str(), Style::default().fg(text_muted)),
            ]));
        }
    } else {
        lines.push(Line::from(vec![
            Span::raw(" "),
            Span::styled(t.apps_details_hook, label_style),
            Span::raw(" "),
            Span::styled(t.apps_details_no_hook, Style::default().fg(text_dim)),
        ]));
    }

    // Compact contextual action hint
    lines.push(Line::raw(""));
    let key_style = Style::default()
        .fg(primary_color)
        .add_modifier(Modifier::BOLD);
    #[allow(unused_mut)]
    let mut hint_spans = vec![
        Span::raw(" "),
        Span::styled("[Space]", key_style),
        Span::raw(" "),
        Span::styled(t.hint_space, Style::default().fg(text_muted)),
        Span::raw("  "),
        Span::styled("[x]", key_style),
        Span::raw(" "),
        Span::styled(t.hint_hook, Style::default().fg(text_muted)),
    ];
    #[cfg(feature = "registry")]
    {
        hint_spans.push(Span::raw("  "));
        hint_spans.push(Span::styled("[u]", key_style));
        hint_spans.push(Span::raw(" "));
        hint_spans.push(Span::styled(
            t.hint_update_rules,
            Style::default().fg(text_muted),
        ));
        hint_spans.push(Span::raw("  "));
        hint_spans.push(Span::styled("[d]", key_style));
        hint_spans.push(Span::raw(" "));
        hint_spans.push(Span::styled(
            t.hint_remove_rule,
            Style::default().fg(text_muted),
        ));
    }
    lines.push(Line::from(hint_spans));

    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .block(block),
        area,
    );
}
