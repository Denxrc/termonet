//! Terminal User Interface (TUI) components and event loop.

pub mod app;
pub mod font;
pub mod terminal;
pub mod views;

use crossterm::event::{self, Event};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};
use std::time::Duration;

pub use app::{AppState, ProgramItem, Step, WizardState, WizardStep};
pub use font::PixelFont;
pub use terminal::{TerminalGuard, TuiTerminal};

use crate::error::Result;
use crate::i18n::get_translations;

/// Main TUI event loop driver.
pub fn run_tui(mut state: AppState) -> Result<()> {
    state.async_registry = true;
    let mut guard = TerminalGuard::new()?;
    let mut needs_redraw = true;

    while state.is_running {
        if state.poll_background_tasks() {
            needs_redraw = true;
        }

        if needs_redraw {
            guard.draw(|frame| {
                let total_area = frame.area();

                // If First-Run Wizard is active, delegate full rendering to wizard view
                if state.is_wizard {
                    views::render_wizard(frame, total_area, &state);
                    return;
                }

                // Responsive header height: 5 lines for pixel logo + tabs, or 3 lines for compact / standard font
                let header_height = if total_area.height >= 22
                    && total_area.width >= 48
                    && state.config.font_mode == crate::config::FontMode::Pixel
                {
                    5
                } else {
                    3
                };

                let root_layout = Layout::default()
                    .direction(Direction::Vertical)
                    .constraints([
                        Constraint::Length(header_height), // Header with logo & tabs
                        Constraint::Min(8),                // Active step view
                        Constraint::Length(1),             // Bottom footer with key hints
                    ])
                    .split(total_area);

                // 1. Render Header
                views::render_header(frame, root_layout[0], &state);

                // 2. Render Active View
                match state.current_step {
                    Step::Palette => views::render_palette(frame, root_layout[1], &state),
                    Step::Programs => views::render_programs(frame, root_layout[1], &state),
                    Step::Hooks => views::render_hooks(frame, root_layout[1], &state),
                    Step::Apply => views::render_apply(frame, root_layout[1], &state),
                }

                // 3. Render Footer Bar with localized hints
                render_footer(frame, root_layout[2], &state);
            })?;
            needs_redraw = false;
        }

        // Event-driven polling (tighter while background worker is in flight)
        let poll_ms = if state.has_active_background_task() {
            80
        } else {
            250
        };
        if event::poll(Duration::from_millis(poll_ms))? {
            match event::read()? {
                Event::Key(key) if state.is_actionable_key(&key) => {
                    state.handle_key(key);
                    needs_redraw = true;
                }
                Event::Resize(_, _) => {
                    needs_redraw = true;
                }
                _ => {}
            }
        }
    }

    Ok(())
}

/// Renders the bottom footer bar with navigation hints based on the active step.
fn render_footer(frame: &mut Frame, area: Rect, state: &AppState) {
    let t = get_translations(state.config.language);
    let (primary_color, secondary_color) = state.ui_colors();
    let text_muted = state.text_muted();

    let mut footer_spans = vec![
        Span::styled(
            " [← / →] ",
            Style::default()
                .fg(primary_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("{}  ", t.hint_steps_nav),
            Style::default().fg(text_muted),
        ),
        Span::styled(
            " [1-4] ",
            Style::default()
                .fg(primary_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("{}  ", t.hint_jump),
            Style::default().fg(text_muted),
        ),
    ];

    match state.current_step {
        Step::Palette => {
            footer_spans.push(Span::styled(
                " [w] ",
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            ));
            footer_spans.push(Span::styled(
                format!("{}  ", t.hint_wallpaper),
                Style::default().fg(text_muted),
            ));
            footer_spans.push(Span::styled(
                " [r] ",
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            ));
            footer_spans.push(Span::styled(
                format!("{}  ", t.hint_auto_detect),
                Style::default().fg(text_muted),
            ));
            if state.active_monitors.len() > 1 {
                footer_spans.push(Span::styled(
                    " [Tab/m] ",
                    Style::default()
                        .fg(primary_color)
                        .add_modifier(Modifier::BOLD),
                ));
                footer_spans.push(Span::styled(
                    format!("{}  ", t.hint_switch_monitor),
                    Style::default().fg(text_muted),
                ));
            }
        }
        Step::Programs => {
            footer_spans.push(Span::styled(
                " [↑/↓] ",
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            ));
            footer_spans.push(Span::styled(
                format!("{}  ", t.hint_select),
                Style::default().fg(text_muted),
            ));
            footer_spans.push(Span::styled(
                " [Space] ",
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            ));
            footer_spans.push(Span::styled(
                format!("{}  ", t.hint_space),
                Style::default().fg(text_muted),
            ));
            #[cfg(feature = "registry")]
            {
                footer_spans.push(Span::styled(
                    " [u] ",
                    Style::default()
                        .fg(primary_color)
                        .add_modifier(Modifier::BOLD),
                ));
                footer_spans.push(Span::styled(
                    format!("{}  ", t.hint_update_rules),
                    Style::default().fg(text_muted),
                ));
                footer_spans.push(Span::styled(
                    " [d] ",
                    Style::default()
                        .fg(primary_color)
                        .add_modifier(Modifier::BOLD),
                ));
                footer_spans.push(Span::styled(
                    format!("{}  ", t.hint_remove_rule),
                    Style::default().fg(text_muted),
                ));
            }
        }
        Step::Hooks => {
            footer_spans.push(Span::styled(
                " [↑/↓] ",
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            ));
            footer_spans.push(Span::styled(
                format!("{}  ", t.hint_select),
                Style::default().fg(text_muted),
            ));
            footer_spans.push(Span::styled(
                " [Space] ",
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            ));
            footer_spans.push(Span::styled(
                format!("{}  ", t.hint_space),
                Style::default().fg(text_muted),
            ));
        }
        Step::Apply => {
            footer_spans.push(Span::styled(
                " [Enter] ",
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            ));
            footer_spans.push(Span::styled(
                format!("{}  ", t.hint_choose),
                Style::default().fg(text_muted),
            ));
        }
    }

    footer_spans.push(Span::styled(
        " [s] ",
        Style::default()
            .fg(primary_color)
            .add_modifier(Modifier::BOLD),
    ));
    footer_spans.push(Span::styled(
        format!("{}  ", t.hint_settings),
        Style::default().fg(text_muted),
    ));
    footer_spans.push(Span::styled(
        " [q/Esc] ",
        Style::default()
            .fg(secondary_color)
            .add_modifier(Modifier::BOLD),
    ));
    footer_spans.push(Span::styled(t.hint_quit, Style::default().fg(text_muted)));

    frame.render_widget(
        Paragraph::new(Line::from(footer_spans)).alignment(Alignment::Center),
        area,
    );
}

#[cfg(test)]
mod tests;
