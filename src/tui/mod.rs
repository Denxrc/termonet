//! Terminal User Interface (TUI) components and event loop.

pub mod app;
pub mod atmosphere;
pub mod font;
pub mod terminal;
pub mod views;

use crossterm::event::{self, Event};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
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
        if state.tick_status_expiry() {
            needs_redraw = true;
        }
        if state.is_atmosphere_active()
            && state.atmosphere.advance_if_due(std::time::Instant::now())
        {
            needs_redraw = true;
        }

        if needs_redraw {
            guard.draw(|frame| render_main_frame(frame, &state))?;
            needs_redraw = false;
            state.trigger_scheduled_startup_auto_update();
        }

        // Event-driven polling (tighter while background worker or active holiday animation is in flight)
        let base_poll_ms = if state.has_active_background_task() {
            80
        } else {
            250
        };
        let poll_ms = if state.is_atmosphere_active() {
            let rem_ms = u64::try_from(
                state
                    .atmosphere
                    .remaining_until_next_tick(std::time::Instant::now())
                    .as_millis(),
            )
            .unwrap_or(base_poll_ms);
            base_poll_ms.min(rem_ms.max(16))
        } else {
            base_poll_ms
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

/// Renders one full frame of the interactive TUI (shared by `run_tui` and headless tests).
pub(crate) fn render_main_frame(frame: &mut Frame, state: &AppState) {
    let total_area = frame.area();
    let tokens = views::common::UiTokens::from_state(state);
    views::common::fill_canvas(frame, total_area, &tokens);

    // If First-Run Wizard is active, delegate full rendering to wizard view
    // and overlay any active modal (e.g. ConfirmModal / WallpaperInput) on top.
    if state.is_wizard {
        views::render_wizard(frame, total_area, state);
        views::render_active_modal(frame, total_area, state);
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

    let status_height = u16::from(has_status_bar(state));
    let root_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(header_height), // Header with logo & tabs
            Constraint::Length(status_height), // Optional unified status/toast bar
            Constraint::Min(8),                // Active step view
            Constraint::Length(1),             // Bottom concise footer with key hints
        ])
        .split(total_area);

    // 1. Render Header
    views::render_header(frame, root_layout[0], state);

    // 2. Render Optional Unified Status/Toast Bar
    if status_height > 0 {
        render_status_bar(frame, root_layout[1], state);
    }

    // 3. Render Active View (fluid full-width layout with subtle side breathing room in Expressive)
    let body_area = if tokens.is_expressive && root_layout[2].width >= 82 {
        Rect::new(
            root_layout[2].x + 1,
            root_layout[2].y,
            root_layout[2].width - 2,
            root_layout[2].height,
        )
    } else {
        root_layout[2]
    };
    match state.current_step {
        Step::Theme => views::render_theme(frame, body_area, state),
        Step::Preview => views::render_preview(frame, body_area, state),
        Step::Apps => views::render_apps(frame, body_area, state),
        Step::Apply => views::render_apply(frame, body_area, state),
    }

    // 4. Render Concise Footer Bar with localized hints
    render_footer(frame, root_layout[3], state);

    // 5. Render Global Active Modal Overlay (if any)
    views::render_active_modal(frame, total_area, state);
}

fn has_status_bar(state: &AppState) -> bool {
    #[cfg(feature = "registry")]
    {
        state.status_message.is_some() || state.registry_notice.is_some()
    }
    #[cfg(not(feature = "registry"))]
    {
        state.status_message.is_some()
    }
}

