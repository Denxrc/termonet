//! Step 4 (`4. Apply`): active theme summary, confirmation action card, and execution plan.

use std::path::Path;

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::config::TuiTheme;
use crate::i18n::get_translations;
use crate::tui::app::AppState;

const SPACES_14: &str = "              ";

/// Renders the Step 4 (`4. Apply`) view (active theme summary, apply button, and execution plan).
pub fn render_apply(frame: &mut Frame, area: Rect, state: &AppState) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let t = get_translations(state.config.language);

    let tokens = super::common::UiTokens::from_state(state);
    let (primary_color, secondary_color) = state.ui_colors();
    let text_color = state.text_color();
    let text_muted = state.text_muted();
    let text_dim = state.text_dim();
    let cmd_color = super::common::accent_cmd_color(state);

    let (top_area, bottom_area) = if tokens.is_expressive && area.height >= 11 {
        let parts = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(6), // Active theme summary + Apply button card
                Constraint::Length(1),
                Constraint::Min(4), // Scrollable execution summary
            ])
            .split(area);
        (parts[0], parts[2])
    } else {
        let parts = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(6), // Active theme summary + Apply button card
                Constraint::Min(4),    // Scrollable execution summary
            ])
            .split(area);
        (parts[0], parts[1])
    };

    let btn_style = Style::default()
        .fg(tokens.pill_active_fg)
        .bg(tokens.pill_active_bg)
        .add_modifier(Modifier::BOLD);

    let mode_text = match state.config.tui_theme {
        TuiTheme::Dark => t.tui.theme_mode_dark.to_string(),
        TuiTheme::Light => t.tui.theme_mode_light.to_string(),
        TuiTheme::System => {
            let resolved = if state.is_dark_mode() {
                t.tui.theme_mode_dark
            } else {
                t.tui.theme_mode_light
            };
            format!("{} ({resolved})", t.tui.theme_mode_system)
        }
    };

    let source_text = if let Some(ref preset) = state.active_preset {
        format!("{} {preset}", t.tui.preset_source)
    } else if let Some(color) = state.custom_seed_color {
        format!("HEX {}", color.to_hex())
    } else if let Some(ref path) = state.wallpaper_path {
        let basename = Path::new(path)
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(path.as_str());
        format!("{} ({basename})", t.tui.hint_wallpaper)
    } else {
        t.tui.no_wallpaper.to_string()
    };

    let sep_span = || Span::styled(" · ", Style::default().fg(text_dim));
    let mut pill_spans = vec![
        Span::styled(
            mode_text,
            Style::default()
                .fg(primary_color)
                .add_modifier(Modifier::BOLD),
        ),
        sep_span(),
        Span::styled(source_text, Style::default().fg(text_color)),
    ];

    if state.active_preset.is_none() {
        let effective = state.effective_palette_options();
        let contrast = if effective.contrast_level.abs() < 0.005 {
            "0.00".to_string()
        } else {
            format!("{:+.2}", effective.contrast_level)
        };
        pill_spans.push(sep_span());
        pill_spans.push(Span::styled(
            format!("{} ({contrast})", effective.variant.as_str()),
            Style::default().fg(secondary_color),
        ));
    }

    if let Some(ref palette) = state.palette {
        pill_spans.push(sep_span());
        pill_spans.push(Span::styled(
            "● ",
            Style::default().fg(ratatui::style::Color::from(palette.seed_color)),
        ));
        pill_spans.push(Span::styled(
            palette.seed_color.to_hex(),
            Style::default().fg(text_muted),
        ));
    }

    // 1. Action Card
    let action_lines = vec![
        Line::from(pill_spans),
        Line::raw(""),
        Line::from(vec![
            Span::styled("   ", btn_style),
            Span::styled(t.tui.apply_button, btn_style),
            Span::styled("   ", btn_style),
        ]),
    ];
    let action_block =
        super::common::card_block_titled(t.tui.apply_title, true, &tokens, text_muted);
    frame.render_widget(
        Paragraph::new(action_lines)
            .alignment(Alignment::Center)
            .block(action_block),
        top_area,
    );

    let heading_style = Style::default()
        .fg(secondary_color)
        .add_modifier(Modifier::BOLD);
    let bold_text = Style::default().fg(text_color).add_modifier(Modifier::BOLD);

    // 2. Summary of selected applications and hooks
    let mut summary_lines = Vec::with_capacity(state.programs.len() * 2 + 8);
    summary_lines.push(Line::from(vec![
        Span::raw(" "),
        Span::styled(t.tui.apply_files_heading, heading_style),
        Span::raw(" "),
    ]));
    summary_lines.push(Line::raw(""));

    let mut has_active_programs = false;
    for prog in state.programs.iter().filter(|p| p.enabled) {
        has_active_programs = true;
        let pad_len = 14usize
            .saturating_sub(prog.name.chars().count())
            .min(SPACES_14.len());
        summary_lines.push(Line::from(vec![
            Span::styled("   • ", Style::default().fg(primary_color)),
            Span::styled(&prog.name, bold_text),
            Span::raw(&SPACES_14[..pad_len]),
            Span::styled(" ➔  ", Style::default().fg(secondary_color)),
            Span::styled(&prog.output_path, Style::default().fg(text_muted)),
        ]));
        for extra in &prog.extra_targets {
            summary_lines.push(Line::from(vec![
                Span::raw("                     "),
                Span::styled("↳ ", Style::default().fg(secondary_color)),
                Span::styled(extra.as_str(), Style::default().fg(text_muted)),
            ]));
        }
    }
    if !has_active_programs {
        summary_lines.push(Line::from(vec![
            Span::raw("   "),
            Span::styled(t.tui.apply_no_programs, Style::default().fg(text_dim)),
        ]));
    }

    // List of reload hooks to be executed
    summary_lines.push(Line::raw(""));
    summary_lines.push(Line::from(vec![
        Span::raw(" "),
        Span::styled(t.tui.apply_hooks_heading, heading_style),
        Span::raw(" "),
    ]));
    summary_lines.push(Line::raw(""));

    let mut has_active_hooks = false;
    for prog in state
        .programs
        .iter()
        .filter(|p| p.enabled && p.hook_enabled && p.reload_cmd.is_some())
    {
        if let Some(cmd) = &prog.reload_cmd {
            has_active_hooks = true;
            let pad_len = 14usize
                .saturating_sub(prog.name.chars().count())
                .min(SPACES_14.len());
            summary_lines.push(Line::from(vec![
                Span::styled("   • ", Style::default().fg(primary_color)),
                Span::styled(&prog.name, bold_text),
                Span::raw(&SPACES_14[..pad_len]),
                Span::styled(" ➔  ", Style::default().fg(secondary_color)),
                Span::styled(cmd, Style::default().fg(cmd_color)),
            ]));
        }
    }
    if !has_active_hooks {
        summary_lines.push(Line::from(vec![
            Span::raw("   "),
            Span::styled(t.tui.apply_no_hooks, Style::default().fg(text_dim)),
        ]));
    }

    let inner_height = bottom_area.height.saturating_sub(2);
    let max_scroll = (summary_lines.len() as u16).saturating_sub(inner_height);
    let scroll_y = state.apply_scroll.min(max_scroll);

    let summary_block =
        super::common::card_block_titled(t.tui.apply_summary, false, &tokens, text_muted);
    frame.render_widget(
        Paragraph::new(summary_lines)
            .block(summary_block)
            .scroll((scroll_y, 0)),
        bottom_area,
    );
}
