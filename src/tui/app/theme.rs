//! Step 1 (`Theme`) control rows, live-preview source/variant pickers, seed cycling, and contrast tuning.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::config::{TuiTheme, WallpaperBackend};
use crate::core::presets::{list_resolved_presets_from, resolve_preset_from};
use crate::core::{GeneratedPalette, PaletteOptions, RgbColor, SchemeVariant};
use crate::i18n::get_translations;

use super::{
    ActiveModal, AppState, ContrastInputState, PalettePreviewSnapshot, SourcePickerItem,
    SourcePickerState, ThemeControlRow, VariantPickerState,
};

/// Quick Material 3 contrast presets exposed inside `ActiveModal::ContrastInput`.
pub const CONTRAST_PRESETS: [f64; 4] = [-0.5, 0.0, 0.5, 1.0];

/// Formats a contrast value compactly for the manual input field (`0.00` or `+0.35` / `-0.50`).
#[must_use]
pub fn format_contrast_input(value: f64) -> String {
    if value.abs() < 0.0005 {
        "0.00".to_string()
    } else {
        format!("{value:+.2}")
    }
}

/// Parses a user-entered contrast string (accepting `.` or `,`) and validates `[-1.0, 1.0]`.
#[must_use]
pub fn parse_contrast_input(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let normalized = trimmed.replace(',', ".");
    let parsed = normalized.parse::<f64>().ok()?;
    PaletteOptions::validate_contrast(parsed).ok()
}

impl AppState {
    /// Returns the ordered list of visible interactive control rows for `Step::Theme`.
    #[must_use]
    pub fn visible_theme_rows(&self) -> Vec<ThemeControlRow> {
        let mut rows = vec![ThemeControlRow::Mode, ThemeControlRow::Source];
        if self.active_preset.is_none() {
            if self.active_monitors.len() > 1 {
                rows.push(ThemeControlRow::Monitor);
            }
            if self.seed_candidates.len() > 1
                || (cfg!(feature = "images")
                    && self.wallpaper_path.is_some()
                    && self.custom_seed_color.is_none())
            {
                rows.push(ThemeControlRow::Seed);
            }
            rows.push(ThemeControlRow::Variant);
            rows.push(ThemeControlRow::Contrast);
        }
        rows
    }

    /// Clamps `selected_theme_row` to the currently visible `Step::Theme` control rows.
    pub fn clamp_theme_row(&mut self) {
        let len = self.visible_theme_rows().len();
        if len == 0 {
            self.selected_theme_row = 0;
        } else if self.selected_theme_row >= len {
            self.selected_theme_row = len - 1;
        }
    }

    /// Captures a lossless snapshot of the current live palette state for modal rollback.
    #[must_use]
    pub fn capture_preview_snapshot(&self) -> PalettePreviewSnapshot {
        PalettePreviewSnapshot {
            palette: self.palette.clone(),
            active_preset: self.active_preset.clone(),
            active_preset_hash: self.active_preset_hash.clone(),
            wallpaper_path: self.wallpaper_path.clone(),
            custom_seed_color: self.custom_seed_color,
            seed_candidates: self.seed_candidates.clone(),
            selected_seed_idx: self.selected_seed_idx,
            session_scheme_variant: self.session_scheme_variant,
            session_contrast_level: self.session_contrast_level,
        }
    }

    /// Restores a previously captured palette snapshot verbatim without writing to disk.
    pub fn restore_preview_snapshot(&mut self, snap: PalettePreviewSnapshot) {
        self.palette = snap.palette;
        self.active_preset = snap.active_preset;
        self.active_preset_hash = snap.active_preset_hash;
        self.wallpaper_path = snap.wallpaper_path;
        self.custom_seed_color = snap.custom_seed_color;
        self.seed_candidates = snap.seed_candidates;
        self.selected_seed_idx = snap.selected_seed_idx;
        self.session_scheme_variant = snap.session_scheme_variant;
        self.session_contrast_level = snap.session_contrast_level;
        self.clamp_theme_row();
    }

