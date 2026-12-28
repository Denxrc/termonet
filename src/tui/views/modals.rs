//! Unified modal overlay renderer for all `ActiveModal` variants.

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, BorderType, Borders, Clear, Padding, Paragraph, Wrap},
};

use crate::config::{DisplayServer, FontMode, Language, TuiStyle, WallpaperBackend};
use crate::core::SchemeVariant;
use crate::core::presets::PresetOrigin;
use crate::i18n::{Translations, get_translations};
#[cfg(feature = "registry")]
use crate::tui::app::ConfirmModalState;
use crate::tui::app::{
    ActiveModal, AppState, CONTRAST_PRESETS, ContrastInputState, SettingsModalState,
    SourcePickerItem, SourcePickerState, Step, VariantPickerState, WallpaperInputState,
    parse_contrast_input,
};

const SPACES: &str = "                          ";

/// Renders the currently active modal overlay (if any) centered over `area`.
pub fn render_active_modal(frame: &mut Frame, area: Rect, state: &AppState) {
    let Some(ref modal) = state.active_modal else {
        return;
    };
    if area.width < 4 || area.height < 3 {
        return;
    }

    match modal {
        ActiveModal::SourcePicker(picker) => render_source_picker_modal(frame, area, state, picker),
        ActiveModal::VariantPicker(picker) => {
            render_variant_picker_modal(frame, area, state, picker);
        }
        ActiveModal::Settings(settings) => render_settings_modal(frame, area, state, settings),
        ActiveModal::WallpaperInput(input_state) => {
            render_wallpaper_input_modal(frame, area, state, input_state);
        }
        ActiveModal::ContrastInput(contrast_state) => {
            render_contrast_input_modal(frame, area, state, contrast_state);
        }
        #[cfg(feature = "registry")]
        ActiveModal::Confirm(confirm) => render_confirm_modal(frame, area, state, confirm),
        ActiveModal::Help => render_help_modal(frame, area, state),
    }
}

fn centered_popup(area: Rect, desired_width: u16, desired_height: u16) -> Option<Rect> {
    if area.width < 4 || area.height < 3 {
        return None;
    }
    let width = desired_width.min(area.width).max(4.min(area.width));
    let height = desired_height.min(area.height).max(3.min(area.height));
    let x = area.x + area.width.saturating_sub(width) / 2;
    let y = area.y + area.height.saturating_sub(height) / 2;
    Some(Rect::new(x, y, width, height))
}

fn scroll_for_cursor(inner_height: u16, cursor_row: u16) -> u16 {
    if inner_height > 0 && cursor_row >= inner_height {
        cursor_row.saturating_add(1).saturating_sub(inner_height)
    } else {
        0
    }
}

fn modal_block<'a>(
    title: &'a str,
    border_color: Color,
    state: &AppState,
    popup_area: Rect,
) -> Block<'a> {
    let tokens = super::common::UiTokens::from_state(state);
    let mut block = if tokens.is_expressive {
        let mut base_style = Style::default();
        let mut border_style = Style::default()
            .fg(border_color)
            .add_modifier(Modifier::BOLD);
        if let Some(bg) = tokens.canvas_bg {
            base_style = base_style.bg(bg);
            border_style = border_style.bg(bg);
        }
        Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .style(base_style)
            .border_style(border_style)
            .title(Line::from(Span::styled(
                format!(" ● {} ", title.trim()),
                Style::default()
                    .fg(border_color)
                    .add_modifier(Modifier::BOLD),
            )))
    } else {
        Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .border_style(
                Style::default()
                    .fg(border_color)
                    .add_modifier(Modifier::BOLD),
            )
            .title(title)
    };

    if popup_area.height >= 8 && popup_area.width >= 20 {
        block = block.padding(Padding::new(1, 1, 1, 1));
    }
    block
}

fn preset_concise_subtitle<'a>(id: &str, description: &'a str) -> &'a str {
    match id {
        "catppuccin" => "Mocha / Latte",
        "dracula" => "Dracula / Alucard",
        "everforest" => "Dark / Light",
        "gruvbox" => "Dark / Light",
        "kanagawa" => "Wave / Lotus",
        "midnight-spark" => "Night / Gold",
        "nord" => "Polar / Snow",
        "one-dark" => "One Dark / Light",
        "rose-pine" => "Main / Dawn",
        "solarized" => "Dark / Light",
        "spruce-gold" => "Pine / Gold",
        "tokyo-night" => "Night / Day",
        "winter-frost" => "Polar / Snow",
        _ => description,
    }
}

fn truncate_with_ellipsis(text: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    let char_count = text.chars().count();
    if char_count <= max_chars {
        return text.to_string();
    }
    if max_chars == 1 {
        return "…".to_string();
    }
    let mut out: String = text.chars().take(max_chars - 1).collect();
    out.push('…');
    out
}

