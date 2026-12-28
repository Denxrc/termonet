//! Step 1 (`1. Theme`): interactive theme controls, active Material You palette summary,
//! and compact 16-color ANSI swatch strip.

use std::path::Path;
use std::sync::LazyLock;

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Padding, Paragraph, Wrap},
};

use crate::config::TuiTheme;
use crate::core::color::RgbColor;
use crate::i18n::{Translations, get_translations};
use crate::tui::app::{AppState, ThemeControlRow};

const SPACES: &str = "                        ";

/// Static 2-char lowercase hex lookup table for zero-allocation per-frame color rendering.
pub(crate) static U8_HEX_STRS: LazyLock<Vec<String>> =
    LazyLock::new(|| (0u8..=255).map(|b| format!("{b:02x}")).collect());

/// Selects a high-contrast foreground color for text rendered on top of `bg`.
#[must_use]
pub(crate) fn contrast_fg(bg: RgbColor) -> Color {
    if bg.relative_luminance() > 0.35 {
        Color::Rgb(17, 19, 24)
    } else {
        Color::Rgb(242, 244, 248)
    }
}

/// Renders the Step 1 (`1. Theme`) view with responsive 2-column, stacked, or split-with-preview layout.
pub fn render_theme(frame: &mut Frame, area: Rect, state: &AppState) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let tokens = super::common::UiTokens::from_state(state);
    if area.height >= 24 && area.width >= 76 {
        let vertical = if tokens.is_expressive && area.height >= 26 {
            Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(16),
                    Constraint::Length(1),
                    Constraint::Min(7),
                ])
                .split(area)
        } else {
            Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Length(16), Constraint::Min(7)])
                .split(area)
        };
        let top = if tokens.is_expressive && vertical[0].width >= 78 {
            let parts = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([
                    Constraint::Percentage(46),
                    Constraint::Length(1),
                    Constraint::Min(20),
                ])
                .split(vertical[0]);
            (parts[0], parts[2])
        } else {
            let parts = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(46), Constraint::Percentage(54)])
                .split(vertical[0]);
            (parts[0], parts[1])
        };
        let bottom = if tokens.is_expressive && area.height >= 26 {
            vertical[2]
        } else {
            vertical[1]
        };

        render_controls_card(frame, top.0, state, true);
        render_palette_card(frame, top.1, state, true);
        render_surface_preview_card(frame, bottom, state);
    } else if area.width >= 76 {
        let (left, right) = if tokens.is_expressive && area.width >= 78 {
            let parts = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([
                    Constraint::Percentage(46),
                    Constraint::Length(1),
                    Constraint::Min(20),
                ])
                .split(area);
            (parts[0], parts[2])
        } else {
            let parts = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(46), Constraint::Percentage(54)])
                .split(area);
            (parts[0], parts[1])
        };

        render_controls_card(frame, left, state, false);
        render_palette_card(frame, right, state, false);
    } else {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
            .split(area);

        render_controls_card(frame, chunks[0], state, false);
        render_palette_card(frame, chunks[1], state, false);
    }
}

fn render_controls_card(frame: &mut Frame, area: Rect, state: &AppState, padded: bool) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let t = get_translations(state.config.language);
    let tokens = super::common::UiTokens::from_state(state);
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
                tokens.cursor_marker(),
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

    if let Some(ref preset_id) = state.active_preset {
        let is_local = state
            .active_preset_hash
            .as_deref()
            .is_some_and(|h| h.starts_with("local:"));
        let origin_badge = if is_local {
            t.tui.preset_badge_local
        } else {
            t.tui.preset_badge_builtin
        };
        lines.push(Line::raw(""));
        lines.push(Line::from(vec![
            Span::raw("   "),
            Span::styled(
                preset_id.as_str(),
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
            Span::styled(origin_badge, Style::default().fg(secondary_color)),
        ]));
        lines.push(Line::from(vec![
            Span::raw("   "),
            Span::styled(
                t.tui.theme_preset_engine_note,
                Style::default().fg(text_dim),
            ),
        ]));
    }

    let mut block =
        super::common::card_block_titled(t.tui.theme_controls_title, true, &tokens, text_muted);
    if padded {
        block = block.padding(Padding::new(2, 2, 1, 1));
    }

    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .block(block),
        area,
    );
}

