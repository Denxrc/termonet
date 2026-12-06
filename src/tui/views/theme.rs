//! Step 1 (`1. Theme`): interactive theme controls, active Material You palette summary,
//! and compact 16-color ANSI swatch strip.

use std::path::Path;
use std::sync::LazyLock;

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Paragraph, Wrap},
};

use crate::config::TuiTheme;
use crate::core::color::RgbColor;
use crate::i18n::{Translations, get_translations};
use crate::tui::app::{AppState, ThemeControlRow};

const SPACES: &str = "                        ";

/// Static 2-char lowercase hex lookup table for zero-allocation per-frame color rendering.
pub(crate) static U8_HEX_STRS: LazyLock<Vec<String>> =
    LazyLock::new(|| (0u8..=255).map(|b| format!("{b:02x}")).collect());

/// Static decimal lookup table (`"0"`..`"255"`) for zero-allocation per-frame RGB tuple rendering.
pub(crate) static U8_DEC_STRS: LazyLock<Vec<String>> =
    LazyLock::new(|| (0u8..=255).map(|b| b.to_string()).collect());

/// Renders the Step 1 (`1. Theme`) view with responsive 2-column or stacked layout.
pub fn render_theme(frame: &mut Frame, area: Rect, state: &AppState) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let chunks = if area.width >= 76 {
        Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Percentage(46), Constraint::Percentage(54)])
            .split(area)
    } else {
        Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(area)
    };

    render_controls_card(frame, chunks[0], state);
    render_palette_card(frame, chunks[1], state);

    if state.wallpaper_input().is_some() {
        render_wallpaper_input_modal(frame, area, state);
    }
}

fn render_controls_card(frame: &mut Frame, area: Rect, state: &AppState) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let t = get_translations(state.config.language);
    let (primary_color, secondary_color) = state.ui_colors();
    let text_color = state.text_color();
    let text_muted = state.text_muted();
    let text_dim = state.text_dim();

    let rows = state.visible_theme_rows();
    let label_width = rows
        .iter()
        .map(|row| row_label(*row, t).chars().count())
        .max()
        .unwrap_or(8)
        .min(SPACES.len());

    let mut lines: Vec<Line<'_>> = Vec::with_capacity(rows.len() + 3);
    for (idx, row) in rows.iter().enumerate() {
        let is_selected = idx == state.selected_theme_row;
        let label = row_label(*row, t);
        let pad_len = label_width
            .saturating_sub(label.chars().count())
            .min(SPACES.len());

        let mut spans = Vec::with_capacity(16);
        if is_selected {
            spans.push(Span::styled(
                " ➔ ",
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            ));
            spans.push(Span::styled(
                label,
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            ));
        } else {
            spans.push(Span::raw("   "));
            spans.push(Span::styled(label, Style::default().fg(text_muted)));
        }

        spans.push(Span::raw(&SPACES[..pad_len]));
        spans.push(Span::raw("  "));

        append_row_value(
            &mut spans,
            *row,
            state,
            t,
            is_selected,
            primary_color,
            secondary_color,
            text_color,
            text_dim,
        );

        lines.push(Line::from(spans));
    }

    if state.active_preset.is_some() {
        lines.push(Line::raw(""));
        lines.push(Line::from(vec![
            Span::raw("   "),
            Span::styled(t.theme_preset_engine_note, Style::default().fg(text_dim)),
        ]));
    }

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(primary_color))
        .title(t.theme_controls_title);

    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .block(block),
        area,
    );
}

