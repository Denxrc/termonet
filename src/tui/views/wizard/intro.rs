//! Wizard steps 0 & 1: language selection and theme/font appearance.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::config::{FontMode, Language, TuiStyle, TuiTheme};
use crate::i18n::Translations;
use crate::tui::app::{AppState, WizardState};

use super::{radio_option_line, scroll_for_cursor, section_header_line};

pub(super) fn render_step_language(
    frame: &mut Frame,
    area: Rect,
    wizard: &WizardState,
    t: &Translations,
    state: &AppState,
    primary_color: Color,
    secondary_color: Color,
) {
    let text_color = state.text_color();
    let text_muted = state.text_muted();
    let text_dim = state.text_dim();

    let tokens = crate::tui::views::common::UiTokens::from_state(state);
    let block = crate::tui::views::common::card_block_titled(
        t.wizard_lang_title,
        true,
        &tokens,
        text_muted,
    );

    let options = [
        (t.wizard_lang_ru, Language::Ru),
        (t.wizard_lang_en, Language::En),
    ];

    let mut lines = vec![
        Line::raw(""),
        Line::from(vec![
            Span::raw("   "),
            Span::styled(
                t.wizard_lang_prompt,
                Style::default()
                    .fg(secondary_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
        ]),
        Line::raw(""),
    ];

    for (idx, (label, lang)) in options.into_iter().enumerate() {
        lines.push(radio_option_line(
            label,
            Vec::new(),
            wizard.selected_idx == idx,
            wizard.config.language == lang,
            &tokens,
            primary_color,
            text_color,
            text_muted,
            text_dim,
        ));
        lines.push(Line::raw(""));
    }

    lines.push(Line::from(vec![
        Span::raw("   "),
        Span::styled(t.wizard_lang_hint, Style::default().fg(text_dim)),
    ]));

    let lang_cursor_row = 3u16.saturating_add((wizard.selected_idx as u16).saturating_mul(2));
    let scroll_y = scroll_for_cursor(area.height.saturating_sub(2), lang_cursor_row);
    frame.render_widget(
        Paragraph::new(lines).block(block).scroll((scroll_y, 0)),
        area,
    );
}

pub(super) fn render_step_appearance(
    frame: &mut Frame,
    area: Rect,
    wizard: &WizardState,
    t: &Translations,
    state: &AppState,
    primary_color: Color,
    secondary_color: Color,
) {
    let text_color = state.text_color();
    let text_muted = state.text_muted();
    let text_dim = state.text_dim();

    let tokens = crate::tui::views::common::UiTokens::from_state(state);
    let block = crate::tui::views::common::card_block_titled(
        t.wizard_appearance_title,
        true,
        &tokens,
        text_muted,
    );

    let mut lines = vec![
        Line::raw(""),
        section_header_line(t.wizard_theme_sec, area.width, secondary_color),
        Line::raw(""),
    ];

    let theme_options = [
        (t.wizard_theme_dark, TuiTheme::Dark),
        (t.wizard_theme_light, TuiTheme::Light),
        (t.wizard_theme_system, TuiTheme::System),
    ];

    let mut app_cursor_row = 0u16;

    for (idx, (label, theme)) in theme_options.into_iter().enumerate() {
        if wizard.selected_idx == idx {
            app_cursor_row = lines.len() as u16;
        }
        lines.push(radio_option_line(
            label,
            Vec::new(),
            wizard.selected_idx == idx,
            wizard.config.tui_theme == theme,
            &tokens,
            primary_color,
            text_color,
            text_muted,
            text_dim,
        ));
    }

    lines.push(Line::raw(""));
    lines.push(section_header_line(
        t.wizard_font_sec,
        area.width,
        secondary_color,
    ));
    lines.push(Line::raw(""));

    let font_options = [
        (t.wizard_font_pixel, FontMode::Pixel),
        (t.wizard_font_standard, FontMode::Standard),
    ];

    for (offset, (label, mode)) in font_options.into_iter().enumerate() {
        let idx = 3 + offset;
        if wizard.selected_idx == idx {
            app_cursor_row = lines.len() as u16;
        }
        lines.push(radio_option_line(
            label,
            Vec::new(),
            wizard.selected_idx == idx,
            wizard.config.font_mode == mode,
            &tokens,
            primary_color,
            text_color,
            text_muted,
            text_dim,
        ));
    }

    lines.push(Line::raw(""));
    lines.push(section_header_line(
        t.wizard_style_sec,
        area.width,
        secondary_color,
    ));
    lines.push(Line::raw(""));

    let style_options = [
        (t.wizard_style_expressive, TuiStyle::Expressive),
        (t.wizard_style_classic, TuiStyle::Classic),
    ];

    for (offset, (label, tui_style)) in style_options.into_iter().enumerate() {
        let idx = 5 + offset;
        if wizard.selected_idx == idx {
            app_cursor_row = lines.len() as u16;
        }
        lines.push(radio_option_line(
            label,
            Vec::new(),
            wizard.selected_idx == idx,
            wizard.config.tui_style == tui_style,
            &tokens,
            primary_color,
            text_color,
            text_muted,
            text_dim,
        ));
    }

    let scroll_y = scroll_for_cursor(area.height.saturating_sub(2), app_cursor_row);
    frame.render_widget(
        Paragraph::new(lines).block(block).scroll((scroll_y, 0)),
        area,
    );
}