fn render_source_picker_modal(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    picker: &SourcePickerState,
) {
    let t = get_translations(state.config.language);
    let (primary_color, secondary_color) = state.ui_colors();
    let text_color = state.text_color();
    let text_muted = state.text_muted();
    let text_dim = state.text_dim();
    let tokens = super::common::UiTokens::from_state(state);
    let hover_bg = if tokens.is_expressive {
        None
    } else {
        state
            .active_scheme()
            .map(|s| Color::from(s.surface_variant))
    };

    let seasonal_holiday = state.active_holiday.filter(|holiday| {
        picker.items.iter().any(|item| {
            matches!(
                item,
                SourcePickerItem::Preset { info, .. } if info.holiday == Some(*holiday)
            )
        })
    });
    let has_regular_presets = picker.items.iter().any(|item| {
        matches!(
            item,
            SourcePickerItem::Preset { info, .. }
                if seasonal_holiday.is_none_or(|holiday| info.holiday != Some(holiday))
        )
    });
    let estimated_rows = picker.items.len()
        + 1
        + if seasonal_holiday.is_some() { 2 } else { 0 }
        + if has_regular_presets { 2 } else { 0 }
        + if picker.warnings.is_empty() {
            0
        } else {
            1 + picker.warnings.len()
        };

    let desired_w = area.width.saturating_sub(6).clamp(48, 86).min(area.width);
    let desired_h = (estimated_rows as u16)
        .saturating_add(6)
        .min(area.height.saturating_sub(2).max(1));
    let Some(popup_area) = centered_popup(area, desired_w, desired_h) else {
        return;
    };

    frame.render_widget(Clear, popup_area);

    let block = modal_block(t.tui.modal_source_title, primary_color, state, popup_area);
    let inner_area = block.inner(popup_area);
    frame.render_widget(block, popup_area);

    if inner_area.width == 0 || inner_area.height == 0 {
        return;
    }

    let max_preset_name = picker
        .items
        .iter()
        .filter_map(|item| match item {
            SourcePickerItem::Preset { info, .. } => Some(info.name.chars().count()),
            _ => None,
        })
        .max()
        .unwrap_or(10)
        .min(SPACES.len());

    let inner_width = usize::from(inner_area.width);
    let mut body_lines: Vec<Line<'_>> = Vec::with_capacity(estimated_rows);
    let mut cursor_row: u16 = 0;
    let mut in_seasonal_section = false;
    let mut in_presets_section = false;

    body_lines.push(Line::from(vec![
        Span::raw("  "),
        Span::styled(
            t.tui.modal_source_sec_dynamic,
            Style::default()
                .fg(secondary_color)
                .add_modifier(Modifier::BOLD),
        ),
    ]));

    for (idx, item) in picker.items.iter().enumerate() {
        if let SourcePickerItem::Preset { info, .. } = item {
            let is_seasonal = seasonal_holiday.is_some_and(|h| info.holiday == Some(h));
            if is_seasonal && !in_seasonal_section {
                in_seasonal_section = true;
                if let Some(holiday) = seasonal_holiday {
                    body_lines.push(Line::raw(""));
                    body_lines.push(Line::from(vec![
                        Span::raw("  "),
                        Span::styled(
                            format!(
                                "{}: {}",
                                t.tui.modal_source_sec_seasonal,
                                t.holiday_name(holiday)
                            ),
                            Style::default()
                                .fg(primary_color)
                                .add_modifier(Modifier::BOLD),
                        ),
                    ]));
                }
            } else if !is_seasonal && !in_presets_section {
                in_presets_section = true;
                body_lines.push(Line::raw(""));
                body_lines.push(Line::from(vec![
                    Span::raw("  "),
                    Span::styled(
                        t.tui.modal_source_sec_presets,
                        Style::default()
                            .fg(secondary_color)
                            .add_modifier(Modifier::BOLD),
                    ),
                ]));
            }
        }

        let is_selected = idx == picker.selected_idx;
        if is_selected {
            cursor_row = body_lines.len() as u16;
        }

        let row_bg = if is_selected { hover_bg } else { None };
        let with_bg = |style: Style| match row_bg {
            Some(bg) => style.bg(bg),
            None => style,
        };

        let cursor_span = if is_selected {
            Span::styled(
                tokens.cursor_marker(),
                with_bg(
                    Style::default()
                        .fg(primary_color)
                        .add_modifier(Modifier::BOLD),
                ),
            )
        } else {
            Span::styled("   ", with_bg(Style::default()))
        };

        let label_style = if is_selected {
            if tokens.is_expressive {
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD)
            } else {
                with_bg(Style::default().fg(text_color).add_modifier(Modifier::BOLD))
            }
        } else {
            with_bg(Style::default().fg(text_color))
        };

        match item {
            #[cfg(feature = "wallpaper")]
            SourcePickerItem::AutoDetectWallpaper => {
                let is_active = picker.snapshot.active_preset.is_none()
                    && picker.snapshot.custom_seed_color.is_none()
                    && picker.snapshot.wallpaper_path.is_some()
                    && state.config.wallpaper_backend != WallpaperBackend::Manual;
                let mut spans = vec![
                    cursor_span,
                    Span::styled(t.tui.modal_source_auto_wallpaper, label_style),
                ];
                if is_active {
                    spans.push(Span::styled(
                        t.tui.modal_source_active_tag,
                        with_bg(Style::default().fg(text_muted)),
                    ));
                }
                let mut line = Line::from(spans);
                if let Some(bg) = row_bg {
                    line = line.style(Style::default().bg(bg));
                }
                body_lines.push(line);
            }
            SourcePickerItem::ManualWallpaperOrHex => {
                let is_active = picker.snapshot.active_preset.is_none()
                    && (picker.snapshot.custom_seed_color.is_some()
                        || (picker.snapshot.wallpaper_path.is_some()
                            && state.config.wallpaper_backend == WallpaperBackend::Manual));
                let mut spans = vec![
                    cursor_span,
                    Span::styled(t.tui.modal_source_manual_or_hex, label_style),
                ];
                if is_active {
                    spans.push(Span::styled(
                        t.tui.modal_source_active_tag,
                        with_bg(Style::default().fg(text_muted)),
                    ));
                }
                let mut line = Line::from(spans);
                if let Some(bg) = row_bg {
                    line = line.style(Style::default().bg(bg));
                }
                body_lines.push(line);
            }
            SourcePickerItem::Preset { info, swatches, .. } => {
                let is_active = picker
                    .snapshot
                    .active_preset
                    .as_deref()
                    .is_some_and(|id| id.eq_ignore_ascii_case(&info.id));
                let origin_badge = match info.origin {
                    PresetOrigin::Builtin => t.tui.preset_badge_builtin,
                    PresetOrigin::Local(_) => t.tui.preset_badge_local,
                };
                let name_chars = info.name.chars().count();
                let name_pad = max_preset_name.saturating_sub(name_chars).min(SPACES.len());

                let mut spans = Vec::with_capacity(14);
                spans.push(cursor_span);
                for swatch in swatches {
                    spans.push(Span::styled(
                        "  ",
                        Style::default().bg(Color::from(*swatch)),
                    ));
                }
                spans.push(Span::styled(" ", with_bg(Style::default())));
                spans.push(Span::styled(info.name.as_str(), label_style));
                spans.push(Span::styled(&SPACES[..name_pad], with_bg(Style::default())));
                spans.push(Span::styled(" ", with_bg(Style::default())));
                spans.push(Span::styled(
                    origin_badge,
                    with_bg(Style::default().fg(secondary_color)),
                ));

                // Track exact character columns used so the subtitle never overflows `inner_width`.
                let mut used_cols = 3 + 8 + 1 + max_preset_name + 1 + origin_badge.chars().count();
                if seasonal_holiday.is_some_and(|h| info.holiday == Some(h)) {
                    spans.push(Span::styled(" ", with_bg(Style::default())));
                    spans.push(Span::styled(
                        t.tui.preset_badge_holiday,
                        with_bg(Style::default().fg(primary_color)),
                    ));
                    used_cols += 1 + t.tui.preset_badge_holiday.chars().count();
                }
                if is_active {
                    spans.push(Span::styled(
                        t.tui.modal_source_active_tag,
                        with_bg(Style::default().fg(text_muted)),
                    ));
                    used_cols += t.tui.modal_source_active_tag.chars().count();
                }

                let subtitle = preset_concise_subtitle(&info.id, &info.description);
                if !subtitle.is_empty() && used_cols + 3 < inner_width {
                    let avail = inner_width.saturating_sub(used_cols + 2);
                    let clipped = truncate_with_ellipsis(subtitle, avail);
                    if !clipped.is_empty() {
                        spans.push(Span::styled("  ", with_bg(Style::default())));
                        spans.push(Span::styled(
                            clipped,
                            with_bg(Style::default().fg(text_muted)),
                        ));
                    }
                }

                let mut line = Line::from(spans);
                if let Some(bg) = row_bg {
                    line = line.style(Style::default().bg(bg));
                }
                body_lines.push(line);
            }
        }
    }

    if !picker.warnings.is_empty() {
        body_lines.push(Line::raw(""));
        for warning in &picker.warnings {
            body_lines.push(Line::from(vec![
                Span::styled(
                    "  ⚠  ",
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(warning.as_str(), Style::default().fg(Color::Yellow)),
            ]));
        }
    }

    let (list_area, footer_area) = split_modal_footer(inner_area);
    let scroll_y = scroll_for_cursor(list_area.height, cursor_row);

    frame.render_widget(Paragraph::new(body_lines).scroll((scroll_y, 0)), list_area);

    if let Some(footer) = footer_area {
        let hint = super::common::modal_hint_line(
            t.tui.modal_source_hint,
            &tokens,
            primary_color,
            text_muted,
            text_dim,
            Style::default()
                .fg(secondary_color)
                .add_modifier(Modifier::BOLD),
        );
        frame.render_widget(Paragraph::new(hint).alignment(Alignment::Center), footer);
    }
}

