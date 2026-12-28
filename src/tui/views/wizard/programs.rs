//! Wizard step 3: catalog program selection with remote/local badges.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

#[cfg(feature = "registry")]
use crate::config::Language;
use crate::i18n::Translations;
use crate::tui::app::{AppState, WizardState};

use super::{SPACES, scroll_for_cursor};

pub(super) fn render_step_programs(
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
        t.wizard.programs_title,
        true,
        &tokens,
        text_muted,
    );

    let catalog = &wizard.catalog;

    #[cfg(feature = "registry")]
    let has_notice = state.registry_notice.is_some();
    #[cfg(not(feature = "registry"))]
    let has_notice = false;
    let base_row = if has_notice { 4u16 } else { 3u16 };
    let inner_height = area.height.saturating_sub(2);
    let cursor_row = base_row.saturating_add(wizard.selected_idx as u16);
    let scroll_y = scroll_for_cursor(inner_height, cursor_row);

    let (first_entry_idx, end_entry_idx, include_header, effective_scroll) = if catalog.is_empty() {
        (0, 0, true, scroll_y)
    } else if scroll_y >= base_row {
        let start = ((scroll_y - base_row) as usize).min(catalog.len());
        let end = start
            .saturating_add((inner_height as usize).saturating_add(1))
            .min(catalog.len());
        (start, end, false, 0)
    } else {
        let max_visible_entries = (inner_height as usize)
            .saturating_add(scroll_y as usize)
            .saturating_add(1);
        (0, max_visible_entries.min(catalog.len()), true, scroll_y)
    };

    let mut lines = Vec::with_capacity((end_entry_idx - first_entry_idx) + 5);
    if include_header {
        lines.push(Line::raw(""));
        lines.push(Line::from(vec![
            Span::raw("   "),
            Span::styled(
                t.wizard.programs_desc,
                Style::default()
                    .fg(secondary_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
        ]));

        #[cfg(feature = "registry")]
        if let Some(ref notice) = state.registry_notice {
            lines.push(Line::from(vec![
                Span::raw("   "),
                Span::styled(notice.as_str(), Style::default().fg(Color::Yellow)),
            ]));
        }
        lines.push(Line::raw(""));

        if catalog.is_empty() {
            lines.push(Line::from(vec![
                Span::raw("   "),
                Span::styled(t.tui.programs_empty, Style::default().fg(text_muted)),
            ]));
        }
    }

    for (idx, entry) in catalog[first_entry_idx..end_entry_idx]
        .iter()
        .enumerate()
        .map(|(off, e)| (first_entry_idx + off, e))
    {
        let is_current_cursor = wizard.selected_idx == idx;
        let is_checked = wizard
            .config
            .enabled_programs
            .iter()
            .any(|p| p.eq_ignore_ascii_case(&entry.id) || p.eq_ignore_ascii_case(&entry.name));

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

        #[cfg(feature = "registry")]
        let is_incompatible = matches!(
            entry.status,
            crate::registry::CatalogStatus::Available {
                compatible: false,
                ..
            }
        );
        #[cfg(not(feature = "registry"))]
        let is_incompatible = false;

        let check_span = if is_incompatible {
            Span::styled(
                tokens.incompat_marker(),
                Style::default().fg(Color::LightRed),
            )
        } else if is_checked {
            Span::styled(
                tokens.toggle_marker(true),
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Span::styled(tokens.toggle_marker(false), Style::default().fg(text_dim))
        };

        let name_style = if is_current_cursor {
            if tokens.is_expressive {
                Style::default()
                    .fg(primary_color)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default()
                    .fg(text_color)
                    .add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
            }
        } else if is_checked {
            Style::default().fg(text_color).add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(text_dim)
        };

        let pad_len = 14usize
            .saturating_sub(entry.name.chars().count())
            .min(SPACES.len());

        let mut row_spans = Vec::with_capacity(12);
        row_spans.push(cursor_span);
        row_spans.push(check_span);
        row_spans.push(Span::raw(" "));
        row_spans.push(Span::styled(&entry.name, name_style));
        row_spans.push(Span::raw(&SPACES[..pad_len]));
        let arrow_sep = if tokens.is_expressive {
            Span::styled(" ·  ", Style::default().fg(text_dim))
        } else {
            Span::styled(" ➔  ", Style::default().fg(secondary_color))
        };
        row_spans.push(arrow_sep);

        match &entry.status {
            #[cfg(feature = "registry")]
            crate::registry::CatalogStatus::Installed { repo, .. } => {
                let sec = Style::default().fg(secondary_color);
                row_spans.push(Span::styled("[", sec));
                row_spans.push(Span::styled(repo.as_str(), sec));
                row_spans.push(Span::styled("] ", sec));
                if let Some(ref p) = entry.output_path {
                    row_spans.push(Span::styled(p.as_str(), Style::default().fg(text_muted)));
                }
            }
            #[cfg(feature = "registry")]
            crate::registry::CatalogStatus::Available {
                repo,
                compatible: true,
            } => {
                if is_checked {
                    let dl_style = Style::default()
                        .fg(Color::LightGreen)
                        .add_modifier(Modifier::BOLD);
                    row_spans.push(Span::styled("[", dl_style));
                    row_spans.push(Span::styled(t.wizard.prog_badge_download, dl_style));
                    row_spans.push(Span::styled(" · ", dl_style));
                    row_spans.push(Span::styled(repo.as_str(), dl_style));
                    row_spans.push(Span::styled("]", dl_style));
                } else {
                    let sec = Style::default().fg(secondary_color);
                    row_spans.push(Span::styled("[↓ ", sec));
                    row_spans.push(Span::styled(repo.as_str(), sec));
                    row_spans.push(Span::styled("]", sec));
                }
                let desc = match state.config.language {
                    Language::Ru if !entry.description_ru.is_empty() => &entry.description_ru,
                    _ => &entry.description,
                };
                if !desc.is_empty() {
                    row_spans.push(Span::raw(" "));
                    row_spans.push(Span::styled(desc.as_str(), Style::default().fg(text_muted)));
                }
            }
            #[cfg(feature = "registry")]
            crate::registry::CatalogStatus::Available {
                repo,
                compatible: false,
            } => {
                let err_style = Style::default().fg(Color::LightRed);
                row_spans.push(Span::styled("[", err_style));
                row_spans.push(Span::styled(repo.as_str(), err_style));
                row_spans.push(Span::styled("] ", err_style));
                row_spans.push(Span::styled(t.tui.programs_badge_incompatible, err_style));
            }
            crate::registry::CatalogStatus::LocalCustom => {
                row_spans.push(Span::styled(
                    t.tui.programs_badge_local,
                    Style::default().fg(secondary_color),
                ));
                row_spans.push(Span::raw(" "));
                if let Some(ref p) = entry.output_path {
                    row_spans.push(Span::styled(p.as_str(), Style::default().fg(text_muted)));
                }
            }
            #[cfg(not(feature = "registry"))]
            _ => {}
        }

        lines.push(Line::from(row_spans));
    }

    frame.render_widget(
        Paragraph::new(lines)
            .block(block)
            .scroll((effective_scroll, 0)),
        area,
    );
}
