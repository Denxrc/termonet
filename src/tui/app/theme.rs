//! Step 1 (`Theme`) control rows, live-preview source/variant pickers, seed cycling, and contrast tuning.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::config::{TuiTheme, WallpaperBackend};
use crate::core::presets::{list_presets_from, resolve_preset_from};
use crate::core::{GeneratedPalette, PaletteOptions, RgbColor, SchemeVariant};
use crate::i18n::get_translations;

use super::{
    ActiveModal, AppState, PalettePreviewSnapshot, SourcePickerItem, SourcePickerState,
    ThemeControlRow, VariantPickerState,
};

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
        let (presets, warnings) = list_presets_from(presets_dir.as_deref());
        let ordered_presets: Vec<_> = if let Some(active_id) = self.active_holiday {
            let (seasonal, regular): (Vec<_>, Vec<_>) = presets
                .into_iter()
                .partition(|preset| preset.holiday == Some(active_id));
            seasonal.into_iter().chain(regular).collect()
        } else {
            presets
        };

        let mut items = Vec::with_capacity(ordered_presets.len() + 2);
        #[cfg(feature = "wallpaper")]
        items.push(SourcePickerItem::AutoDetectWallpaper);
        items.push(SourcePickerItem::ManualWallpaperOrHex);
        let is_dark = self.is_dark_mode();
        for preset in ordered_presets {
            let resolved_opt = resolve_preset_from(&preset.id, presets_dir.as_deref()).ok();
            let swatches = resolved_opt
                .as_ref()
                .map(|resolved| {
                    let scheme = resolved.palette.scheme_for(is_dark);
                    [
                        scheme.background,
                        scheme.primary,
                        scheme.secondary,
                        scheme.tertiary,
                    ]
                })
                .unwrap_or([
                    RgbColor::new(0x1e, 0x1e, 0x2e),
                    RgbColor::new(0x89, 0xb4, 0xfa),
                    RgbColor::new(0xa6, 0xe3, 0xa1),
                    RgbColor::new(0xf9, 0xe2, 0xaf),
                ]);
            items.push(SourcePickerItem::Preset {
                info: preset,
                swatches,
                resolved: resolved_opt.map(Box::new),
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
        let Some(ActiveModal::SourcePicker(ref state)) = self.active_modal else {
            return;
        };
        let Some(selected) = state.items.get(state.selected_idx).cloned() else {
            return;
        };
        let snapshot_clone = state.snapshot.clone();

        match selected {
            SourcePickerItem::Preset { info, resolved, .. } => {
                let res = match resolved {
                    Some(cached) => Ok(*cached),
                    None => {
                        let presets_dir = self.effective_presets_dir();
                        resolve_preset_from(&info.id, presets_dir.as_deref())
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
                        self.set_status(format!("{} {}", t.status_error_prefix, e), true);
                    }
                }
            }
            #[cfg(feature = "wallpaper")]
            SourcePickerItem::AutoDetectWallpaper => {
                self.restore_preview_snapshot(snapshot_clone);
            }
            SourcePickerItem::ManualWallpaperOrHex => {
                self.restore_preview_snapshot(snapshot_clone);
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
                                        format!("{} {}", t.status_config_save_error, e),
                                        true,
                                    );
                                } else {
                                    self.set_status(
                                        format!("{} {}", t.preset_source, resolved_id),
                                        false,
                                    );
                                }
                            }
                            Err(e) => {
                                self.restore_preview_snapshot(sp.snapshot);
                                self.set_status(format!("{} {}", t.status_error_prefix, e), true);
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
                            self.set_status(format!("{} {}", t.status_auto_detect_error, e), true);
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
                    self.set_status(format!("{} {}", t.status_config_save_error, e), true);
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
            self.set_status(format!("{} {}", t.status_config_save_error, e), true);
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
            self.set_status(format!("{} {}", t.status_config_save_error, e), true);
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
            self.set_status(format!("{} {}", t.status_config_save_error, e), true);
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
            self.set_status(format!("{} {}", t.status_config_save_error, e), true);
        }
    }

    /// Adjusts Material 3 contrast level by `delta`, rounding to nearest 0.25 step in `[-1.0, 1.0]`.
    pub fn adjust_contrast(&mut self, delta: f64) {
        if self.active_preset.is_some() {
            return;
        }
        let current = self.effective_palette_options().contrast_level;
        let stepped = ((current + delta) * 4.0).round() / 4.0;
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
            ((current + 0.25) * 4.0).round() / 4.0
        };
        self.apply_contrast_value(next);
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
