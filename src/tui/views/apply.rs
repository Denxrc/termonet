//! Step 4: Final generation confirmation, file writing, and service reloading.

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
};

use crate::i18n::get_translations;
use crate::tui::app::AppState;

/// Renders the Step 4 view (execution confirmation and write progress).
pub fn render_apply(frame: &mut Frame, area: Rect, state: &AppState) {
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

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(6), // Big Action Card (4 content lines + 2 border lines)
            Constraint::Min(6),    // List of programs to be updated
        ])
        .split(area);

    let btn_fg = state
        .active_scheme()
        .map(|s| Color::from(s.on_primary))
        .unwrap_or(if state.is_dark_mode() {
            Color::Black
        } else {
            Color::White
        });

    let status_fg = if state.status_is_error {
        if state.is_dark_mode() {
            Color::LightRed
        } else {
            Color::Rgb(180, 20, 20)
        }
    } else {
        text_color
    };

    // 1. Action Card
    let action_lines = vec![
        Line::raw(""),
        Line::from(vec![Span::styled(
            format!("   {}   ", t.apply_button),
            Style::default()
                .fg(btn_fg)
                .bg(primary_color)
                .add_modifier(Modifier::BOLD),
        )]),
        Line::raw(""),
        Line::from(vec![
            Span::styled(
                format!("{} ", t.apply_status),
                Style::default().fg(secondary_color),
            ),
            Span::styled(
                state.status_message.as_deref().unwrap_or(t.apply_ready),
                Style::default()
                    .fg(status_fg)
                    .add_modifier(Modifier::ITALIC),
            ),
        ]),
    ];
    let action_block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(primary_color))
        .title(t.apply_title);
    frame.render_widget(
        Paragraph::new(action_lines)
            .alignment(Alignment::Center)
            .block(action_block),
        chunks[0],
    );

    // 2. Summary of selected applications and hooks
    let mut summary_lines = vec![
        Line::from(vec![Span::styled(
            format!(" {} ", t.apply_files_heading),
            Style::default()
                .fg(secondary_color)
                .add_modifier(Modifier::BOLD),
        )]),
        Line::raw(""),
    ];

    let active_programs: Vec<_> = state.programs.iter().filter(|p| p.enabled).collect();
    if active_programs.is_empty() {
        summary_lines.push(Line::from(vec![Span::styled(
            format!("   {}", t.apply_no_programs),
            Style::default().fg(text_dim),
        )]));
    } else {
        for prog in &active_programs {
            summary_lines.push(Line::from(vec![
                Span::styled("   • ", Style::default().fg(primary_color)),
                Span::styled(
                    format!("{:<14}", prog.name),
                    Style::default().fg(text_color).add_modifier(Modifier::BOLD),
                ),
                Span::styled(" ➔  ", Style::default().fg(secondary_color)),
                Span::styled(&prog.output_path, Style::default().fg(text_muted)),
            ]));
        }
    }

    // List of reload hooks to be executed
    summary_lines.push(Line::raw(""));
    summary_lines.push(Line::from(vec![Span::styled(
        format!(" {} ", t.apply_hooks_heading),
        Style::default()
            .fg(secondary_color)
            .add_modifier(Modifier::BOLD),
    )]));
    summary_lines.push(Line::raw(""));

    let active_hooks: Vec<_> = state
        .programs
        .iter()
        .filter(|p| p.enabled && p.hook_enabled && p.reload_cmd.is_some())
        .collect();

    if active_hooks.is_empty() {
        summary_lines.push(Line::from(vec![Span::styled(
            format!("   {}", t.apply_no_hooks),
            Style::default().fg(text_dim),
        )]));
    } else {
        for prog in active_hooks {
            if let Some(cmd) = &prog.reload_cmd {
                summary_lines.push(Line::from(vec![
                    Span::styled("   • ", Style::default().fg(primary_color)),
                    Span::styled(
                        format!("{:<14}", prog.name),
                        Style::default().fg(text_color).add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(" ➔  ", Style::default().fg(secondary_color)),
                    Span::styled(cmd, Style::default().fg(cmd_color)),
                ]));
            }
        }
    }

    let inner_height = chunks[1].height.saturating_sub(2);
    let max_scroll = (summary_lines.len() as u16).saturating_sub(inner_height);
    let scroll_y = state.apply_scroll.min(max_scroll);

    let summary_block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(text_dim))
        .title(t.apply_summary);
    frame.render_widget(
        Paragraph::new(summary_lines)
            .block(summary_block)
            .scroll((scroll_y, 0)),
        chunks[1],
    );
}