fn row_label(row: ThemeControlRow, t: &'static Translations) -> &'static str {
    match row {
        ThemeControlRow::Mode => t.theme_row_mode,
        ThemeControlRow::Source => t.theme_row_source,
        ThemeControlRow::Monitor => t.theme_row_monitor,
        ThemeControlRow::Seed => t.theme_row_seed,
        ThemeControlRow::Variant => t.theme_row_variant,
        ThemeControlRow::Contrast => t.theme_row_contrast,
    }
}

#[allow(clippy::too_many_arguments)]
fn append_row_value(
    spans: &mut Vec<Span<'static>>,
    row: ThemeControlRow,
    state: &AppState,
    t: &'static Translations,
    is_selected: bool,
    primary_color: Color,
    secondary_color: Color,
    text_color: Color,
    text_dim: Color,
) {
    let value_style = if is_selected {
        Style::default().fg(text_color).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(text_color)
    };

    match row {
        ThemeControlRow::Mode => {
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
            spans.push(Span::styled(mode_text, value_style));
        }
        ThemeControlRow::Source => {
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
                format!("Wallpaper ({basename})")
            } else {
                t.no_wallpaper.to_string()
            };
            spans.push(Span::styled(source_text, value_style));
        }
        ThemeControlRow::Monitor => {
            for (idx, (name, _)) in state.active_monitors.iter().enumerate() {
                if idx > 0 {
                    spans.push(Span::raw(" "));
                }
                if idx == state.current_monitor_idx {
                    spans.push(Span::styled(
                        format!("[● {name}]"),
                        Style::default()
                            .fg(primary_color)
                            .add_modifier(Modifier::BOLD),
                    ));
                } else {
                    spans.push(Span::styled(
                        format!("[○ {name}]"),
                        Style::default().fg(text_dim),
                    ));
                }
            }
        }
        ThemeControlRow::Seed => {
            if state.seed_candidates.is_empty() {
                if let Some(ref palette) = state.palette {
                    spans.push(Span::styled(
                        "[",
                        Style::default()
                            .fg(primary_color)
                            .add_modifier(Modifier::BOLD),
                    ));
                    spans.push(Span::styled(
                        "●",
                        Style::default()
                            .fg(Color::from(palette.seed_color))
                            .add_modifier(Modifier::BOLD),
                    ));
                    spans.push(Span::styled(
                        "]",
                        Style::default()
                            .fg(primary_color)
                            .add_modifier(Modifier::BOLD),
                    ));
                    spans.push(Span::raw(" "));
                    spans.push(Span::styled(palette.seed_color.to_hex(), value_style));
                } else {
                    spans.push(Span::styled("—", Style::default().fg(text_dim)));
                }
            } else {
                let active_idx = state
                    .selected_seed_idx
                    .min(state.seed_candidates.len().saturating_sub(1));
                for (idx, candidate) in state.seed_candidates.iter().enumerate() {
                    if idx > 0 {
                        spans.push(Span::raw(" "));
                    }
                    let swatch_color = Color::from(*candidate);
                    if idx == active_idx {
                        spans.push(Span::styled(
                            "[",
                            Style::default()
                                .fg(primary_color)
                                .add_modifier(Modifier::BOLD),
                        ));
                        spans.push(Span::styled(
                            "●",
                            Style::default()
                                .fg(swatch_color)
                                .add_modifier(Modifier::BOLD),
                        ));
                        spans.push(Span::styled(
                            "]",
                            Style::default()
                                .fg(primary_color)
                                .add_modifier(Modifier::BOLD),
                        ));
                    } else {
                        spans.push(Span::styled("●", Style::default().fg(swatch_color)));
                    }
                }
                if let Some(active_seed) = state.seed_candidates.get(active_idx) {
                    spans.push(Span::raw(" "));
                    spans.push(Span::styled(active_seed.to_hex(), value_style));
                }
            }
        }
        ThemeControlRow::Variant => {
            let variant = state.effective_palette_options().variant;
            spans.push(Span::styled(variant.as_str(), value_style));
        }
        ThemeControlRow::Contrast => {
            let contrast = state.effective_palette_options().contrast_level;
            let step_idx = ((contrast + 1.0) / 0.25).round().clamp(0.0, 8.0) as usize;
            let left_bar = "━".repeat(step_idx);
            let right_bar = "━".repeat(8usize.saturating_sub(step_idx));
            let formatted = if contrast.abs() < 0.005 {
                " 0.00".to_string()
            } else {
                format!("{contrast:+.2}")
            };

            if !left_bar.is_empty() {
                spans.push(Span::styled(left_bar, Style::default().fg(secondary_color)));
            }
            spans.push(Span::styled(
                "●",
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            ));
            if !right_bar.is_empty() {
                spans.push(Span::styled(right_bar, Style::default().fg(text_dim)));
            }
            spans.push(Span::raw("  "));
            spans.push(Span::styled(formatted, value_style));
        }
    }
}

