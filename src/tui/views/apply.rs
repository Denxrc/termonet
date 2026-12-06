//! Step 4 (`4. Apply`): active theme summary, confirmation action card, and execution plan.

use std::path::Path;

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph},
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
            Constraint::Length(6), // Active theme summary + Apply button card
            Constraint::Min(4),    // Scrollable execution summary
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

    let btn_style = Style::default()
        .fg(btn_fg)
        .bg(primary_color)
        .add_modifier(Modifier::BOLD);

    let mode_text = match state.config.tui_theme {
        TuiTheme::Dark => t.theme_mode_dark.to_string(),
        TuiTheme::Light => t.theme_mode_light.to_string(),
        TuiTheme::System => {
            let resolved = if state.is_dark_mode() {
                t.theme_mode_dark
            } else {
                t.theme_mode_light
            };
            format!("{} ({resolved})", t.theme_mode_system)
        }
    };

    let source_text = if let Some(ref preset) = state.active_preset {
        format!("{} {preset}", t.preset_source)
    } else if let Some(color) = state.custom_seed_color {
        format!("HEX {}", color.to_hex())
    } else if let Some(ref path) = state.wallpaper_path {
        let basename = Path::new(path)
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(path.as_str());
        format!("{} ({basename})", t.hint_wallpaper)
    } else {
        t.no_wallpaper.to_string()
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
            Style::default().fg(Color::from(palette.seed_color)),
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
            Span::styled(t.apply_button, btn_style),
            Span::styled("   ", btn_style),
        ]),
    ];
    let action_block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(primary_color))
        .title(t.apply_title);
    frame.render_widget(
        Paragraph::new(action_lines)
            .alignment(Alignment::Center)
            .block(action_block),
        chunks[0],
    );

    let heading_style = Style::default()
        .fg(secondary_color)
        .add_modifier(Modifier::BOLD);
    let bold_text = Style::default().fg(text_color).add_modifier(Modifier::BOLD);

    // 2. Summary of selected applications and hooks
    let mut summary_lines = Vec::with_capacity(state.programs.len() * 2 + 8);
    summary_lines.push(Line::from(vec![
        Span::raw(" "),
        Span::styled(t.apply_files_heading, heading_style),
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
            Span::styled(t.apply_no_programs, Style::default().fg(text_dim)),
        ]));
    }

    // List of reload hooks to be executed
    summary_lines.push(Line::raw(""));
    summary_lines.push(Line::from(vec![
        Span::raw(" "),
        Span::styled(t.apply_hooks_heading, heading_style),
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
            Span::styled(t.apply_no_hooks, Style::default().fg(text_dim)),
        ]));
    }

    let inner_height = chunks[1].height.saturating_sub(2);
    let max_scroll = (summary_lines.len() as u16).saturating_sub(inner_height);
    let scroll_y = state.apply_scroll.min(max_scroll);

    let summary_block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(text_dim))
        .title(t.apply_summary);
    frame.render_widget(
        Paragraph::new(summary_lines)
            .block(summary_block)
            .scroll((scroll_y, 0)),
        chunks[1],
    );
}