fn row_label(row: ThemeControlRow, t: &'static Translations) -> &'static str {
    match row {
        ThemeControlRow::Mode => t.tui.theme_row_mode,
        ThemeControlRow::Source => t.tui.theme_row_source,
        ThemeControlRow::Monitor => t.tui.theme_row_monitor,
        ThemeControlRow::Seed => t.tui.theme_row_seed,
        ThemeControlRow::Variant => t.tui.theme_row_variant,
        ThemeControlRow::Contrast => t.tui.theme_row_contrast,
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
            spans.push(Span::styled(mode_text, value_style));
        }
        ThemeControlRow::Source => {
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
            let step_idx = ((contrast + 1.0) / 0.2).round().clamp(0.0, 10.0) as usize;
            let left_bar = "━".repeat(step_idx);
            let right_bar = "━".repeat(10usize.saturating_sub(step_idx));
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

fn render_palette_card(frame: &mut Frame, area: Rect, state: &AppState, padded: bool) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let t = get_translations(state.config.language);
    let tokens = super::common::UiTokens::from_state(state);
    let mut block = super::common::card_block_titled(
        t.tui.theme_palette_title,
        false,
        &tokens,
        state.text_muted(),
    );
    if padded {
        block = block.padding(Padding::new(2, 2, 1, 1));
    }

    let inner_width = block.inner(area).width as usize;

    let Some(ref palette) = state.palette else {
        let warn_color = if state.is_dark_mode() {
            Color::Yellow
        } else {
            Color::Rgb(170, 90, 0)
        };
        let empty = Paragraph::new(Line::from(Span::styled(
            t.tui.no_wallpaper,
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

    let roles: [(&'static str, &RgbColor, Color); 8] = [
        (
            t.tui.role_primary,
            &scheme.primary,
            Color::from(scheme.on_primary),
        ),
        (
            t.tui.role_on_primary,
            &scheme.on_primary,
            contrast_fg(scheme.on_primary),
        ),
        (
            t.tui.role_primary_container,
            &scheme.primary_container,
            Color::from(scheme.on_primary_container),
        ),
        (
            t.tui.role_secondary,
            &scheme.secondary,
            Color::from(scheme.on_secondary),
        ),
        (
            t.tui.role_tertiary,
            &scheme.tertiary,
            Color::from(scheme.on_tertiary),
        ),
        (
            t.tui.role_surface,
            &scheme.surface,
            Color::from(scheme.on_surface),
        ),
        (
            t.tui.role_background,
            &scheme.background,
            Color::from(scheme.on_background),
        ),
        (
            t.tui.role_error,
            &scheme.error,
            Color::from(scheme.on_error),
        ),
    ];

    let max_role_width = roles
        .iter()
        .map(|(label, _, _)| label.chars().count())
        .max()
        .unwrap_or(16)
        .min(SPACES.len());

    let mut lines: Vec<Line<'static>> = Vec::with_capacity(11);
    for (label, color, tile_fg) in roles {
        lines.push(render_role_summary_line(
            label,
            color,
            tile_fg,
            max_role_width,
            text_color,
        ));
    }

    lines.push(Line::raw(""));
    let compact_ansi = inner_width < 41;
    lines.push(render_ansi_strip_line(
        t.tui.theme_ansi_normal,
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
        0,
        text_muted,
        compact_ansi,
    ));
    lines.push(render_ansi_strip_line(
        t.tui.theme_ansi_bright,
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
        8,
        text_muted,
        compact_ansi,
    ));

    frame.render_widget(Paragraph::new(lines).block(block), area);
}

fn render_surface_preview_card(frame: &mut Frame, area: Rect, state: &AppState) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let t = get_translations(state.config.language);
    let tokens = super::common::UiTokens::from_state(state);
    let mut block = super::common::card_block_titled(
        t.tui.theme_preview_title,
        false,
        &tokens,
        state.text_muted(),
    )
    .padding(Padding::new(2, 2, 1, 1));

    let Some(ref palette) = state.palette else {
        let empty = Paragraph::new(Line::from(Span::styled(
            t.tui.no_wallpaper,
            Style::default().fg(state.text_muted()),
        )))
        .alignment(Alignment::Center)
        .block(block);
        frame.render_widget(empty, area);
        return;
    };

    let is_dark = state.is_dark_mode();
    let scheme = palette.scheme_for(is_dark);
    let term = palette.terminal_for(is_dark);

    let surface_bg = Color::from(scheme.surface);
    let on_surface_fg = Color::from(scheme.on_surface);
    let muted_fg = Color::from(scheme.on_surface_variant);
    block = block.style(Style::default().bg(surface_bg).fg(on_surface_fg));

    let inner_height = block.inner(area).height;
    let mode_label = if is_dark {
        t.tui.theme_mode_dark
    } else {
        t.tui.theme_mode_light
    };
    let meta_summary = if let Some(ref preset) = state.active_preset {
        format!("preset={preset}  mode={mode_label}")
    } else {
        let opts = state.effective_palette_options();
        format!(
            "seed={}  mode={mode_label}  variant={}",
            palette.seed_color.to_hex(),
            opts.variant.as_str()
        )
    };

    let mut lines: Vec<Line<'static>> = Vec::with_capacity(5);
    lines.push(Line::from(vec![
        Span::styled(
            t.tui.theme_preview_surface_sample,
            Style::default()
                .fg(on_surface_fg)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(
            format!(
                "{} / {}",
                scheme.surface.to_hex(),
                scheme.on_surface.to_hex()
            ),
            Style::default().fg(muted_fg),
        ),
    ]));

    if inner_height >= 5 {
        lines.push(Line::raw(""));
    }

    lines.push(Line::from(vec![
        Span::styled(
            format!(" {} ", t.tui.role_primary),
            Style::default()
                .bg(Color::from(scheme.primary))
                .fg(Color::from(scheme.on_primary))
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(
            format!(" {} ", t.tui.role_secondary),
            Style::default()
                .bg(Color::from(scheme.secondary))
                .fg(Color::from(scheme.on_secondary))
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(
            format!(" {} ", t.tui.role_tertiary),
            Style::default()
                .bg(Color::from(scheme.tertiary))
                .fg(Color::from(scheme.on_tertiary))
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        Span::styled(
            format!(" {} ", t.tui.role_error),
            Style::default()
                .bg(Color::from(scheme.error))
                .fg(Color::from(scheme.on_error))
                .add_modifier(Modifier::BOLD),
        ),
    ]));

    if inner_height >= 5 {
        lines.push(Line::raw(""));
    }

    lines.push(Line::from(vec![
        Span::styled(
            "❯ ",
            Style::default()
                .fg(Color::from(term.color2))
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            "termonet ",
            Style::default()
                .fg(on_surface_fg)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(meta_summary, Style::default().fg(muted_fg)),
    ]));

    frame.render_widget(Paragraph::new(lines).block(block), area);
}

fn render_role_summary_line(
    label: &'static str,
    color: &RgbColor,
    tile_fg: Color,
    max_label_width: usize,
    text_color: Color,
) -> Line<'static> {
    let pad_len = max_label_width
        .saturating_sub(label.chars().count())
        .min(SPACES.len());
    let text_style = Style::default().fg(text_color);
    Line::from(vec![
        Span::styled(
            " Aa ",
            Style::default()
                .bg(Color::from(*color))
                .fg(tile_fg)
                .add_modifier(Modifier::BOLD),
        ),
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

const ANSI_WIDE_LABELS: [&str; 16] = [
    " 0 ", " 1 ", " 2 ", " 3 ", " 4 ", " 5 ", " 6 ", " 7 ", " 8 ", " 9 ", "10 ", "11 ", "12 ",
    "13 ", "14 ", "15 ",
];
const ANSI_COMPACT_LABELS: [&str; 16] = [
    " 0", " 1", " 2", " 3", " 4", " 5", " 6", " 7", " 8", " 9", "10", "11", "12", "13", "14", "15",
];

fn render_ansi_strip_line(
    label: &'static str,
    colors: &[RgbColor; 8],
    start_idx: usize,
    label_color: Color,
    compact: bool,
) -> Line<'static> {
    let pad_len = 10usize
        .saturating_sub(label.chars().count())
        .min(SPACES.len());
    let tile_labels = if compact {
        &ANSI_COMPACT_LABELS
    } else {
        &ANSI_WIDE_LABELS
    };
    let mut spans = Vec::with_capacity(18);
    spans.push(Span::styled(label, Style::default().fg(label_color)));
    spans.push(Span::raw(&SPACES[..pad_len]));
    for (offset, color) in colors.iter().enumerate() {
        if offset > 0 {
            spans.push(Span::raw(" "));
        }
        let tile = tile_labels.get(start_idx + offset).copied().unwrap_or("  ");
        spans.push(Span::styled(
            tile,
            Style::default()
                .bg(Color::from(*color))
                .fg(contrast_fg(*color))
                .add_modifier(Modifier::BOLD),
        ));
    }
    Line::from(spans)
}
