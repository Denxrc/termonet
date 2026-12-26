//! Step 2 (`2. Preview`): live terminal/code/UI mockup paired with a toggleable
//! WCAG 2.1 contrast audit and full 16-color ANSI HEX/RGB table.

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Paragraph, Wrap},
};

use crate::core::color::{MaterialScheme, RgbColor, TerminalPalette, WcagLevel};
use crate::i18n::{Translations, get_translations};
use crate::tui::app::{AppState, PreviewRightPane};
use crate::tui::views::theme::U8_HEX_STRS;

const SPACES: &str = "                              ";

const TERMINAL_LABELS_FULL: [&str; 16] = [
    "00 Black       ",
    "01 Red         ",
    "02 Green       ",
    "03 Yellow      ",
    "04 Blue        ",
    "05 Magenta     ",
    "06 Cyan        ",
    "07 White       ",
    "08 Bright Black",
    "09 Bright Red  ",
    "10 Bright Green",
    "11 Bright Yell.",
    "12 Bright Blue ",
    "13 Bright Mag. ",
    "14 Bright Cyan ",
    "15 Bright White",
];

const TERMINAL_LABELS_COMPACT: [&str; 16] = [
    "00 Black", "01 Red  ", "02 Green", "03 Yell.", "04 Blue ", "05 Mag. ", "06 Cyan ", "07 White",
    "08 B.Blk", "09 B.Red", "10 B.Grn", "11 B.Yel", "12 B.Blu", "13 B.Mag", "14 B.Cyn", "15 B.Wht",
];

