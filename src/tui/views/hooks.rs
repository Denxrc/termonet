//! Step 3: Dynamic application reload hooks based on enabled programs.

use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
};

use crate::i18n::get_translations;
use crate::tui::app::AppState;

const SPACES_14: &str = "              ";
const SPACES_34: &str = "                                  ";

/// Renders the Step 3 view (dynamic reload hooks for selected applications).
pub fn render_hooks(frame: &mut Frame, area: Rect, state: &AppState) {
    let t = get_translations(state.config.language);

    let (primary_color, secondary_color) = state.ui_colors();
    let text_color = state.text_color();
    let text_dim = state.text_dim();
    let cmd_color = if state.is_dark_mode() {
        Color::Cyan
    } else if let Some(scheme) = state.active_scheme() {
        Color::from(scheme.tertiary)
    } else {
        Color::Blue
    };

    let mut active_total = 0usize;
    let mut enabled_hooks = 0usize;
    for p in &state.programs {
        if p.enabled && p.reload_cmd.is_some() {
            active_total += 1;
            if p.hook_enabled {
                enabled_hooks += 1;
            }
        }
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(8)])
        .split(area);

    let desc_line = Line::from(vec![
        Span::raw(" "),
        Span::styled(t.hooks_desc, Style::default().fg(secondary_color)),
        Span::raw("  ("),
        Span::styled(
            format!("{enabled_hooks}/{active_total}"),
            Style::default()
                .fg(primary_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled(t.hooks_active, Style::default().fg(secondary_color)),
        Span::styled(")", Style::default().fg(secondary_color)),
    ]);
    frame.render_widget(Paragraph::new(desc_line), chunks[0]);

    let mut hook_lines = Vec::with_capacity(active_total * 2 + 2);
    if active_total == 0 {
        hook_lines.push(Line::raw(""));
        hook_lines.push(Line::from(vec![
            Span::raw("   "),
            Span::styled(t.hooks_empty, Style::default().fg(text_dim)),
        ]));
    } else {
        for (cursor_idx, prog) in state
            .programs
            .iter()
            .filter(|p| p.enabled && p.reload_cmd.is_some())
            .enumerate()
        {
            let is_cursor = cursor_idx == state.selected_hook_idx;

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

            let checkbox = if prog.hook_enabled {
                Span::styled(
                    "[✔] ",
                    Style::default()
                        .fg(primary_color)
                        .add_modifier(Modifier::BOLD),
                )
            } else {
                Span::styled("[ ] ", Style::default().fg(text_dim))
            };

            // Underline ONLY the name itself dynamically without trailing padding
            let name_style = if is_cursor {
                Style::default()
                    .fg(text_color)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
            } else if prog.hook_enabled {
                Style::default().fg(text_color)
            } else {
                Style::default().fg(text_dim)
            };

            let pad_len = 14usize
                .saturating_sub(prog.name.chars().count())
                .min(SPACES_14.len());
            let cmd_text = prog.reload_cmd.as_deref().unwrap_or("");
            let cmd_pad = 34usize
                .saturating_sub(cmd_text.chars().count())
                .min(SPACES_34.len());
            let desc_text = prog.reload_desc.as_deref().unwrap_or("");

            hook_lines.push(Line::from(vec![
                cursor_marker,
                checkbox,
                Span::styled(&prog.name, name_style),
                Span::raw(&SPACES_14[..pad_len]),
                Span::styled(cmd_text, Style::default().fg(cmd_color)),
                Span::raw(&SPACES_34[..cmd_pad]),
                Span::styled(" // ", Style::default().fg(text_dim)),
                Span::styled(desc_text, Style::default().fg(text_dim)),
            ]));
            hook_lines.push(Line::raw(""));
        }
    }

    let inner_height = chunks[1].height.saturating_sub(2);
    let cursor_row = (state.selected_hook_idx as u16).saturating_mul(2);
    let scroll_y = if inner_height > 0 && cursor_row.saturating_add(1) >= inner_height {
        cursor_row.saturating_add(2).saturating_sub(inner_height)
    } else {
        0
    };

    let hooks_block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(primary_color))
        .title(t.hooks_title);

    frame.render_widget(
        Paragraph::new(hook_lines)
            .block(hooks_block)
            .scroll((scroll_y, 0)),
        chunks[1],
    );
}