fn render_palette_card(frame: &mut Frame, area: Rect, state: &AppState) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let t = get_translations(state.config.language);
    let (_, secondary_color) = state.ui_colors();
    let outline_color = state
        .active_scheme()
        .map(|s| Color::from(s.outline))
        .unwrap_or(secondary_color);

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(outline_color))
        .title(t.theme_palette_title);

    let Some(ref palette) = state.palette else {
        let warn_color = if state.is_dark_mode() {
            Color::Yellow
        } else {
            Color::Rgb(170, 90, 0)
        };
        let empty = Paragraph::new(Line::from(Span::styled(
            t.no_wallpaper,
            Style::default().fg(warn_color),
        )))
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: false })
        .block(block);
        frame.render_widget(empty, area);
        return;
    };

    let is_dark = state.is_dark_mode();
    let scheme = palette.scheme_for(is_dark);
    let term = palette.terminal_for(is_dark);
    let text_color = state.text_color();
    let text_muted = state.text_muted();

    let roles: [(&'static str, &RgbColor); 8] = [
        (t.role_primary, &scheme.primary),
        (t.role_on_primary, &scheme.on_primary),
        (t.role_primary_container, &scheme.primary_container),
        (t.role_secondary, &scheme.secondary),
        (t.role_tertiary, &scheme.tertiary),
        (t.role_surface, &scheme.surface),
        (t.role_background, &scheme.background),
        (t.role_error, &scheme.error),
    ];

    let max_role_width = roles
        .iter()
        .map(|(label, _)| label.chars().count())
        .max()
        .unwrap_or(16)
        .min(SPACES.len());

    let mut lines: Vec<Line<'static>> = Vec::with_capacity(11);
    for (label, color) in roles {
        lines.push(render_role_summary_line(
            label,
            color,
            max_role_width,
            text_color,
        ));
    }

    lines.push(Line::raw(""));
    lines.push(render_ansi_strip_line(
        t.theme_ansi_normal,
        &[
            term.color0,
            term.color1,
            term.color2,
            term.color3,
            term.color4,
            term.color5,
            term.color6,
            term.color7,
        ],
        text_muted,
    ));
    lines.push(render_ansi_strip_line(
        t.theme_ansi_bright,
        &[
            term.color8,
            term.color9,
            term.color10,
            term.color11,
            term.color12,
            term.color13,
            term.color14,
            term.color15,
        ],
        text_muted,
    ));

    frame.render_widget(Paragraph::new(lines).block(block), area);
}

fn render_role_summary_line(
    label: &'static str,
    color: &RgbColor,
    max_label_width: usize,
    text_color: Color,
) -> Line<'static> {
    let pad_len = max_label_width
        .saturating_sub(label.chars().count())
        .min(SPACES.len());
    let text_style = Style::default().fg(text_color);
    Line::from(vec![
        color_badge(color),
        Span::raw(" "),
        Span::styled(label, text_style.add_modifier(Modifier::BOLD)),
        Span::raw(&SPACES[..pad_len]),
        Span::raw("  "),
        Span::styled("#", text_style),
        Span::styled(U8_HEX_STRS[color.r as usize].as_str(), text_style),
        Span::styled(U8_HEX_STRS[color.g as usize].as_str(), text_style),
        Span::styled(U8_HEX_STRS[color.b as usize].as_str(), text_style),
    ])
}

fn render_ansi_strip_line(
    label: &'static str,
    colors: &[RgbColor; 8],
    label_color: Color,
) -> Line<'static> {
    let pad_len = 10usize
        .saturating_sub(label.chars().count())
        .min(SPACES.len());
    let mut spans = Vec::with_capacity(11);
    spans.push(Span::raw(" "));
    spans.push(Span::styled(label, Style::default().fg(label_color)));
    spans.push(Span::raw(&SPACES[..pad_len]));
    for color in colors {
        spans.push(Span::styled(
            " ██",
            Style::default().fg(Color::from(*color)),
        ));
    }
    Line::from(spans)
}