/// Renders the Step 2 (`2. Preview`) view with responsive 2-column or stacked layout.
pub fn render_preview(frame: &mut Frame, area: Rect, state: &AppState) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let t = get_translations(state.config.language);
    let (primary_color, secondary_color) = state.ui_colors();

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
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_type(BorderType::Rounded)
                .border_style(Style::default().fg(primary_color))
                .title(t.preview_code_title),
        );
        frame.render_widget(empty, area);
        return;
    };

    let is_dark = state.is_dark_mode();
    let scheme = palette.scheme_for(is_dark);
    let term = palette.terminal_for(is_dark);
    let outline_color = Color::from(scheme.outline);

    let tokens = super::common::UiTokens::from_state(state);
    let (left, right) = if area.width >= 76 {
        if tokens.is_expressive && area.width >= 78 {
            let parts = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([
                    Constraint::Percentage(50),
                    Constraint::Length(1),
                    Constraint::Min(20),
                ])
                .split(area);
            (parts[0], parts[2])
        } else {
            let parts = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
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

    render_code_preview_card(frame, left, scheme, term, primary_color, t);

    match state.preview_right_pane {
        PreviewRightPane::Contrast => {
            render_wcag_card(frame, right, scheme, term, outline_color, state, t);
        }
        PreviewRightPane::AnsiTable => {
            render_ansi_table_card(frame, right, term, secondary_color, outline_color, state, t);
        }
    }
}

fn render_code_preview_card(
    frame: &mut Frame,
    area: Rect,
    scheme: &MaterialScheme,
    term: &TerminalPalette,
    primary_color: Color,
    t: &'static Translations,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let bg = Color::from(term.background);
    let fg = Color::from(term.foreground);
    let base_style = Style::default().bg(bg).fg(fg);

    let c1 = Color::from(term.color1);
    let c2 = Color::from(term.color2);
    let c3 = Color::from(term.color3);
    let c4 = Color::from(term.color4);
    let c5 = Color::from(term.color5);
    let c6 = Color::from(term.color6);
    let c8 = Color::from(term.color8);
    let c11 = Color::from(term.color11);

    let lines = vec![
        Line::from(vec![
            Span::styled(
                " $ ",
                Style::default().fg(c2).bg(bg).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "cargo ",
                Style::default().fg(c4).bg(bg).add_modifier(Modifier::BOLD),
            ),
            Span::styled("build --release", base_style),
        ]),
        Line::from(Span::styled("", base_style)),
        Line::from(vec![
            Span::styled(" ", base_style),
            Span::styled(
                "// Dynamic Material You theme",
                Style::default()
                    .fg(c8)
                    .bg(bg)
                    .add_modifier(Modifier::ITALIC),
            ),
        ]),
        Line::from(vec![
            Span::styled(
                " pub fn ",
                Style::default().fg(c5).bg(bg).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                "apply_theme",
                Style::default().fg(c4).bg(bg).add_modifier(Modifier::BOLD),
            ),
            Span::styled("(", base_style),
            Span::styled("dark", Style::default().fg(c3).bg(bg)),
            Span::styled(": ", base_style),
            Span::styled("bool", Style::default().fg(c6).bg(bg)),
            Span::styled(") -> ", base_style),
            Span::styled("Result", Style::default().fg(c3).bg(bg)),
            Span::styled("<()> {", base_style),
        ]),
        Line::from(vec![
            Span::styled(
                "     let ",
                Style::default().fg(c5).bg(bg).add_modifier(Modifier::BOLD),
            ),
            Span::styled("mode", base_style),
            Span::styled(" = ", base_style),
            Span::styled("if ", Style::default().fg(c5).bg(bg)),
            Span::styled("dark", Style::default().fg(c3).bg(bg)),
            Span::styled(" { ", base_style),
            Span::styled("\"dark\"", Style::default().fg(c2).bg(bg)),
            Span::styled(" } ", base_style),
            Span::styled("else", Style::default().fg(c5).bg(bg)),
            Span::styled(" { ", base_style),
            Span::styled("\"light\"", Style::default().fg(c2).bg(bg)),
            Span::styled(" };", base_style),
        ]),
        Line::from(vec![
            Span::styled(
                "     let ",
                Style::default().fg(c5).bg(bg).add_modifier(Modifier::BOLD),
            ),
            Span::styled("min_ratio", base_style),
            Span::styled(": ", base_style),
            Span::styled("f64", Style::default().fg(c6).bg(bg)),
            Span::styled(" = ", base_style),
            Span::styled("4.5", Style::default().fg(c11).bg(bg)),
            Span::styled(";", base_style),
        ]),
        Line::from(vec![
            Span::styled("     Ok", Style::default().fg(c4).bg(bg)),
            Span::styled("(())", base_style),
        ]),
        Line::from(Span::styled(" }", base_style)),
        Line::from(Span::styled("", base_style)),
        Line::from(Span::styled(
            " - palette = \"static-legacy\"",
            Style::default().fg(c1).bg(bg),
        )),
        Line::from(Span::styled(
            " + palette = \"material-you\"",
            Style::default().fg(c2).bg(bg),
        )),
        Line::from(Span::styled("", base_style)),
        Line::from(vec![
            Span::styled(" ", base_style),
            Span::styled(
                " Primary ",
                Style::default()
                    .fg(Color::from(scheme.on_primary))
                    .bg(Color::from(scheme.primary))
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" ", base_style),
            Span::styled(
                " Secondary ",
                Style::default()
                    .fg(Color::from(scheme.on_secondary))
                    .bg(Color::from(scheme.secondary))
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" ", base_style),
            Span::styled(
                " Error ",
                Style::default()
                    .fg(Color::from(scheme.on_error))
                    .bg(Color::from(scheme.error))
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" ", base_style),
            Span::styled(
                " Surface ",
                Style::default()
                    .fg(Color::from(scheme.on_surface))
                    .bg(Color::from(scheme.surface)),
            ),
        ]),
    ];

    let block = Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .border_style(Style::default().fg(primary_color).bg(bg))
        .style(base_style)
        .title(t.preview_code_title);

    frame.render_widget(Paragraph::new(lines).style(base_style).block(block), area);
}

fn render_wcag_card(
    frame: &mut Frame,
    area: Rect,
    scheme: &MaterialScheme,
    term: &TerminalPalette,
    outline_color: Color,
    state: &AppState,
    t: &'static Translations,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let is_dark = state.is_dark_mode();
    let text_color = state.text_color();

    let pairs: [(&'static str, RgbColor, RgbColor); 10] = [
        (
            t.preview_pair_text_surface,
            scheme.on_surface,
            scheme.surface,
        ),
        (
            t.preview_pair_text_bg,
            scheme.on_background,
            scheme.background,
        ),
        (t.preview_pair_on_primary, scheme.on_primary, scheme.primary),
        (
            t.preview_pair_on_primary_container,
            scheme.on_primary_container,
            scheme.primary_container,
        ),
        (t.preview_pair_on_error, scheme.on_error, scheme.error),
        (t.preview_pair_term_fg_bg, term.foreground, term.background),
        (t.preview_pair_ansi_red, term.color1, term.background),
        (t.preview_pair_ansi_green, term.color2, term.background),
        (t.preview_pair_ansi_yellow, term.color3, term.background),
        (t.preview_pair_ansi_blue, term.color4, term.background),
    ];

    let max_label_width = pairs
        .iter()
        .map(|(label, _, _)| label.chars().count())
        .max()
        .unwrap_or(20)
        .min(SPACES.len());

    let mut lines = Vec::with_capacity(pairs.len());
    for (label, fg, bg) in pairs {
        let ratio = fg.contrast_ratio(&bg);
        let level = WcagLevel::from_ratio(ratio);
        let badge_color = wcag_badge_color(level, is_dark);
        let pad_len = max_label_width
            .saturating_sub(label.chars().count())
            .min(SPACES.len());

        lines.push(Line::from(vec![
            Span::raw(" "),
            Span::styled(
                " Aa ",
                Style::default()
                    .fg(Color::from(fg))
                    .bg(Color::from(bg))
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
            Span::styled(label, Style::default().fg(text_color)),
            Span::raw(&SPACES[..pad_len]),
            Span::raw(" "),
            Span::styled(
                format!("{ratio:>4.1}:1"),
                Style::default().fg(text_color).add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
            Span::styled(
                format!("[{}]", level.as_badge()),
                Style::default()
                    .fg(badge_color)
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
    }

    let _ = outline_color;
    let title = format!(
        " {} {} ",
        t.preview_wcag_title.trim(),
        t.preview_tab_to_ansi
    );
    let tokens = super::common::UiTokens::from_state(state);
    let block = super::common::card_block_titled(&title, false, &tokens, state.text_muted());

    frame.render_widget(Paragraph::new(lines).block(block), area);
}

fn render_ansi_table_card(
    frame: &mut Frame,
    area: Rect,
    term: &TerminalPalette,
    secondary_color: Color,
    outline_color: Color,
    state: &AppState,
    t: &'static Translations,
) {
    if area.width == 0 || area.height == 0 {
        return;
    }

    let is_dark = state.is_dark_mode();
    let text_color = state.text_color();
    let text_dim = state.text_dim();
    let bg = term.background;

    let ansi_colors: [&RgbColor; 16] = [
        &term.color0,
        &term.color1,
        &term.color2,
        &term.color3,
        &term.color4,
        &term.color5,
        &term.color6,
        &term.color7,
        &term.color8,
        &term.color9,
        &term.color10,
        &term.color11,
        &term.color12,
        &term.color13,
        &term.color14,
        &term.color15,
    ];

    let _ = (outline_color, secondary_color);
    let title = format!(
        " {} {} ",
        t.preview_ansi_title.trim(),
        t.preview_tab_to_wcag
    );
    let tokens = super::common::UiTokens::from_state(state);
    let block = super::common::card_block_titled(&title, false, &tokens, state.text_muted());

    let compact = block.inner(area).width < 48;
    let mut lines = Vec::with_capacity(16);
    for (idx, color) in ansi_colors.iter().enumerate() {
        lines.push(render_ansi_line(
            idx, color, bg, is_dark, compact, text_color, text_dim,
        ));
    }

    frame.render_widget(Paragraph::new(lines).block(block), area);
}

fn render_ansi_line(
    label_idx: usize,
    color: &RgbColor,
    bg: RgbColor,
    is_dark: bool,
    compact: bool,
    text_color: Color,
    text_dim: Color,
) -> Line<'static> {
    let text_style = Style::default().fg(text_color);
    let ratio = color.contrast_ratio(&bg);
    let is_bg_swatch =
        ((label_idx == 0 && is_dark) || (label_idx == 15 && !is_dark)) && ratio < 1.3;
    let gap = if compact { " " } else { "  " };
    let label = if compact {
        TERMINAL_LABELS_COMPACT[label_idx]
    } else {
        TERMINAL_LABELS_FULL[label_idx]
    };

    let badge_span = if is_bg_swatch {
        Span::styled(
            " [BG]",
            Style::default().fg(text_dim).add_modifier(Modifier::BOLD),
        )
    } else {
        let level = WcagLevel::from_ratio(ratio);
        Span::styled(
            format!("[{}]", level.as_badge()),
            Style::default()
                .fg(wcag_badge_color(level, is_dark))
                .add_modifier(Modifier::BOLD),
        )
    };

    Line::from(vec![
        Span::raw(" "),
        Span::styled(
            " Aa ",
            Style::default()
                .fg(Color::from(*color))
                .bg(Color::from(bg))
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        Span::styled("■", Style::default().fg(Color::from(*color))),
        Span::raw(" "),
        Span::styled(label, text_style),
        Span::raw(gap),
        Span::styled("#", text_style),
        Span::styled(U8_HEX_STRS[color.r as usize].as_str(), text_style),
        Span::styled(U8_HEX_STRS[color.g as usize].as_str(), text_style),
        Span::styled(U8_HEX_STRS[color.b as usize].as_str(), text_style),
        Span::raw(gap),
        Span::styled(
            format!("{ratio:>4.1}:1"),
            text_style.add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
        badge_span,
    ])
}

fn wcag_badge_color(level: WcagLevel, is_dark: bool) -> Color {
    match (level, is_dark) {
        (WcagLevel::Aaa, true) => Color::LightGreen,
        (WcagLevel::Aaa, false) => Color::Rgb(20, 125, 45),
        (WcagLevel::Aa, true) => Color::LightCyan,
        (WcagLevel::Aa, false) => Color::Rgb(0, 110, 140),
        (WcagLevel::AaLarge, true) => Color::Yellow,
        (WcagLevel::AaLarge, false) => Color::Rgb(165, 105, 0),
        (WcagLevel::Fail, true) => Color::LightRed,
        (WcagLevel::Fail, false) => Color::Rgb(185, 25, 25),
    }
}
