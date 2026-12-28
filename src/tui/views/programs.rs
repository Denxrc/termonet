//! Step 3 (`3. Apps`): interactive application list and dynamic details panel.

#[cfg(feature = "registry")]
use ratatui::style::Color;
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Padding, Paragraph, Wrap},
};

use crate::i18n::get_translations;
use crate::registry::CatalogStatus;
use crate::tui::app::AppState;

/// Renders the Step 3 (`3. Apps`) view with responsive 2-column or stacked layout.
pub fn render_apps(frame: &mut Frame, area: Rect, state: &AppState) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let tokens = super::common::UiTokens::from_state(state);
    let (left, right) = if area.width >= 76 {
        if tokens.is_expressive && area.width >= 78 {
            let parts = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([
                    Constraint::Percentage(44),
                    Constraint::Length(1),
                    Constraint::Min(20),
                ])
                .split(area);
            (parts[0], parts[2])
        } else {
            let parts = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(44), Constraint::Percentage(56)])
                .split(area);
            (parts[0], parts[1])
        }
    } else {
        let parts = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(area);
        (parts[0], parts[1])
    };

    render_apps_list_card(frame, left, state);
    render_apps_details_card(frame, right, state);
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

    let tokens = super::common::UiTokens::from_state(state);
    let list_title = format!(" {} ({}/{}) ", t.tui.tab_apps, selected_count, total_count);
    let mut list_block = super::common::card_block_titled(&list_title, true, &tokens, text_muted);
    if tokens.is_expressive && area.height >= 10 && area.width >= 28 {
        list_block = list_block.padding(Padding::new(1, 1, 1, 1));
    }

    if state.programs.is_empty() {
        let empty = Paragraph::new(Line::from(vec![
            Span::raw("  "),
            Span::styled(t.tui.programs_empty, Style::default().fg(text_muted)),
        ]))
        .wrap(Wrap { trim: false })
        .block(list_block);
        frame.render_widget(empty, area);
        return;
    }

    let inner_height = list_block.inner(area).height;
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
                tokens.cursor_marker(),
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
                tokens.download_marker(),
                Style::default()
                    .fg(secondary_color)
                    .add_modifier(Modifier::BOLD),
            ),
            #[cfg(feature = "registry")]
            Some(CatalogStatus::Available {
                compatible: false, ..
            }) => Span::styled(
                tokens.incompat_marker(),
                Style::default().fg(Color::LightRed),
            ),
            _ if program.enabled => Span::styled(
                tokens.toggle_marker(true),
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            ),
            _ => Span::styled(tokens.toggle_marker(false), Style::default().fg(text_dim)),
        };

        let name_style = if is_cursor {
            if tokens.is_expressive {
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
                    .fg(text_color)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
            }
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
                        t.tui.programs_badge_edited,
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
                    t.tui.programs_badge_incompatible,
                    Style::default().fg(Color::LightRed),
                ));
            }
            Some(CatalogStatus::LocalCustom) => {
                row_spans.push(Span::raw(" "));
                row_spans.push(Span::styled(
                    t.tui.programs_badge_local,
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
    let cmd_color = super::common::accent_cmd_color(state);

    let tokens = super::common::UiTokens::from_state(state);
    let use_padding = tokens.is_expressive && area.height >= 10 && area.width >= 28;
    let Some(prog) = state.programs.get(state.selected_program_idx) else {
        let mut block =
            super::common::card_block_titled(t.tui.apps_details_title, false, &tokens, text_muted);
        if use_padding {
            block = block.padding(Padding::new(1, 1, 1, 1));
        }
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                Span::raw("  "),
                Span::styled(t.tui.apps_details_empty, Style::default().fg(text_muted)),
            ]))
            .wrap(Wrap { trim: false })
            .block(block),
            area,
        );
        return;
    };

    let details_title = format!(" {}: {} ", t.tui.apps_details_title.trim(), prog.name);
    let mut block = super::common::card_block_titled(&details_title, false, &tokens, text_muted);
    if use_padding {
        block = block.padding(Padding::new(1, 1, 1, 1));
    }

    let label_style = Style::default()
        .fg(secondary_color)
        .add_modifier(Modifier::BOLD);

    let mut lines: Vec<Line<'_>> = Vec::with_capacity(prog.extra_targets.len() + 10);

    // Status row
    let mut status_spans = vec![
        Span::raw(" "),
        Span::styled(t.tui.apps_details_status, label_style),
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
                t.tui.apps_status_installed,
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
                    t.tui.programs_badge_edited,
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
                t.tui.apps_status_available,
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
                t.tui.apps_status_incompatible,
                Style::default().fg(Color::LightRed),
            ));
            status_spans.push(Span::styled(
                format!(" [{repo}]"),
                Style::default().fg(text_dim),
            ));
        }
        Some(CatalogStatus::LocalCustom) | None => {
            status_spans.push(Span::styled(
                t.tui.apps_status_local,
                Style::default().fg(text_color),
            ));
        }
        #[cfg(not(feature = "registry"))]
        _ => {
            status_spans.push(Span::styled(
                t.tui.apps_status_local,
                Style::default().fg(text_color),
            ));
        }
    }
    lines.push(Line::from(status_spans));

    // Output path (hidden for not-yet-installed repository items, which carry only a repo badge)
    if !matches!(prog.catalog_status, Some(CatalogStatus::Available { .. })) {
        lines.push(Line::from(vec![
            Span::raw(" "),
            Span::styled(t.tui.apps_details_output, label_style),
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
            Span::styled(t.tui.apps_details_target, label_style),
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
            Span::styled(t.tui.apps_details_extra, label_style),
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
                tokens.toggle_marker(true),
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Span::styled(tokens.toggle_marker(false), Style::default().fg(text_dim))
        };
        let cmd_style = if hook_active {
            Style::default().fg(cmd_color)
        } else {
            Style::default().fg(text_dim)
        };
        lines.push(Line::from(vec![
            Span::raw(" "),
            Span::styled(t.tui.apps_details_hook, label_style),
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
            Span::styled(t.tui.apps_details_hook, label_style),
            Span::raw(" "),
            Span::styled(t.tui.apps_details_no_hook, Style::default().fg(text_dim)),
        ]));
    }

    // Compact contextual action hint
    lines.push(Line::raw(""));
    let key_style = Style::default()
        .fg(primary_color)
        .add_modifier(Modifier::BOLD);
    let hint_spans = if tokens.is_expressive {
        let sep_style = Style::default().fg(text_dim);
        #[allow(unused_mut)]
        let mut spans = vec![
            Span::raw(" "),
            Span::styled("Space", key_style),
            Span::raw(" "),
            Span::styled(t.tui.hint_space, Style::default().fg(text_muted)),
            Span::styled(" · ", sep_style),
            Span::styled("x", key_style),
            Span::raw(" "),
            Span::styled(t.tui.hint_hook, Style::default().fg(text_muted)),
        ];
        #[cfg(feature = "registry")]
        {
            spans.push(Span::styled(" · ", sep_style));
            spans.push(Span::styled("u", key_style));
            spans.push(Span::raw(" "));
            spans.push(Span::styled(
                t.tui.hint_update_rules,
                Style::default().fg(text_muted),
            ));
            spans.push(Span::styled(" · ", sep_style));
            spans.push(Span::styled("d", key_style));
            spans.push(Span::raw(" "));
            spans.push(Span::styled(
                t.tui.hint_remove_rule,
                Style::default().fg(text_muted),
            ));
        }
        spans
    } else {
        #[allow(unused_mut)]
        let mut spans = vec![
            Span::raw(" "),
            Span::styled("[Space]", key_style),
            Span::raw(" "),
            Span::styled(t.tui.hint_space, Style::default().fg(text_muted)),
            Span::raw("  "),
            Span::styled("[x]", key_style),
            Span::raw(" "),
            Span::styled(t.tui.hint_hook, Style::default().fg(text_muted)),
        ];
        #[cfg(feature = "registry")]
        {
            spans.push(Span::raw("  "));
            spans.push(Span::styled("[u]", key_style));
            spans.push(Span::raw(" "));
            spans.push(Span::styled(
                t.tui.hint_update_rules,
                Style::default().fg(text_muted),
            ));
            spans.push(Span::raw("  "));
            spans.push(Span::styled("[d]", key_style));
            spans.push(Span::raw(" "));
            spans.push(Span::styled(
                t.tui.hint_remove_rule,
                Style::default().fg(text_muted),
            ));
        }
        spans
    };
    lines.push(Line::from(hint_spans));

    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .block(block),
        area,
    );
}