pub(crate) fn color_badge(color: &RgbColor) -> Span<'static> {
    Span::styled(" ██ ", Style::default().fg(Color::from(*color)))
}

/// Renders an interactive modal popup for typing or pasting a manual wallpaper path or HEX color.
pub fn render_wallpaper_input_modal(frame: &mut Frame, area: Rect, state: &AppState) {
    let Some(input_state) = state.wallpaper_input() else {
        return;
    };
    if area.width < 6 || area.height < 4 {
        return;
    }

    let t = get_translations(state.config.language);
    let (primary_color, _) = state.ui_colors();
    let text_color = state.text_color();
    let text_muted = state.text_muted();
    let text_dim = state.text_dim();

    let popup_area = centered_rect(75, 7, area);
    if popup_area.width < 4 || popup_area.height < 3 {
        return;
    }
    frame.render_widget(Clear, popup_area);

    // Horizontally scroll input around cursor so long paths remain visible inside the modal
    let (raw_before, raw_after) = if input_state.input.is_char_boundary(input_state.cursor_pos) {
        (
            &input_state.input[..input_state.cursor_pos],
            &input_state.input[input_state.cursor_pos..],
        )
    } else {
        (input_state.input.as_str(), "")
    };
    let visible_cols = (popup_area.width as usize).saturating_sub(8).max(8);
    let before_chars = raw_before.chars().count();
    let max_before = visible_cols.saturating_sub(1);
    let visible_before = if before_chars > max_before {
        let skip = before_chars - max_before;
        raw_before
            .char_indices()
            .nth(skip)
            .map(|(idx, _)| &raw_before[idx..])
            .unwrap_or("")
    } else {
        raw_before
    };
    let remaining_cols = visible_cols
        .saturating_sub(visible_before.chars().count())
        .saturating_sub(1);
    let visible_after = raw_after
        .char_indices()
        .nth(remaining_cols)
        .map(|(idx, _)| &raw_after[..idx])
        .unwrap_or(raw_after);

    let mut lines = vec![
        Line::from(vec![Span::styled(
            format!("  {} ", t.wallpaper_input_prompt),
            Style::default().fg(text_muted),
        )]),
        Line::raw(""),
        Line::from(vec![
            Span::styled(
                "  > ",
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(visible_before, Style::default().fg(text_color)),
            Span::styled(
                "█",
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::SLOW_BLINK),
            ),
            Span::styled(visible_after, Style::default().fg(text_color)),
        ]),
    ];

    if let Some(ref err) = input_state.error_msg {
        let err_color = if state.is_dark_mode() {
            Color::LightRed
        } else {
            Color::Rgb(180, 20, 20)
        };
        lines.push(Line::from(vec![
            Span::styled(
                "  ✗ ",
                Style::default().fg(err_color).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                err.as_str(),
                Style::default().fg(err_color).add_modifier(Modifier::BOLD),
            ),
        ]));
    } else {
        lines.push(Line::raw(""));
    }

    lines.push(Line::from(vec![
        Span::raw("  "),
        Span::styled(t.wallpaper_input_hint, Style::default().fg(text_dim)),
    ]));

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(
            Style::default()
                .fg(primary_color)
                .add_modifier(Modifier::BOLD),
        )
        .title(t.wallpaper_input_title);

    frame.render_widget(Paragraph::new(lines).block(block), popup_area);
}

fn centered_rect(percent_x: u16, height: u16, r: Rect) -> Rect {
    let clamped_height = height.min(r.height);
    let top_margin = r.height.saturating_sub(clamped_height) / 2;
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(top_margin),
            Constraint::Length(clamped_height),
            Constraint::Min(0),
        ])
        .split(r);

    let side = 100u16.saturating_sub(percent_x) / 2;
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage(side),
            Constraint::Percentage(percent_x),
            Constraint::Percentage(side),
        ])
        .split(popup_layout[1])[1]
}