fn render_variant_picker_modal(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    picker: &VariantPickerState,
) {
    let t = get_translations(state.config.language);
    let (primary_color, secondary_color) = state.ui_colors();
    let text_color = state.text_color();
    let text_muted = state.text_muted();
    let text_dim = state.text_dim();
    let tokens = super::common::UiTokens::from_state(state);

    let saved_variant = picker
        .snapshot
        .session_scheme_variant
        .unwrap_or(state.config.scheme_variant);

    let mut body_lines: Vec<Line<'_>> = Vec::with_capacity(SchemeVariant::ALL.len());
    for (idx, &variant) in SchemeVariant::ALL.iter().enumerate() {
        let is_selected = idx == picker.selected_idx;
        let is_active = variant == saved_variant;

        let cursor_span = if is_selected {
            Span::styled(
                tokens.cursor_marker(),
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Span::raw("   ")
        };

        let marker = active_marker(is_active, &tokens, primary_color, text_dim);
        let name = variant.as_str();
        let pad_len = 13usize
            .saturating_sub(name.chars().count())
            .min(SPACES.len());

        let name_style = if is_selected {
            if tokens.is_expressive {
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
                    .fg(text_color)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
            }
        } else if is_active {
            Style::default().fg(text_color).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(text_color)
        };

        body_lines.push(Line::from(vec![
            cursor_span,
            marker,
            Span::styled(name, name_style),
            Span::raw(&SPACES[..pad_len]),
            Span::styled(
                variant_description(variant, t),
                Style::default().fg(text_muted),
            ),
        ]));
    }

    let desired_w = area.width.saturating_sub(6).clamp(48, 80).min(area.width);
    let desired_h = (body_lines.len() as u16)
        .saturating_add(6)
        .min(area.height.saturating_sub(2).max(1));
    let Some(popup_area) = centered_popup(area, desired_w, desired_h) else {
        return;
    };

    frame.render_widget(Clear, popup_area);

    let block = modal_block(t.tui.modal_variant_title, primary_color, state, popup_area);
    let inner_area = block.inner(popup_area);
    frame.render_widget(block, popup_area);

    if inner_area.width == 0 || inner_area.height == 0 {
        return;
    }

    let (list_area, footer_area) = split_modal_footer(inner_area);
    let scroll_y = scroll_for_cursor(list_area.height, picker.selected_idx as u16);

    frame.render_widget(Paragraph::new(body_lines).scroll((scroll_y, 0)), list_area);

    if let Some(footer) = footer_area {
        let hint = super::common::modal_hint_line(
            t.tui.modal_variant_hint,
            &tokens,
            primary_color,
            text_muted,
            text_dim,
            Style::default()
                .fg(secondary_color)
                .add_modifier(Modifier::BOLD),
        );
        frame.render_widget(Paragraph::new(hint).alignment(Alignment::Center), footer);
    }
}

fn render_settings_modal(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    settings: &SettingsModalState,
) {
    let t = get_translations(state.config.language);
    let (primary_color, secondary_color) = state.ui_colors();
    let text_color = state.text_color();
    let text_muted = state.text_muted();
    let text_dim = state.text_dim();
    let tokens = super::common::UiTokens::from_state(state);

    let lang_val = match state.config.language {
        Language::Ru => "Русский",
        Language::En => "English",
    };
    let style_val = match state.config.tui_style {
        TuiStyle::Expressive => t.tui.val_style_expressive,
        TuiStyle::Classic => t.tui.val_style_classic,
    };
    let font_val = match state.config.font_mode {
        FontMode::Pixel => t.tui.val_pixel_font,
        FontMode::Standard => t.tui.val_standard_font,
    };
    let holiday_val = match state.config.holiday_mode {
        crate::core::HolidayMode::Auto => {
            if let Some(id) = crate::core::holiday::current_local_date()
                .and_then(crate::core::holiday::holiday_for_date)
            {
                format!("{} ({})", t.tui.settings_val_auto, t.holiday_name(id))
            } else {
                t.tui.settings_val_auto.to_string()
            }
        }
        crate::core::HolidayMode::Off => t.tui.settings_val_off.to_string(),
        crate::core::HolidayMode::Forced(id) => t.holiday_name(id).to_string(),
    };
    let server_val = match state.config.display_server {
        DisplayServer::Wayland => "Wayland",
        DisplayServer::X11 => "X11",
    };
    let backend_val = super::common::backend_short_label(state.config.wallpaper_backend, t);
    let backups_val = if state.effective_create_backups() {
        t.tui.settings_val_on
    } else {
        t.tui.settings_val_off
    };
    let auto_update_val = if state.config.auto_update_rules {
        t.tui.settings_val_on
    } else {
        t.tui.settings_val_off
    };

    let rows: [(&'static str, std::borrow::Cow<'_, str>); 8] = [
        (
            t.tui.settings_row_language,
            std::borrow::Cow::Borrowed(lang_val),
        ),
        (
            t.tui.settings_row_tui_style,
            std::borrow::Cow::Borrowed(style_val),
        ),
        (
            t.tui.settings_row_font,
            std::borrow::Cow::Borrowed(font_val),
        ),
        (
            t.tui.settings_row_holiday,
            std::borrow::Cow::Owned(holiday_val),
        ),
        (
            t.tui.settings_row_server,
            std::borrow::Cow::Borrowed(server_val),
        ),
        (
            t.tui.settings_row_backend,
            std::borrow::Cow::Borrowed(backend_val),
        ),
        (
            t.tui.settings_row_backups,
            std::borrow::Cow::Borrowed(backups_val),
        ),
        (
            t.tui.settings_row_auto_update,
            std::borrow::Cow::Borrowed(auto_update_val),
        ),
    ];

    let label_width = rows
        .iter()
        .map(|(label, _)| label.chars().count())
        .max()
        .unwrap_or(18)
        .min(SPACES.len());

    let desired_w = area.width.saturating_sub(6).clamp(48, 74).min(area.width);
    let max_val_width = usize::from(desired_w)
        .saturating_sub(4 + 3 + label_width + 2 + 2)
        .max(8);

    let mut body_lines: Vec<Line<'_>> = Vec::with_capacity(11);
    let mut cursor_row: u16 = 0;

    for (idx, (label, value)) in rows.into_iter().enumerate() {
        let is_selected = idx == settings.selected_idx;
        if is_selected {
            cursor_row = body_lines.len() as u16;
        }
        let pad_len = label_width
            .saturating_sub(label.chars().count())
            .min(SPACES.len());

        let (cursor_span, label_style, value_style) = if is_selected {
            (
                Span::styled(
                    tokens.cursor_marker(),
                    Style::default()
                        .fg(primary_color)
                        .add_modifier(Modifier::BOLD),
                ),
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
                Style::default().fg(text_color).add_modifier(Modifier::BOLD),
            )
        } else {
            (
                Span::raw("   "),
                Style::default().fg(text_muted),
                Style::default().fg(text_color),
            )
        };

        let display_value = truncate_with_ellipsis(&value, max_val_width);
        body_lines.push(Line::from(vec![
            cursor_span,
            Span::styled(label, label_style),
            Span::raw(&SPACES[..pad_len]),
            Span::raw("  "),
            Span::styled(display_value, value_style),
        ]));
    }

    let inner_sep_w = usize::from(desired_w.saturating_sub(7)).clamp(8, 44);
    let sep_line = format!("   {}", "─".repeat(inner_sep_w));
    body_lines.push(Line::from(Span::styled(
        sep_line,
        Style::default().fg(text_dim),
    )));

    let is_wizard_selected = settings.selected_idx == 8;
    if is_wizard_selected {
        cursor_row = body_lines.len() as u16;
    }
    body_lines.push(Line::from(vec![
        if is_wizard_selected {
            Span::styled(
                tokens.cursor_marker(),
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Span::raw("   ")
        },
        Span::styled(
            t.tui.settings_row_wizard,
            if is_wizard_selected {
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
            } else {
                Style::default().fg(secondary_color)
            },
        ),
    ]));

    let desired_h = (body_lines.len() as u16)
        .saturating_add(6)
        .min(area.height.saturating_sub(2).max(1));
    let Some(popup_area) = centered_popup(area, desired_w, desired_h) else {
        return;
    };

    frame.render_widget(Clear, popup_area);

    let block = modal_block(t.tui.modal_settings_title, primary_color, state, popup_area);
    let inner_area = block.inner(popup_area);
    frame.render_widget(block, popup_area);

    if inner_area.width == 0 || inner_area.height == 0 {
        return;
    }

    let (list_area, footer_area) = split_modal_footer(inner_area);
    let scroll_y = scroll_for_cursor(list_area.height, cursor_row);

    frame.render_widget(Paragraph::new(body_lines).scroll((scroll_y, 0)), list_area);

    if let Some(footer) = footer_area {
        let hint = super::common::modal_hint_line(
            t.tui.modal_settings_hint,
            &tokens,
            primary_color,
            text_muted,
            text_dim,
            Style::default()
                .fg(secondary_color)
                .add_modifier(Modifier::BOLD),
        );
        frame.render_widget(Paragraph::new(hint).alignment(Alignment::Center), footer);
    }
}

fn render_wallpaper_input_modal(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    input_state: &WallpaperInputState,
) {
    let t = get_translations(state.config.language);
    let (primary_color, _) = state.ui_colors();
    let text_color = state.text_color();
    let text_muted = state.text_muted();
    let text_dim = state.text_dim();
    let tokens = super::common::UiTokens::from_state(state);

    let desired_w = ((u32::from(area.width) * 75) / 100) as u16;
    let Some(popup_area) = centered_popup(area, desired_w.max(36.min(area.width)), 10) else {
        return;
    };
    frame.render_widget(Clear, popup_area);

    let block = modal_block(
        t.tui.wallpaper_input_title,
        primary_color,
        state,
        popup_area,
    );
    let inner_area = block.inner(popup_area);
    frame.render_widget(block, popup_area);

    if inner_area.width == 0 || inner_area.height == 0 {
        return;
    }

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

    let inner_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Min(2),
            Constraint::Length(1),
            Constraint::Min(2),
        ])
        .split(inner_area);

    let prompt_line = Line::from(vec![
        Span::raw("  "),
        Span::styled(
            t.tui.wallpaper_input_prompt,
            Style::default().fg(text_muted),
        ),
    ]);
    frame.render_widget(
        Paragraph::new(prompt_line).wrap(Wrap { trim: false }),
        inner_chunks[0],
    );

    let input_line = Line::from(vec![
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
    ]);
    frame.render_widget(Paragraph::new(input_line), inner_chunks[1]);

    let mut bottom_lines = Vec::with_capacity(2);
    if let Some(ref err) = input_state.error_msg {
        let err_color = if state.is_dark_mode() {
            Color::LightRed
        } else {
            Color::Rgb(180, 20, 20)
        };
        bottom_lines.push(Line::from(vec![
            Span::styled(
                "  [!] ",
                Style::default().fg(err_color).add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                err.as_str(),
                Style::default().fg(err_color).add_modifier(Modifier::BOLD),
            ),
        ]));
    }
    let mut hint_line = super::common::modal_hint_line(
        t.tui.wallpaper_input_hint,
        &tokens,
        primary_color,
        text_muted,
        text_dim,
        Style::default().fg(text_dim),
    );
    hint_line.spans.insert(0, Span::raw("  "));
    bottom_lines.push(hint_line);
    frame.render_widget(
        Paragraph::new(bottom_lines).wrap(Wrap { trim: false }),
        inner_chunks[2],
    );
}