    /// Opens the live-preview theme source & preset picker modal.
    pub fn open_source_picker(&mut self) {
        let snapshot = self.capture_preview_snapshot();
        let presets_dir = self.effective_presets_dir();
        let (presets, warnings) = list_resolved_presets_from(presets_dir.as_deref());
        let ordered_presets: Vec<_> = if let Some(active_id) = self.active_holiday {
            let (seasonal, regular): (Vec<_>, Vec<_>) = presets
                .into_iter()
                .partition(|preset| preset.info.holiday == Some(active_id));
            seasonal.into_iter().chain(regular).collect()
        } else {
            presets
        };

        let mut items = Vec::with_capacity(ordered_presets.len() + 2);
        #[cfg(feature = "wallpaper")]
        items.push(SourcePickerItem::AutoDetectWallpaper);
        items.push(SourcePickerItem::ManualWallpaperOrHex);
        let is_dark = self.is_dark_mode();
        for resolved in ordered_presets {
            let scheme = resolved.palette.scheme_for(is_dark);
            let swatches = [
                scheme.background,
                scheme.primary,
                scheme.secondary,
                scheme.tertiary,
            ];
            items.push(SourcePickerItem::Preset {
                info: resolved.info.clone(),
                swatches,
                resolved: Some(Box::new(resolved)),
            });
        }

        let selected_idx = if let Some(active_id) = self.active_preset.as_deref() {
            items
                .iter()
                .position(|item| {
                    matches!(
                        item,
                        SourcePickerItem::Preset { info, .. }
                            if info.id.eq_ignore_ascii_case(active_id)
                    )
                })
                .unwrap_or(0)
        } else if self.custom_seed_color.is_some()
            || (self.wallpaper_path.is_some()
                && self.config.wallpaper_backend == WallpaperBackend::Manual)
        {
            items
                .iter()
                .position(|item| matches!(item, SourcePickerItem::ManualWallpaperOrHex))
                .unwrap_or(0)
        } else {
            0
        };

        self.active_modal = Some(ActiveModal::SourcePicker(SourcePickerState {
            items,
            selected_idx,
            snapshot,
            warnings,
        }));
    }

    fn preview_source_picker_selection(&mut self) {
        enum PreviewTarget {
            Preset {
                id: String,
                resolved: Option<crate::core::presets::ResolvedPreset>,
            },
            Restore(PalettePreviewSnapshot),
        }

        let target = {
            let Some(ActiveModal::SourcePicker(ref state)) = self.active_modal else {
                return;
            };
            let Some(selected) = state.items.get(state.selected_idx) else {
                return;
            };
            match selected {
                SourcePickerItem::Preset { info, resolved, .. } => PreviewTarget::Preset {
                    id: info.id.clone(),
                    resolved: resolved.as_deref().cloned(),
                },
                #[cfg(feature = "wallpaper")]
                SourcePickerItem::AutoDetectWallpaper => {
                    PreviewTarget::Restore(state.snapshot.clone())
                }
                SourcePickerItem::ManualWallpaperOrHex => {
                    PreviewTarget::Restore(state.snapshot.clone())
                }
            }
        };

        match target {
            PreviewTarget::Preset { id, resolved } => {
                let res = match resolved {
                    Some(cached) => Ok(cached),
                    None => {
                        let presets_dir = self.effective_presets_dir();
                        resolve_preset_from(&id, presets_dir.as_deref())
                    }
                };
                match res {
                    Ok(resolved_preset) => {
                        self.palette = Some(resolved_preset.palette);
                        self.active_preset = Some(resolved_preset.info.id);
                        self.active_preset_hash = Some(resolved_preset.fingerprint);
                    }
                    Err(e) => {
                        let t = get_translations(self.config.language);
                        self.set_status(
                            format!("{} {}", t.tui.status_error_prefix, e.display_with(t)),
                            true,
                        );
                    }
                }
            }
            PreviewTarget::Restore(snapshot) => {
                self.restore_preview_snapshot(snapshot);
            }
        }
    }

