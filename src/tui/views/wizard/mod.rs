//! First-run interactive setup wizard view.

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::config::FontMode;
use crate::i18n::get_translations;
use crate::tui::app::{AppState, EnvSubStep, WizardStep};
use crate::tui::atmosphere;
use crate::tui::font::PixelFont;

pub(super) const SPACES: &str = "                          ";

mod environment;
mod finish;
mod intro;
mod programs;

use environment::{render_step_environment, render_step_monitors};
use finish::render_step_finish;
use intro::{render_step_appearance, render_step_language};
use programs::render_step_programs;

pub(super) fn scroll_for_cursor(inner_height: u16, cursor_row: u16) -> u16 {
    if inner_height > 0 && cursor_row >= inner_height {
        cursor_row.saturating_add(1).saturating_sub(inner_height)
    } else {
        0
    }
}

pub(super) fn section_header_line<'a>(
    title: &'static str,
    area_width: u16,
    secondary_color: Color,
) -> Line<'a> {
    let inner_w = usize::from(area_width.saturating_sub(2));
    let prefix_and_title = 7usize + title.chars().count();
    let fill_len = inner_w.saturating_sub(prefix_and_title).max(3);
    let sec_style = Style::default()
        .fg(secondary_color)
        .add_modifier(Modifier::BOLD);
    Line::from(vec![
        Span::raw("   ── "),
        Span::styled(title, sec_style),
        Span::styled(format!(" {}", "─".repeat(fill_len)), sec_style),
    ])
}