fn render_contrast_input_modal(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    cs: &ContrastInputState,
) {
    let t = get_translations(state.config.language);
    let (primary_color, secondary_color) = state.ui_colors();
    let text_color = state.text_color();
    let text_muted = state.text_muted();
    let text_dim = state.text_dim();
    let is_dark = state.is_dark_mode();

    let Some(popup_area) = centered_popup(area, 58, 11) else {
        return;
    };
    frame.render_widget(Clear, popup_area);

    let block = modal_block(t.tui.contrast_input_title, primary_color, state, popup_area);
    let inner_area = block.inner(popup_area);
    frame.render_widget(block, popup_area);

    if inner_area.width == 0 || inner_area.height == 0 {
        return;
    }

    let parsed_val = parse_contrast_input(&cs.input);
    let slider_val = parsed_val.unwrap_or_else(|| state.effective_palette_options().contrast_level);
    let track_steps: usize = if inner_area.width >= 48 { 20 } else { 12 };
    let knob_pos = ((slider_val + 1.0) * 0.5 * track_steps as f64)
        .round()
        .clamp(0.0, track_steps as f64) as usize;
    let left_track = "━".repeat(knob_pos);
    let right_track = "━".repeat(track_steps.saturating_sub(knob_pos));

    let (before, after) = if cs.input.is_char_boundary(cs.cursor_pos) {
        (&cs.input[..cs.cursor_pos], &cs.input[cs.cursor_pos..])
    } else {
        (cs.input.as_str(), "")
    };
    let field_border_color = if cs.error_msg.is_some() {
        if is_dark {
            Color::LightRed
        } else {
            Color::Rgb(185, 25, 25)
        }
    } else {
        primary_color
    };

    let mut slider_spans = vec![
        Span::styled("-1.0 ", Style::default().fg(text_dim)),
        Span::styled(left_track, Style::default().fg(secondary_color)),
        Span::styled(
            "●",
            Style::default()
                .fg(primary_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(right_track, Style::default().fg(text_dim)),
        Span::styled(" +1.0  ", Style::default().fg(text_dim)),
        Span::styled(
            "[ ",
            Style::default()
                .fg(field_border_color)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            before,
            Style::default().fg(text_color).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            "█",
            Style::default()
                .fg(field_border_color)
                .add_modifier(Modifier::SLOW_BLINK),
        ),
        Span::styled(
            after,
            Style::default().fg(text_color).add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            " ]",
            Style::default()
                .fg(field_border_color)
                .add_modifier(Modifier::BOLD),
        ),
    ];
    let slider_line = Line::from(std::mem::take(&mut slider_spans));

    let mut preset_spans = vec![
        Span::styled(
            t.tui.contrast_input_presets,
            Style::default().fg(text_muted),
        ),
        Span::raw("  "),
    ];
    let (active_bg, active_fg) = if let Some(scheme) = state.active_scheme() {
        (
            Some(Color::from(scheme.primary_container)),
            Color::from(scheme.on_primary_container),
        )
    } else {
        (None, primary_color)
    };
    for (idx, &preset) in CONTRAST_PRESETS.iter().enumerate() {
        if idx > 0 {
            preset_spans.push(Span::raw("  "));
        }
        let label = if preset.abs() < 0.0005 {
            " 0.00 ".to_string()
        } else {
            format!(" {preset:+.2} ")
        };
        let is_active = parsed_val.is_some_and(|v| (v - preset).abs() < 0.005);
        let style = if is_active {
            let mut s = Style::default().fg(active_fg).add_modifier(Modifier::BOLD);
            if let Some(bg) = active_bg {
                s = s.bg(bg);
            }
            s
        } else {
            Style::default().fg(text_muted)
        };
        preset_spans.push(Span::styled(label, style));
    }
    let presets_line = Line::from(preset_spans);

    let feedback_line = if let Some(ref err) = cs.error_msg {
        let err_color = if is_dark {
            Color::LightRed
        } else {
            Color::Rgb(185, 25, 25)
        };
        Line::from(vec![
            Span::styled(
                "[!] ",
                Style::default().fg(err_color).add_modifier(Modifier::BOLD),
            ),
            Span::styled(err.as_str(), Style::default().fg(err_color)),
        ])
    } else if let Some(scheme) = state.active_scheme() {
        let text_ratio = scheme.on_surface.contrast_ratio(&scheme.surface);
        let text_lvl = scheme.on_surface.wcag_level(&scheme.surface);
        let accent_ratio = scheme.on_primary.contrast_ratio(&scheme.primary);
        let lvl_color = match (text_lvl, is_dark) {
            (crate::core::color::WcagLevel::Aaa, true) => Color::LightGreen,
            (crate::core::color::WcagLevel::Aaa, false) => Color::Rgb(20, 125, 45),
            (crate::core::color::WcagLevel::Aa, true) => Color::LightCyan,
            (crate::core::color::WcagLevel::Aa, false) => Color::Rgb(0, 110, 140),
            (crate::core::color::WcagLevel::AaLarge, true) => Color::Yellow,
            (crate::core::color::WcagLevel::AaLarge, false) => Color::Rgb(165, 105, 0),
            (crate::core::color::WcagLevel::Fail, true) => Color::LightRed,
            (crate::core::color::WcagLevel::Fail, false) => Color::Rgb(185, 25, 25),
        };
        Line::from(vec![
            Span::styled(
                " Aa ",
                Style::default()
                    .fg(Color::from(scheme.on_surface))
                    .bg(Color::from(scheme.surface))
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
            Span::styled(
                t.tui.contrast_input_preview_text,
                Style::default().fg(text_muted),
            ),
            Span::raw(" "),
            Span::styled(
                format!("{text_ratio:.1}:1"),
                Style::default().fg(text_color).add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
            Span::styled(
                format!("[{}]", text_lvl.as_badge()),
                Style::default().fg(lvl_color).add_modifier(Modifier::BOLD),
            ),
            Span::styled("  ·  ", Style::default().fg(text_dim)),
            Span::styled(
                " Aa ",
                Style::default()
                    .fg(Color::from(scheme.on_primary))
                    .bg(Color::from(scheme.primary))
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
            Span::styled(
                t.tui.contrast_input_preview_accent,
                Style::default().fg(text_muted),
            ),
            Span::raw(" "),
            Span::styled(
                format!("{accent_ratio:.1}:1"),
                Style::default().fg(text_color).add_modifier(Modifier::BOLD),
            ),
        ])
    } else {
        Line::raw("")
    };

    let hint_line = Line::from(Span::styled(
        t.tui.contrast_input_hint,
        Style::default().fg(text_dim),
    ));

    let mut lines = Vec::with_capacity(7);
    lines.push(slider_line);
    if inner_area.height >= 5 {
        lines.push(Line::raw(""));
    }
    lines.push(presets_line);
    if inner_area.height >= 6 {
        lines.push(Line::raw(""));
    }
    lines.push(feedback_line);
    if inner_area.height >= 7 {
        lines.push(Line::raw(""));
    }
    lines.push(hint_line);

    frame.render_widget(
        Paragraph::new(lines).alignment(Alignment::Center),
        inner_area,
    );
}

#[cfg(feature = "registry")]
fn render_confirm_modal(
    frame: &mut Frame,
    area: Rect,
    state: &AppState,
    modal: &ConfirmModalState,
) {
    let t = get_translations(state.config.language);
    let (primary_color, secondary_color) = state.ui_colors();
    let text_color = state.text_color();
    let text_muted = state.text_muted();
    let text_dim = state.text_dim();
    let tokens = super::common::UiTokens::from_state(state);

    let mut body_lines: Vec<Line<'_>> = vec![Line::raw("")];
    match &modal.action {
        crate::tui::app::ConfirmAction::InstallProgram { prepared, .. }
        | crate::tui::app::ConfirmAction::WizardInstall { prepared, .. }
            if !prepared.is_empty() =>
        {
            body_lines.push(Line::from(vec![
                Span::raw("  "),
                Span::styled(
                    t.tui.registry_modal_install_intro,
                    Style::default().fg(text_muted),
                ),
            ]));
            body_lines.push(Line::raw(""));

            for item in prepared {
                let pv = &item.preview;
                let ver_label = if pv.template_version == 0 {
                    format!(
                        "  ({} v{})",
                        t.tui.registry_modal_rule_label, pv.rule_version
                    )
                } else {
                    format!(
                        "  ({} v{} · {} v{})",
                        t.tui.registry_modal_rule_label,
                        pv.rule_version,
                        t.tui.registry_modal_template_label,
                        pv.template_version
                    )
                };
                body_lines.push(Line::from(vec![
                    Span::styled(
                        if tokens.is_expressive {
                            "  ● "
                        } else {
                            "  ▸ "
                        },
                        Style::default()
                            .fg(primary_color)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        pv.name.as_str(),
                        Style::default().fg(text_color).add_modifier(Modifier::BOLD),
                    ),
                    Span::raw("  "),
                    Span::styled(
                        format!("[{}]", pv.repo),
                        Style::default().fg(secondary_color),
                    ),
                    Span::styled(ver_label, Style::default().fg(text_dim)),
                ]));
                if let Some(ref out) = pv.output_path {
                    body_lines.push(Line::from(vec![
                        Span::styled("    • ", Style::default().fg(text_dim)),
                        Span::styled(
                            t.tui.registry_modal_field_output,
                            Style::default().fg(secondary_color),
                        ),
                        Span::raw(" "),
                        Span::styled(out.as_str(), Style::default().fg(text_color)),
                    ]));
                }
                if let Some(ref target) = pv.target_config {
                    body_lines.push(Line::from(vec![
                        Span::styled("    • ", Style::default().fg(text_dim)),
                        Span::styled(
                            t.tui.registry_modal_field_target,
                            Style::default().fg(secondary_color),
                        ),
                        Span::raw(" "),
                        Span::styled(target.as_str(), Style::default().fg(text_muted)),
                    ]));
                }
                for file in &pv.extra_files {
                    body_lines.push(Line::from(vec![
                        Span::styled("    • ", Style::default().fg(text_dim)),
                        Span::styled(
                            t.tui.registry_modal_field_extra_file,
                            Style::default().fg(secondary_color),
                        ),
                        Span::raw(" "),
                        Span::styled(file.display_summary(), Style::default().fg(text_color)),
                    ]));
                    if let Some(ref target) = file.target_config {
                        body_lines.push(Line::from(vec![
                            Span::styled("      → ", Style::default().fg(text_dim)),
                            Span::styled(
                                t.tui.registry_modal_field_target,
                                Style::default().fg(secondary_color),
                            ),
                            Span::raw(" "),
                            Span::styled(target.as_str(), Style::default().fg(text_muted)),
                        ]));
                    }
                }
                for patch_summary in crate::registry::grouped_patch_summaries(&pv.patches) {
                    body_lines.push(Line::from(vec![
                        Span::styled("    • ", Style::default().fg(text_dim)),
                        Span::styled(
                            t.tui.registry_modal_field_patch,
                            Style::default().fg(secondary_color),
                        ),
                        Span::raw(" "),
                        Span::styled(patch_summary, Style::default().fg(text_color)),
                    ]));
                }
                if let Some(ref cmd) = pv.reload_cmd {
                    body_lines.push(Line::from(vec![
                        Span::styled(
                            "    ⚠ ",
                            Style::default()
                                .fg(Color::Yellow)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::styled(
                            t.tui.registry_modal_field_hook,
                            Style::default()
                                .fg(Color::Yellow)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::raw(" "),
                        Span::styled(
                            cmd.as_str(),
                            Style::default()
                                .fg(Color::Yellow)
                                .add_modifier(Modifier::BOLD),
                        ),
                    ]));
                }
                if pv.has_local_conflict {
                    body_lines.push(Line::from(vec![
                        Span::raw("    "),
                        Span::styled(
                            t.tui.registry_modal_conflict_hint,
                            Style::default()
                                .fg(Color::Yellow)
                                .add_modifier(Modifier::BOLD),
                        ),
                    ]));
                }
                body_lines.push(Line::raw(""));
            }
        }
        _ => {
            for line in &modal.warning_lines {
                if line.starts_with("• ") {
                    body_lines.push(Line::from(vec![
                        Span::raw("    "),
                        Span::styled("• ", Style::default().fg(secondary_color)),
                        Span::styled(
                            line.trim_start_matches("• "),
                            Style::default().fg(text_color).add_modifier(Modifier::BOLD),
                        ),
                    ]));
                } else {
                    let is_warning = line.starts_with('⚠')
                        || line.starts_with("WARNING")
                        || line.contains("Modified");
                    let style = if is_warning {
                        Style::default()
                            .fg(Color::Yellow)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(text_muted)
                    };
                    body_lines.push(Line::from(vec![
                        Span::raw("  "),
                        Span::styled(line.as_str(), style),
                    ]));
                }
            }
            body_lines.push(Line::raw(""));
        }
    }

    if modal.show_yellow_hook_warning {
        body_lines.push(Line::from(vec![
            Span::raw("  "),
            Span::styled(
                t.tui.registry_hook_yellow_warning,
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            ),
        ]));
        body_lines.push(Line::raw(""));
    }

    let modal_width = area.width.saturating_sub(6).clamp(52, 86).min(area.width);
    let max_h = area.height.saturating_sub(2).max(1);
    let modal_height = (body_lines.len() as u16)
        .saturating_add(8)
        .min(max_h)
        .max(9.min(area.height));
    let Some(popup_area) = centered_popup(area, modal_width, modal_height) else {
        return;
    };

    frame.render_widget(Clear, popup_area);

    let border_color = if modal.default_cancel || modal.show_yellow_hook_warning {
        Color::Yellow
    } else {
        primary_color
    };
    let block = modal_block(modal.title.as_str(), border_color, state, popup_area);
    let inner_area = block.inner(popup_area);
    frame.render_widget(block, popup_area);

    if inner_area.height == 0 || inner_area.width == 0 {
        return;
    }

    let footer_h = if inner_area.height >= 4 { 2 } else { 1 };
    let modal_chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(footer_h)])
        .split(inner_area);

    let wrap_w = usize::from(modal_chunks[0].width.max(1));
    let total_rows: usize = body_lines
        .iter()
        .map(|l| l.width().max(1).div_ceil(wrap_w))
        .sum();
    let max_scroll =
        (total_rows.min(usize::from(u16::MAX)) as u16).saturating_sub(modal_chunks[0].height);
    let effective_scroll = modal.scroll.min(max_scroll);

    frame.render_widget(
        Paragraph::new(body_lines)
            .wrap(Wrap { trim: false })
            .scroll((effective_scroll, 0)),
        modal_chunks[0],
    );

    let confirm_style = if !modal.focus_cancel {
        Style::default()
            .fg(Color::Black)
            .bg(primary_color)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(text_muted)
    };
    let cancel_style = if modal.focus_cancel {
        Style::default()
            .fg(Color::Black)
            .bg(Color::Yellow)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(text_muted)
    };
    let button_line = Line::from(vec![
        Span::styled(format!(" [ {} ] ", t.tui.btn_confirm), confirm_style),
        Span::raw("   "),
        Span::styled(format!(" [ {} ] ", t.tui.btn_cancel), cancel_style),
    ])
    .alignment(Alignment::Center);

    let hint_text = if max_scroll > 0 {
        format!(
            "{}   [↑/↓] {}",
            t.tui.registry_confirm_hint, t.tui.scroll_hint
        )
    } else {
        t.tui.registry_confirm_hint.to_string()
    };
    let footer_lines = if footer_h >= 2 {
        vec![
            button_line,
            super::common::modal_hint_line(
                hint_text.as_str(),
                &tokens,
                primary_color,
                text_muted,
                text_dim,
                Style::default()
                    .fg(secondary_color)
                    .add_modifier(Modifier::BOLD),
            )
            .alignment(Alignment::Center),
        ]
    } else {
        vec![button_line]
    };
    frame.render_widget(Paragraph::new(footer_lines), modal_chunks[1]);
}

fn render_help_modal(frame: &mut Frame, area: Rect, state: &AppState) {
    let t = get_translations(state.config.language);
    let (primary_color, secondary_color) = state.ui_colors();
    let text_color = state.text_color();
    let text_muted = state.text_muted();
    let text_dim = state.text_dim();
    let tokens = super::common::UiTokens::from_state(state);

    let key_style = Style::default()
        .fg(primary_color)
        .add_modifier(Modifier::BOLD);
    let sec_style = Style::default()
        .fg(secondary_color)
        .add_modifier(Modifier::BOLD);

    let mut lines: Vec<Line<'_>> = vec![
        Line::from(vec![
            Span::raw("  "),
            Span::styled(t.tui.help_sec_global, sec_style),
        ]),
        help_row("← / →, 1-4", t.tui.help_key_tabs, key_style, text_color),
        help_row("s / F2", t.tui.help_key_settings, key_style, text_color),
        help_row("F1 / ?", t.tui.help_key_help, key_style, text_color),
        help_row("q / Esc", t.tui.help_key_quit, key_style, text_color),
        Line::raw(""),
    ];

    let tab_name = match state.current_step {
        Step::Theme => t.tui.tab_theme,
        Step::Preview => t.tui.tab_preview,
        Step::Apps => t.tui.tab_apps,
        Step::Apply => t.tui.tab_apply,
    };
    lines.push(Line::from(vec![
        Span::raw("  "),
        Span::styled(format!("{} ({})", t.tui.help_sec_tab, tab_name), sec_style),
    ]));

    match state.current_step {
        Step::Theme => {
            lines.push(help_row(
                "↑ / ↓",
                t.tui.help_theme_nav,
                key_style,
                text_color,
            ));
            lines.push(help_row(
                "Enter / Space",
                t.tui.help_theme_activate,
                key_style,
                text_color,
            ));
            lines.push(help_row(
                "[ / ]",
                t.tui.help_theme_step,
                key_style,
                text_color,
            ));
            lines.push(help_row(
                "- / +",
                t.tui.help_theme_contrast,
                key_style,
                text_color,
            ));
            lines.push(help_row(
                "w / o",
                t.tui.help_theme_quick_path,
                key_style,
                text_color,
            ));
            #[cfg(feature = "wallpaper")]
            lines.push(help_row(
                "r",
                t.tui.help_theme_quick_auto,
                key_style,
                text_color,
            ));
            lines.push(help_row(
                "p / v",
                t.tui.help_theme_quick_pickers,
                key_style,
                text_color,
            ));
            lines.push(help_row(
                "t",
                t.tui.help_theme_quick_mode,
                key_style,
                text_color,
            ));
            lines.push(help_row(
                "c",
                t.tui.help_theme_quick_seed,
                key_style,
                text_color,
            ));
            lines.push(help_row(
                "Tab / m",
                t.tui.help_theme_quick_monitor,
                key_style,
                text_color,
            ));
        }
        Step::Preview => {
            lines.push(help_row(
                "Tab / Space",
                t.tui.help_preview_toggle,
                key_style,
                text_color,
            ));
        }
        Step::Apps => {
            lines.push(help_row(
                "↑ / ↓",
                t.tui.help_apps_nav,
                key_style,
                text_color,
            ));
            lines.push(help_row(
                "Space / Enter",
                t.tui.help_apps_toggle,
                key_style,
                text_color,
            ));
            lines.push(help_row("x", t.tui.help_apps_hook, key_style, text_color));
            #[cfg(feature = "registry")]
            lines.push(Line::from(vec![
                Span::raw("   "),
                Span::styled(t.tui.help_apps_registry, Style::default().fg(text_muted)),
            ]));
        }
        Step::Apply => {
            lines.push(help_row(
                "Enter",
                t.tui.help_apply_run,
                key_style,
                text_color,
            ));
            lines.push(help_row(
                "↑ / ↓, PgUp/Dn",
                t.tui.help_apply_scroll,
                key_style,
                text_color,
            ));
        }
    }

    let desired_w = area.width.saturating_sub(6).clamp(48, 76).min(area.width);
    let desired_h = (lines.len() as u16)
        .saturating_add(6)
        .min(area.height.saturating_sub(2).max(1));
    let Some(popup_area) = centered_popup(area, desired_w, desired_h) else {
        return;
    };

    frame.render_widget(Clear, popup_area);

    let block = modal_block(t.tui.modal_help_title, primary_color, state, popup_area);
    let inner_area = block.inner(popup_area);
    frame.render_widget(block, popup_area);

    if inner_area.width == 0 || inner_area.height == 0 {
        return;
    }

    let (body_area, footer_area) = split_modal_footer(inner_area);
    let help_wrap_w = usize::from(body_area.width.max(1));
    let help_total_rows: usize = lines
        .iter()
        .map(|l| l.width().max(1).div_ceil(help_wrap_w))
        .sum();
    let help_max_scroll =
        (help_total_rows.min(usize::from(u16::MAX)) as u16).saturating_sub(body_area.height);
    let help_effective_scroll = state.help_scroll.min(help_max_scroll);
    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .scroll((help_effective_scroll, 0)),
        body_area,
    );

    if let Some(footer) = footer_area {
        let hint = super::common::modal_hint_line(
            t.tui.modal_help_hint,
            &tokens,
            primary_color,
            text_muted,
            text_dim,
            Style::default()
                .fg(secondary_color)
                .add_modifier(Modifier::BOLD),
        );
        frame.render_widget(Paragraph::new(hint).alignment(Alignment::Center), footer);
    }
}

fn help_row<'a>(
    keys: &'static str,
    desc: &'static str,
    key_style: Style,
    text_color: Color,
) -> Line<'a> {
    let pad_len = 16usize
        .saturating_sub(keys.chars().count())
        .min(SPACES.len());
    Line::from(vec![
        Span::raw("   "),
        Span::styled(keys, key_style),
        Span::raw(&SPACES[..pad_len]),
        Span::styled(desc, Style::default().fg(text_color)),
    ])
}

fn split_modal_footer(inner_area: Rect) -> (Rect, Option<Rect>) {
    if inner_area.height >= 3 {
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([Constraint::Min(1), Constraint::Length(1)])
            .split(inner_area);
        (chunks[0], Some(chunks[1]))
    } else {
        (inner_area, None)
    }
}

fn active_marker(
    is_active: bool,
    tokens: &super::common::UiTokens,
    primary_color: Color,
    text_dim: Color,
) -> Span<'static> {
    if is_active {
        Span::styled(
            tokens.radio_marker(true),
            Style::default()
                .fg(primary_color)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(tokens.radio_marker(false), Style::default().fg(text_dim))
    }
}

fn variant_description(variant: SchemeVariant, t: &'static Translations) -> &'static str {
    match variant {
        SchemeVariant::Content => t.tui.variant_desc_content,
        SchemeVariant::TonalSpot => t.tui.variant_desc_tonal_spot,
        SchemeVariant::Vibrant => t.tui.variant_desc_vibrant,
        SchemeVariant::Expressive => t.tui.variant_desc_expressive,
        SchemeVariant::Fidelity => t.tui.variant_desc_fidelity,
        SchemeVariant::Monochrome => t.tui.variant_desc_monochrome,
        SchemeVariant::Neutral => t.tui.variant_desc_neutral,
        SchemeVariant::Rainbow => t.tui.variant_desc_rainbow,
        SchemeVariant::FruitSalad => t.tui.variant_desc_fruit_salad,
    }
}