    /// Handles keyboard input while `ActiveModal::SourcePicker` is open.
    pub fn handle_source_picker_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                let mut moved = false;
                if let Some(ActiveModal::SourcePicker(ref mut sp)) = self.active_modal
                    && sp.selected_idx > 0
                {
                    sp.selected_idx -= 1;
                    moved = true;
                }
                if moved {
                    self.preview_source_picker_selection();
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                let mut moved = false;
                if let Some(ActiveModal::SourcePicker(ref mut sp)) = self.active_modal
                    && sp.selected_idx + 1 < sp.items.len()
                {
                    sp.selected_idx += 1;
                    moved = true;
                }
                if moved {
                    self.preview_source_picker_selection();
                }
            }
            KeyCode::PageUp => {
                let mut moved = false;
                if let Some(ActiveModal::SourcePicker(ref mut sp)) = self.active_modal {
                    let next = sp.selected_idx.saturating_sub(5);
                    if next != sp.selected_idx {
                        sp.selected_idx = next;
                        moved = true;
                    }
                }
                if moved {
                    self.preview_source_picker_selection();
                }
            }
            KeyCode::PageDown => {
                let mut moved = false;
                if let Some(ActiveModal::SourcePicker(ref mut sp)) = self.active_modal
                    && !sp.items.is_empty()
                {
                    let next = sp.selected_idx.saturating_add(5).min(sp.items.len() - 1);
                    if next != sp.selected_idx {
                        sp.selected_idx = next;
                        moved = true;
                    }
                }
                if moved {
                    self.preview_source_picker_selection();
                }
            }
            KeyCode::Esc => {
                if let Some(ActiveModal::SourcePicker(sp)) = self.active_modal.take() {
                    self.restore_preview_snapshot(sp.snapshot);
                }
            }
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                if let Some(ActiveModal::SourcePicker(sp)) = self.active_modal.take() {
                    self.restore_preview_snapshot(sp.snapshot);
                }
            }
            KeyCode::Enter => {
                let Some(ActiveModal::SourcePicker(sp)) = self.active_modal.take() else {
                    return;
                };
                let selected = sp.items.get(sp.selected_idx).cloned();
                match selected {
                    Some(SourcePickerItem::Preset { info, resolved, .. }) => {
                        let t = get_translations(self.config.language);
                        let res = match resolved {
                            Some(cached) => Ok(*cached),
                            None => {
                                let presets_dir = self.effective_presets_dir();
                                resolve_preset_from(&info.id, presets_dir.as_deref())
                            }
                        };
                        match res {
                            Ok(resolved_preset) => {
                                let resolved_id = resolved_preset.info.id.clone();
                                self.palette = Some(resolved_preset.palette);
                                self.active_preset = Some(resolved_id.clone());
                                self.active_preset_hash = Some(resolved_preset.fingerprint);
                                self.wallpaper_path = None;
                                self.custom_seed_color = None;
                                self.seed_candidates.clear();
                                self.selected_seed_idx = 0;
                                self.config.preset = Some(resolved_id.clone());
                                self.clamp_theme_row();
                                if let Err(e) = self.save_config_target(&self.config) {
                                    self.set_status(
                                        format!(
                                            "{} {}",
                                            t.tui.status_config_save_error,
                                            e.display_with(t)
                                        ),
                                        true,
                                    );
                                } else {
                                    self.set_status(
                                        format!("{} {}", t.tui.preset_source, resolved_id),
                                        false,
                                    );
                                }
                            }
                            Err(e) => {
                                self.restore_preview_snapshot(sp.snapshot);
                                self.set_status(
                                    format!("{} {}", t.tui.status_error_prefix, e.display_with(t)),
                                    true,
                                );
                            }
                        }
                    }
                    Some(SourcePickerItem::ManualWallpaperOrHex) => {
                        self.restore_preview_snapshot(sp.snapshot);
                        self.open_wallpaper_input();
                    }
                    #[cfg(feature = "wallpaper")]
                    Some(SourcePickerItem::AutoDetectWallpaper) => {
                        self.restore_preview_snapshot(sp.snapshot);
                        if let Err(e) = self.switch_to_auto_and_reload() {
                            let t = get_translations(self.config.language);
                            self.set_status(
                                format!("{} {}", t.tui.status_auto_detect_error, e.display_with(t)),
                                true,
                            );
                        }
                        self.clamp_theme_row();
                    }
                    None => {
                        self.restore_preview_snapshot(sp.snapshot);
                    }
                }
            }
            _ => {}
        }
    }

    /// Opens the live-preview Material 3 scheme variant picker modal (dynamic mode only).
    pub fn open_variant_picker(&mut self) {
        if self.active_preset.is_some() {
            return;
        }
        let snapshot = self.capture_preview_snapshot();
        let current = self.effective_palette_options().variant;
        let selected_idx = SchemeVariant::ALL
            .iter()
            .position(|&v| v == current)
            .unwrap_or(0);

        self.active_modal = Some(ActiveModal::VariantPicker(VariantPickerState {
            selected_idx,
            snapshot,
        }));
    }

    fn preview_variant_selection(&mut self) {
        let Some(ActiveModal::VariantPicker(ref vp)) = self.active_modal else {
            return;
        };
        let Some(&variant) = SchemeVariant::ALL.get(vp.selected_idx) else {
            return;
        };
        let Some(seed) = vp
            .snapshot
            .custom_seed_color
            .or_else(|| vp.snapshot.palette.as_ref().map(|p| p.seed_color))
        else {
            return;
        };

        let mut options = self.effective_palette_options();
        options.variant = variant;
        self.palette = Some(GeneratedPalette::from_seed_color_with_options(
            seed.into(),
            options,
        ));
    }

    /// Handles keyboard input while `ActiveModal::VariantPicker` is open.
    pub fn handle_variant_picker_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                let mut moved = false;
                if let Some(ActiveModal::VariantPicker(ref mut vp)) = self.active_modal
                    && vp.selected_idx > 0
                {
                    vp.selected_idx -= 1;
                    moved = true;
                }
                if moved {
                    self.preview_variant_selection();
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                let mut moved = false;
                if let Some(ActiveModal::VariantPicker(ref mut vp)) = self.active_modal
                    && vp.selected_idx + 1 < SchemeVariant::ALL.len()
                {
                    vp.selected_idx += 1;
                    moved = true;
                }
                if moved {
                    self.preview_variant_selection();
                }
            }
            KeyCode::Esc => {
                if let Some(ActiveModal::VariantPicker(vp)) = self.active_modal.take() {
                    self.restore_preview_snapshot(vp.snapshot);
                }
            }
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                if let Some(ActiveModal::VariantPicker(vp)) = self.active_modal.take() {
                    self.restore_preview_snapshot(vp.snapshot);
                }
            }
            KeyCode::Enter => {
                let Some(ActiveModal::VariantPicker(vp)) = self.active_modal.take() else {
                    return;
                };
                let variant = SchemeVariant::ALL
                    .get(vp.selected_idx)
                    .copied()
                    .unwrap_or_default();
                self.config.scheme_variant = variant;
                self.session_scheme_variant = None;

                let seed = vp
                    .snapshot
                    .custom_seed_color
                    .or_else(|| vp.snapshot.palette.as_ref().map(|p| p.seed_color));
                if let Some(seed_color) = seed {
                    let options = self.effective_palette_options();
                    self.palette = Some(GeneratedPalette::from_seed_color_with_options(
                        seed_color.into(),
                        options,
                    ));
                }

                if let Err(e) = self.save_config_target(&self.config) {
                    let t = get_translations(self.config.language);
                    self.set_status(
                        format!("{} {}", t.tui.status_config_save_error, e.display_with(t)),
                        true,
                    );
                }
            }
            _ => {}
        }
    }

    /// Cycles theme mode forward (`Dark -> Light -> System -> Dark`) and persists `config.toml`.
    pub fn cycle_theme_mode(&mut self) {
        self.config.tui_theme = match self.config.tui_theme {
            TuiTheme::Dark => TuiTheme::Light,
            TuiTheme::Light => TuiTheme::System,
            TuiTheme::System => TuiTheme::Dark,
        };
        self.refresh_theme_mode();
        if let Err(e) = self.save_config_target(&self.config) {
            let t = get_translations(self.config.language);
            self.set_status(
                format!("{} {}", t.tui.status_config_save_error, e.display_with(t)),
                true,
            );
        }
    }

    /// Cycles theme mode backward (`Dark -> System -> Light -> Dark`) and persists `config.toml`.
    pub fn cycle_theme_mode_backward(&mut self) {
        self.config.tui_theme = match self.config.tui_theme {
            TuiTheme::Dark => TuiTheme::System,
            TuiTheme::Light => TuiTheme::Dark,
            TuiTheme::System => TuiTheme::Light,
        };
        self.refresh_theme_mode();
        if let Err(e) = self.save_config_target(&self.config) {
            let t = get_translations(self.config.language);
            self.set_status(
                format!("{} {}", t.tui.status_config_save_error, e.display_with(t)),
                true,
            );
        }
    }

    /// Quickly toggles between `Dark` and `Light` modes and persists `config.toml`.
    pub fn toggle_dark_light_quick(&mut self) {
        self.config.tui_theme = if self.is_dark_mode() {
            TuiTheme::Light
        } else {
            TuiTheme::Dark
        };
        self.refresh_theme_mode();
        if let Err(e) = self.save_config_target(&self.config) {
            let t = get_translations(self.config.language);
            self.set_status(
                format!("{} {}", t.tui.status_config_save_error, e.display_with(t)),
                true,
            );
        }
    }

    fn apply_contrast_value(&mut self, target: f64) {
        let clamped = target.clamp(-1.0, 1.0);
        let normalized = if clamped == 0.0 { 0.0 } else { clamped };
        self.config.contrast_level = normalized;
        self.session_contrast_level = None;

        if let Some(seed) = self.current_seed_color() {
            let options = self.effective_palette_options();
            self.palette = Some(GeneratedPalette::from_seed_color_with_options(
                seed.into(),
                options,
            ));
        }

        if let Err(e) = self.save_config_target(&self.config) {
            let t = get_translations(self.config.language);
            self.set_status(
                format!("{} {}", t.tui.status_config_save_error, e.display_with(t)),
                true,
            );
        }
    }

    /// Adjusts Material 3 contrast level by `delta`, rounding to hundredths in `[-1.0, 1.0]`.
    pub fn adjust_contrast(&mut self, delta: f64) {
        if self.active_preset.is_some() {
            return;
        }
        let current = self.effective_palette_options().contrast_level;
        let stepped = ((current + delta) * 100.0).round() / 100.0;
        self.apply_contrast_value(stepped);
    }

    /// Steps contrast forward by `+0.25`, wrapping from `1.0` back to `-1.0`.
    pub fn cycle_contrast_step(&mut self) {
        if self.active_preset.is_some() {
            return;
        }
        let current = self.effective_palette_options().contrast_level;
        let next = if current >= 0.99 {
            -1.0
        } else {
            ((current * 4.0 + 1e-6).floor() + 1.0) / 4.0
        };
        self.apply_contrast_value(next);
    }

    /// Opens the live-preview manual contrast input modal.
    pub fn open_contrast_input(&mut self) {
        if self.active_preset.is_some() {
            return;
        }
        let snapshot = self.capture_preview_snapshot();
        let current = self.effective_palette_options().contrast_level;
        let input = format_contrast_input(current);
        let cursor_pos = input.len();
        self.active_modal = Some(ActiveModal::ContrastInput(ContrastInputState {
            input,
            cursor_pos,
            error_msg: None,
            snapshot,
        }));
    }

    fn preview_contrast_value(&mut self, value: f64) {
        let seed = match self.active_modal.as_ref() {
            Some(ActiveModal::ContrastInput(cs)) => cs
                .snapshot
                .custom_seed_color
                .or_else(|| cs.snapshot.palette.as_ref().map(|p| p.seed_color)),
            _ => self.current_seed_color(),
        };
        let clamped = value.clamp(-1.0, 1.0);
        let normalized = if clamped == 0.0 { 0.0 } else { clamped };
        self.session_contrast_level = Some(normalized);
        if let Some(seed_color) = seed {
            let options = self.effective_palette_options();
            self.palette = Some(GeneratedPalette::from_seed_color_with_options(
                seed_color.into(),
                options,
            ));
        }
    }

    /// Handles keyboard input while `ActiveModal::ContrastInput` is open.
    pub fn handle_contrast_input_key(&mut self, key: KeyEvent) {
        if matches!(key.code, KeyCode::Esc)
            || (matches!(key.code, KeyCode::Char('c'))
                && key.modifiers.contains(KeyModifiers::CONTROL))
        {
            if let Some(ActiveModal::ContrastInput(cs)) = self.active_modal.take() {
                self.restore_preview_snapshot(cs.snapshot);
            }
            return;
        }

        let t = get_translations(self.config.language);
        match key.code {
            KeyCode::Enter => {
                let parsed = match self.active_modal.as_ref() {
                    Some(ActiveModal::ContrastInput(cs)) => parse_contrast_input(&cs.input),
                    _ => return,
                };
                match parsed {
                    Some(val) => {
                        self.active_modal = None;
                        self.apply_contrast_value(val);
                    }
                    None => {
                        if let Some(ActiveModal::ContrastInput(ref mut cs)) = self.active_modal {
                            cs.error_msg = Some(t.tui.contrast_input_error.to_string());
                        }
                    }
                }
            }
            KeyCode::Left | KeyCode::Right => {
                let delta = if matches!(key.code, KeyCode::Right) {
                    0.05
                } else {
                    -0.05
                };
                let fallback = self.effective_palette_options().contrast_level;
                let next = if let Some(ActiveModal::ContrastInput(ref mut cs)) = self.active_modal {
                    let base = parse_contrast_input(&cs.input).unwrap_or(fallback);
                    let stepped = (((base + delta) * 100.0).round() / 100.0).clamp(-1.0, 1.0);
                    let normalized = if stepped == 0.0 { 0.0 } else { stepped };
                    cs.input = format_contrast_input(normalized);
                    cs.cursor_pos = cs.input.len();
                    cs.error_msg = None;
                    Some(normalized)
                } else {
                    None
                };
                if let Some(val) = next {
                    self.preview_contrast_value(val);
                }
            }
            KeyCode::Up | KeyCode::Down | KeyCode::Tab | KeyCode::BackTab => {
                let forward = matches!(key.code, KeyCode::Up | KeyCode::Tab);
                let fallback = self.effective_palette_options().contrast_level;
                let next = if let Some(ActiveModal::ContrastInput(ref mut cs)) = self.active_modal {
                    let current = parse_contrast_input(&cs.input).unwrap_or(fallback);
                    let target = if forward {
                        CONTRAST_PRESETS
                            .iter()
                            .copied()
                            .find(|&p| p > current + 0.001)
                            .unwrap_or(CONTRAST_PRESETS[0])
                    } else {
                        CONTRAST_PRESETS
                            .iter()
                            .rev()
                            .copied()
                            .find(|&p| p < current - 0.001)
                            .unwrap_or(CONTRAST_PRESETS[CONTRAST_PRESETS.len() - 1])
                    };
                    cs.input = format_contrast_input(target);
                    cs.cursor_pos = cs.input.len();
                    cs.error_msg = None;
                    Some(target)
                } else {
                    None
                };
                if let Some(val) = next {
                    self.preview_contrast_value(val);
                }
            }
            KeyCode::Home => {
                if let Some(ActiveModal::ContrastInput(ref mut cs)) = self.active_modal {
                    cs.cursor_pos = 0;
                }
            }
            KeyCode::End => {
                if let Some(ActiveModal::ContrastInput(ref mut cs)) = self.active_modal {
                    cs.cursor_pos = cs.input.len();
                }
            }
            KeyCode::Backspace | KeyCode::Delete => {
                let maybe_preview =
                    if let Some(ActiveModal::ContrastInput(ref mut cs)) = self.active_modal {
                        if matches!(key.code, KeyCode::Backspace) {
                            if cs.cursor_pos > 0 && cs.input.is_char_boundary(cs.cursor_pos) {
                                let prev = cs.input[..cs.cursor_pos]
                                    .char_indices()
                                    .next_back()
                                    .map(|(idx, _)| idx)
                                    .unwrap_or(0);
                                cs.input.remove(prev);
                                cs.cursor_pos = prev;
                            }
                        } else if cs.cursor_pos < cs.input.len()
                            && cs.input.is_char_boundary(cs.cursor_pos)
                        {
                            cs.input.remove(cs.cursor_pos);
                        }
                        update_contrast_input_feedback(cs, t.tui.contrast_input_error)
                    } else {
                        None
                    };
                if let Some(val) = maybe_preview {
                    self.preview_contrast_value(val);
                }
            }
            KeyCode::Char(c)
                if (c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '+'))
                    && !key.modifiers.contains(KeyModifiers::CONTROL)
                    && !key.modifiers.contains(KeyModifiers::ALT) =>
            {
                let maybe_preview =
                    if let Some(ActiveModal::ContrastInput(ref mut cs)) = self.active_modal {
                        if cs.input.len() < 8 && cs.input.is_char_boundary(cs.cursor_pos) {
                            cs.input.insert(cs.cursor_pos, c);
                            cs.cursor_pos += c.len_utf8();
                        }
                        update_contrast_input_feedback(cs, t.tui.contrast_input_error)
                    } else {
                        None
                    };
                if let Some(val) = maybe_preview {
                    self.preview_contrast_value(val);
                }
            }
            _ => {}
        }
    }

    /// Cycles through extracted wallpaper seed candidates, lazily decoding on legacy cache hits.
    pub fn cycle_seed_candidate(&mut self, forward: bool) {
        if self.active_preset.is_some() {
            return;
        }

        #[cfg(feature = "images")]
        if self.seed_candidates.len() <= 1
            && self.custom_seed_color.is_none()
            && let Some(ref wall_path) = self.wallpaper_path
        {
            let path = std::path::Path::new(wall_path);
            if path.is_file() {
                let options = self.effective_palette_options();
                if let Ok((pal, extracted)) =
                    GeneratedPalette::from_image_path_with_candidates(path, options)
                {
                    let mut merged = Vec::with_capacity(5);
                    if let Some(current_seed) = self
                        .seed_candidates
                        .first()
                        .copied()
                        .or_else(|| self.palette.as_ref().map(|p| p.seed_color))
                    {
                        merged.push(current_seed);
                    }
                    for candidate in extracted {
                        if !merged.contains(&candidate) {
                            merged.push(candidate);
                            if merged.len() >= 5 {
                                break;
                            }
                        }
                    }
                    self.seed_candidates = merged.clone();
                    self.selected_seed_idx = 0;
                    if let Some((_, _, cached_cands)) = self.monitor_palettes.get_mut(path) {
                        *cached_cands = merged;
                    } else if let Some(hash) = crate::config::AppStateCache::compute_hash(path) {
                        self.monitor_palettes
                            .insert(path.to_path_buf(), (hash, pal, merged));
                    }
                }
            }
        }

        if self.seed_candidates.len() <= 1 {
            return;
        }

        let len = self.seed_candidates.len();
        self.selected_seed_idx = if forward {
            (self.selected_seed_idx + 1) % len
        } else if self.selected_seed_idx == 0 {
            len - 1
        } else {
            self.selected_seed_idx - 1
        };

        if let Some(&seed) = self.seed_candidates.get(self.selected_seed_idx) {
            let options: PaletteOptions = self.effective_palette_options();
            self.palette = Some(GeneratedPalette::from_seed_color_with_options(
                seed.into(),
                options,
            ));
        }
    }

    /// Opens the keyboard shortcuts help modal overlay.
    pub fn open_help_modal(&mut self) {
        self.help_scroll = 0;
        self.active_modal = Some(ActiveModal::Help);
    }

    /// Handles keyboard input while `ActiveModal::Help` is open.
    pub fn handle_help_modal_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.help_scroll = self.help_scroll.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.help_scroll = self.help_scroll.saturating_add(1);
            }
            KeyCode::PageUp => {
                self.help_scroll = self.help_scroll.saturating_sub(5);
            }
            KeyCode::PageDown => {
                self.help_scroll = self.help_scroll.saturating_add(5);
            }
            KeyCode::Esc
            | KeyCode::Char('?')
            | KeyCode::F(1)
            | KeyCode::Char('q')
            | KeyCode::Enter => {
                self.active_modal = None;
            }
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.active_modal = None;
            }
            _ => {}
        }
    }

    fn current_seed_color(&self) -> Option<RgbColor> {
        self.custom_seed_color
            .or_else(|| self.palette.as_ref().map(|p| p.seed_color))
    }
}

fn update_contrast_input_feedback(
    cs: &mut ContrastInputState,
    error_text: &'static str,
) -> Option<f64> {
    if let Some(val) = parse_contrast_input(&cs.input) {
        cs.error_msg = None;
        return Some(val);
    }
    let trimmed = cs.input.trim();
    let is_partial = matches!(
        trimmed,
        "" | "-" | "+" | "." | "," | "-." | "-," | "+." | "+,"
    );
    if is_partial {
        cs.error_msg = None;
    } else {
        cs.error_msg = Some(error_text.to_string());
    }
    None
}