/// Renders the unified single-line global status/toast bar when a message or registry notice is active.
pub(crate) fn render_status_bar(frame: &mut Frame, area: Rect, state: &AppState) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let tokens = views::common::UiTokens::from_state(state);
    let (primary_color, secondary_color) = state.ui_colors();
    let error_color = state
        .active_scheme()
        .map(|s| Color::from(s.error))
        .unwrap_or(Color::LightRed);

    let line = if let Some(msg) = state.status_message.as_deref() {
        if state.status_is_error {
            let marker = if tokens.is_expressive {
                " ✕ "
            } else {
                " [!] "
            };
            Line::from(vec![
                Span::styled(
                    marker,
                    Style::default()
                        .fg(error_color)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(msg, Style::default().fg(error_color)),
            ])
        } else {
            let marker = if tokens.is_expressive {
                " ● "
            } else {
                " [ok] "
            };
            Line::from(vec![
                Span::styled(
                    marker,
                    Style::default()
                        .fg(primary_color)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(msg, Style::default().fg(state.text_color())),
            ])
        }
    } else {
        #[cfg(feature = "registry")]
        if let Some(notice) = state.registry_notice.as_deref() {
            let (marker, marker_color) = if tokens.is_expressive {
                (" ▲ ", secondary_color)
            } else {
                (" ⚠  ", Color::Yellow)
            };
            Line::from(vec![
                Span::styled(
                    marker,
                    Style::default()
                        .fg(marker_color)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(notice, Style::default().fg(state.text_muted())),
            ])
        } else {
            return;
        }
        #[cfg(not(feature = "registry"))]
        return;
    };
    let _ = secondary_color;

    let mut paragraph = Paragraph::new(line).alignment(Alignment::Center);
    if let Some(bg) = tokens.canvas_bg {
        paragraph = paragraph.style(Style::default().bg(bg));
    }
    frame.render_widget(paragraph, area);
}

/// Renders the concise bottom footer bar with contextual hints based on the active step.
fn render_footer(frame: &mut Frame, area: Rect, state: &AppState) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let t = get_translations(state.config.language);
    let tokens = views::common::UiTokens::from_state(state);
    let (primary_color, secondary_color) = state.ui_colors();
    let text_muted = state.text_muted();
    let text_dim = state.text_dim();
    let key_style = Style::default()
        .fg(primary_color)
        .add_modifier(Modifier::BOLD);
    let quit_key_style = Style::default()
        .fg(secondary_color)
        .add_modifier(Modifier::BOLD);
    let muted_style = Style::default().fg(text_muted);
    let sep_style = Style::default().fg(text_dim);

    let budget = usize::from(area.width);
    let sep = if tokens.is_expressive {
        " · "
    } else if budget < 100 {
        " "
    } else {
        "  "
    };
    let sep_len = sep.chars().count();
    let bracket_overhead = usize::from(!tokens.is_expressive) * 2;
    let hint_len =
        |key: &str, label: &str| key.chars().count() + bracket_overhead + 1 + label.chars().count();

    // Essential hints that stay strictly <= 80 columns in both EN and RU across all 4 steps.
    let mut primary_hints: Vec<(&'static str, &'static str)> = Vec::with_capacity(6);
    primary_hints.push(("←/→", t.tui.hint_steps_nav));

    let mut optional_hints: Vec<(&'static str, &'static str)> = Vec::with_capacity(4);
    match state.current_step {
        Step::Theme => {
            primary_hints.push(("Enter", t.tui.hint_edit));
            #[cfg(feature = "wallpaper")]
            primary_hints.push(("r", t.tui.hint_auto_detect));
            optional_hints.push(("↑/↓", t.tui.hint_select));
        }
        Step::Preview => {
            primary_hints.push(("Tab", t.tui.hint_preview_toggle));
        }
        Step::Apps => {
            primary_hints.push(("Space", t.tui.hint_space));
            primary_hints.push(("x", t.tui.hint_hook));
            #[cfg(feature = "registry")]
            {
                optional_hints.push(("u", t.tui.hint_update_rules));
                optional_hints.push(("d", t.tui.hint_remove_rule));
            }
            optional_hints.push(("↑/↓", t.tui.hint_select));
        }
        Step::Apply => {
            primary_hints.push(("Enter", t.tui.hint_choose));
        }
    }

    let suffix_hints = [
        ("s", t.tui.hint_settings, key_style),
        ("F1/?", t.tui.hint_help, key_style),
        ("q", t.tui.hint_quit, quit_key_style),
    ];

    let mut used_width = 0usize;
    for (idx, (k, l)) in primary_hints.iter().enumerate() {
        if idx > 0 {
            used_width += sep_len;
        }
        used_width += hint_len(k, l);
    }
    for (k, l, _) in &suffix_hints {
        used_width += sep_len + hint_len(k, l);
    }

    // Append secondary hints only when they fit inside the available terminal width.
    for (k, l) in optional_hints {
        let extra = sep_len + hint_len(k, l);
        if used_width + extra <= budget {
            primary_hints.push((k, l));
            used_width += extra;
        }
    }

    let mut footer_spans = Vec::with_capacity((primary_hints.len() + suffix_hints.len()) * 4);
    for (idx, (key, label)) in primary_hints.into_iter().enumerate() {
        if idx > 0 {
            if tokens.is_expressive {
                footer_spans.push(Span::styled(" · ", sep_style));
            } else {
                footer_spans.push(Span::raw(sep));
            }
        }
        if tokens.is_expressive {
            footer_spans.push(Span::styled(key, key_style));
        } else {
            footer_spans.push(Span::styled(format!("[{key}]"), key_style));
        }
        footer_spans.push(Span::raw(" "));
        footer_spans.push(Span::styled(label, muted_style));
    }
    for (key, label, style) in suffix_hints {
        if tokens.is_expressive {
            footer_spans.push(Span::styled(" · ", sep_style));
            footer_spans.push(Span::styled(key, style));
        } else {
            footer_spans.push(Span::raw(sep));
            footer_spans.push(Span::styled(format!("[{key}]"), style));
        }
        footer_spans.push(Span::raw(" "));
        footer_spans.push(Span::styled(label, muted_style));
    }

    let mut paragraph = Paragraph::new(Line::from(footer_spans)).alignment(Alignment::Center);
    if let Some(bg) = tokens.canvas_bg {
        paragraph = paragraph.style(Style::default().bg(bg));
    }
    frame.render_widget(paragraph, area);
}

#[cfg(test)]
#[path = "mod_test.rs"]
mod tests;