pub(super) fn summary_item_line<'a>(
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
pub(super) fn radio_option_line<'a>(
    label: &'a str,
    extra_spans: Vec<Span<'a>>,
    is_current_cursor: bool,
    is_selected: bool,
    tokens: &crate::tui::views::common::UiTokens,
    primary_color: Color,
    text_color: Color,
    text_muted: Color,
    text_dim: Color,
) -> Line<'a> {
    let cursor_span = if is_current_cursor {
        Span::styled(
            tokens.wizard_cursor_marker(),
            Style::default()
                .fg(primary_color)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled("      ", Style::default())
    };

    let radio_span = if is_selected {
        Span::styled(
            tokens.radio_marker(true),
            Style::default()
                .fg(primary_color)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(tokens.radio_marker(false), Style::default().fg(text_dim))
    };

    let label_style = if is_current_cursor {
        if tokens.is_expressive {
            Style::default()
                .fg(primary_color)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default()
                .fg(text_color)
                .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
        }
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
    let tokens = crate::tui::views::common::UiTokens::from_state(state);
    crate::tui::views::common::fill_canvas(frame, area, &tokens);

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

    let footer_spans = if tokens.is_expressive {
        let text_dim = state.text_dim();
        let key_style = Style::default()
            .fg(primary_color)
            .add_modifier(Modifier::BOLD);
        let quit_style = Style::default()
            .fg(secondary_color)
            .add_modifier(Modifier::BOLD);
        let muted_style = Style::default().fg(text_muted);
        let sep_style = Style::default().fg(text_dim);

        let mut spans = vec![
            Span::styled("←/→", key_style),
            Span::raw(" "),
            Span::styled(t.tui.hint_steps_nav, muted_style),
            Span::styled(" · ", sep_style),
            Span::styled("1-5", key_style),
            Span::raw(" "),
            Span::styled(t.tui.hint_jump, muted_style),
            Span::styled(" · ", sep_style),
            Span::styled("↑/↓", key_style),
            Span::raw(" "),
            Span::styled(t.tui.hint_select, muted_style),
            Span::styled(" · ", sep_style),
            Span::styled("Space/Enter", key_style),
            Span::raw(" "),
            Span::styled(t.tui.hint_choose, muted_style),
        ];

        if is_opened_from_main {
            spans.push(Span::styled(" · ", sep_style));
            spans.push(Span::styled("Esc", quit_style));
            spans.push(Span::raw(" "));
            spans.push(Span::styled(t.tui.hint_cancel, muted_style));
            spans.push(Span::styled(" · ", sep_style));
            spans.push(Span::styled("q", quit_style));
            spans.push(Span::raw(" "));
            spans.push(Span::styled(t.tui.hint_quit, muted_style));
        } else {
            spans.push(Span::styled(" · ", sep_style));
            spans.push(Span::styled("q/Esc", quit_style));
            spans.push(Span::raw(" "));
            spans.push(Span::styled(t.tui.hint_quit, muted_style));
        }
        spans
    } else {
        let mut spans = vec![
            Span::styled(
                " [← / →] ",
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(t.tui.hint_steps_nav, Style::default().fg(text_muted)),
            Span::raw("  "),
            Span::styled(
                " [1-5] ",
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(t.tui.hint_jump, Style::default().fg(text_muted)),
            Span::raw("  "),
            Span::styled(
                " [↑/↓] ",
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(t.tui.hint_select, Style::default().fg(text_muted)),
            Span::raw("  "),
            Span::styled(
                " [Space/Enter] ",
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(t.tui.hint_choose, Style::default().fg(text_muted)),
            Span::raw("  "),
        ];

        if is_opened_from_main {
            spans.push(Span::styled(
                " [Esc] ",
                Style::default()
                    .fg(secondary_color)
                    .add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::styled(
                t.tui.hint_cancel,
                Style::default().fg(text_muted),
            ));
            spans.push(Span::raw("  "));
            spans.push(Span::styled(
                " [q] ",
                Style::default()
                    .fg(secondary_color)
                    .add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::styled(
                t.tui.hint_quit,
                Style::default().fg(text_muted),
            ));
        } else {
            spans.push(Span::styled(
                " [q/Esc] ",
                Style::default()
                    .fg(secondary_color)
                    .add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::styled(
                t.tui.hint_quit,
                Style::default().fg(text_muted),
            ));
        }
        spans
    };

    frame.render_widget(
        Paragraph::new(Line::from(footer_spans)).alignment(Alignment::Center),
        chunks[2],
    );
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
        if state.is_atmosphere_active()
            && let Some(holiday) = state.active_holiday
        {
            atmosphere::render_pixel_header_atmosphere(
                frame,
                chunks[0],
                PixelFont::termonet_banner_width(),
                holiday,
                state,
            );
        }

        let subtitle = Line::from(vec![Span::styled(
            t.wizard.title,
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

        let title_len = "TERMONET • ".chars().count() + t.wizard.title.chars().count();
        let mut title_spans = Vec::with_capacity(5);
        let show_accents = state.is_atmosphere_active()
            && state.active_holiday.is_some()
            && usize::from(chunks[0].width) >= title_len + 10;
        let accent_style = if show_accents {
            Some(
                Style::default()
                    .fg(atmosphere::AtmosphereColors::from_app_state(state).snow_primary),
            )
        } else {
            None
        };
        let (left_accent, right_accent) = if (state.atmosphere.tick() / 2).is_multiple_of(2) {
            ("* · ", " · *")
        } else {
            ("· * ", " * ·")
        };

        if let Some(style) = accent_style {
            title_spans.push(Span::styled(left_accent, style));
        }
        title_spans.push(Span::styled(
            "TERMONET ",
            Style::default()
                .fg(primary_color)
                .add_modifier(Modifier::BOLD),
        ));
        title_spans.push(Span::styled("• ", Style::default().fg(secondary_color)));
        title_spans.push(Span::styled(
            t.wizard.title,
            Style::default().fg(text_color),
        ));
        if let Some(style) = accent_style {
            title_spans.push(Span::styled(right_accent, style));
        }

        let title = Line::from(title_spans);
        frame.render_widget(
            Paragraph::new(title).alignment(Alignment::Center),
            chunks[0],
        );

        render_step_pills(frame, chunks[1], active_step, state);
    }
}

fn render_step_pills(frame: &mut Frame, area: Rect, active_step: WizardStep, state: &AppState) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(1), Constraint::Length(1)])
        .split(area);

    let t = get_translations(state.config.language);
    let (primary_color, _) = state.ui_colors();
    let text_muted = state.text_muted();
    let text_dim = state.text_dim();

    let is_monitors_substep = state.wizard_state.as_ref().is_some_and(|w| {
        w.step == WizardStep::Environment && w.env_substep == EnvSubStep::Monitors
    });

    let env_label: std::borrow::Cow<'static, str> = if is_monitors_substep {
        std::borrow::Cow::Owned(format!(
            "{}{}",
            t.wizard.step_env, t.wizard.step_monitors_tag
        ))
    } else {
        std::borrow::Cow::Borrowed(t.wizard.step_env)
    };

    let steps: [(WizardStep, std::borrow::Cow<'static, str>); 5] = [
        (
            WizardStep::Language,
            std::borrow::Cow::Borrowed(t.wizard.step_lang),
        ),
        (
            WizardStep::Appearance,
            std::borrow::Cow::Borrowed(t.wizard.step_appearance),
        ),
        (WizardStep::Environment, env_label),
        (
            WizardStep::Programs,
            std::borrow::Cow::Borrowed(t.wizard.step_programs),
        ),
        (
            WizardStep::Finish,
            std::borrow::Cow::Borrowed(t.wizard.step_finish),
        ),
    ];

    let tokens = crate::tui::views::common::UiTokens::from_state(state);
    let mut spans = Vec::with_capacity(9);
    for (i, (step, label)) in steps.into_iter().enumerate() {
        if i > 0 {
            let sep = if tokens.is_expressive {
                "  ·  "
            } else {
                "  ➔  "
            };
            spans.push(Span::styled(sep, Style::default().fg(text_dim)));
        }

        if tokens.is_expressive && step == active_step {
            spans.push(Span::styled(
                "● ",
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::styled(
                label,
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED),
            ));
        } else if step == active_step {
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
        chunks[0],
    );
    if state.is_atmosphere_active() {
        atmosphere::render_header_separator(frame, chunks[1], state);
    }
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
