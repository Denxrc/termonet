//! Wallpaper loading, multi-monitor cycling, manual input, and theme application.

use super::{ActiveModal, AppState, WallpaperInputState};
use crate::config::AppPaths;
#[cfg(any(feature = "wallpaper", feature = "images"))]
use crate::config::WallpaperBackend;
use crate::core::GeneratedPalette;
use crate::error::Result;
use crate::i18n::get_translations;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

impl AppState {
    fn wallpaper_input_mut(&mut self) -> Option<&mut WallpaperInputState> {
        match self.active_modal.as_mut() {
            Some(ActiveModal::WallpaperInput(state)) => Some(state),
            _ => None,
        }
    }

    /// Opens the manual wallpaper path input dialog.
    pub fn open_wallpaper_input(&mut self) {
        let current_path = if self.is_wizard {
            self.wizard_state
                .as_ref()
                .and_then(|w| w.config.manual_wallpaper_path.as_deref())
                .or(self.wallpaper_path.as_deref())
        } else {
            self.wallpaper_path
                .as_deref()
                .or(self.config.manual_wallpaper_path.as_deref())
        };
        self.active_modal = Some(ActiveModal::WallpaperInput(WallpaperInputState::new(
            current_path,
        )));
    }

    /// Attempts to apply the entered wallpaper path or HEX color, generating a new palette.
    pub fn apply_manual_wallpaper(&mut self, raw_path: &str) -> bool {
        let t = get_translations(self.config.language);
        let trimmed = raw_path.trim();
        if trimmed.is_empty() {
            if let Some(input_state) = self.wallpaper_input_mut() {
                input_state.error_msg = Some(t.tui.status_input_empty.to_string());
            }
            return false;
        }

        let explicit_hex =
            trimmed.starts_with('#') || trimmed.starts_with("0x") || trimmed.starts_with("0X");

        let user_cwd = std::env::current_dir().ok();
        #[cfg(feature = "wallpaper")]
        let resolved_candidate =
            crate::wallpaper::sanitize_wallpaper_path_with_base(trimmed, user_cwd.as_deref())
                .filter(|p| crate::wallpaper::validate_wallpaper_path(p))
                .unwrap_or_else(|| {
                    crate::config::paths::AppPaths::resolve_from_base(trimmed, user_cwd.as_deref())
                });
        #[cfg(not(feature = "wallpaper"))]
        let resolved_candidate =
            crate::config::paths::AppPaths::resolve_from_base(trimmed, user_cwd.as_deref());

        // 1. Check if input is a HEX color (unless an explicit existing file matches a bare hex name)
        if (explicit_hex || !resolved_candidate.is_file())
            && let Ok(color) = crate::core::RgbColor::from_hex(trimmed)
        {
            let options = self.effective_palette_options();
            let palette = GeneratedPalette::from_seed_color_with_options(color.into(), options);
            self.palette = Some(palette);
            self.custom_seed_color = Some(color);
            self.wallpaper_path = None;
            self.active_preset = None;
            self.active_preset_hash = None;
            self.seed_candidates.clear();
            self.selected_seed_idx = 0;
            self.clamp_theme_row();
            if self.is_wizard {
                if let Some(ref mut wizard) = self.wizard_state {
                    wizard.config.preset = None;
                }
                self.set_status(
                    format!("{} {}", t.tui.status_seed_applied, color.to_hex()),
                    false,
                );
            } else if self.config.preset.is_some() {
                self.config.preset = None;
                if let Err(e) = self.save_config_target(&self.config) {
                    self.set_status(
                        format!("{} {}", t.tui.status_config_save_error, e.display_with(t)),
                        true,
                    );
                } else {
                    self.set_status(
                        format!("{} {}", t.tui.status_seed_applied, color.to_hex()),
                        false,
                    );
                }
            } else {
                self.set_status(
                    format!("{} {}", t.tui.status_seed_applied, color.to_hex()),
                    false,
                );
            }
            self.active_modal = None;
            return true;
        }

        // 2. Otherwise treat as wallpaper file path
        #[cfg(not(feature = "images"))]
        {
            let _ = resolved_candidate;
            if let Some(input_state) = self.wallpaper_input_mut() {
                input_state.error_msg = Some(t.tui.status_images_disabled.to_string());
            }
            false
        }

        #[cfg(feature = "images")]
        {
            if !resolved_candidate.exists() {
                if let Some(input_state) = self.wallpaper_input_mut() {
                    input_state.error_msg = Some(format!(
                        "{}: {}",
                        t.tui.wallpaper_error_not_found,
                        resolved_candidate.display()
                    ));
                }
                return false;
            }

            let options = self.effective_palette_options();
            match GeneratedPalette::from_image_path_with_candidates(&resolved_candidate, options) {
                Ok((palette, candidates)) => {
                    let path_str = resolved_candidate.display().to_string();
                    self.palette = Some(palette);
                    self.wallpaper_path = Some(path_str.clone());
                    self.custom_seed_color = None;
                    self.active_preset = None;
                    self.active_preset_hash = None;
                    self.seed_candidates = candidates;
                    self.selected_seed_idx = 0;
                    self.clamp_theme_row();

                    if self.is_wizard {
                        if let Some(ref mut wizard) = self.wizard_state {
                            wizard.config.manual_wallpaper_path = Some(path_str);
                            wizard.config.wallpaper_backend = WallpaperBackend::Manual;
                        }
                        self.set_status(t.tui.wallpaper_applied_success.to_string(), false);
                    } else {
                        self.config.manual_wallpaper_path = Some(path_str);
                        self.config.wallpaper_backend = WallpaperBackend::Manual;
                        self.config.preset = None;
                        if let Err(e) = self.save_config_target(&self.config) {
                            self.set_status(
                                format!("{} {}", t.tui.status_config_save_error, e.display_with(t)),
                                true,
                            );
                        } else {
                            self.set_status(t.tui.wallpaper_applied_success.to_string(), false);
                        }
                    }

                    self.active_modal = None;
                    true
                }
                Err(e) => {
                    if let Some(input_state) = self.wallpaper_input_mut() {
                        input_state.error_msg = Some(format!(
                            "{}: {}",
                            t.tui.wallpaper_error_decode,
                            e.display_with(t)
                        ));
                    }
                    false
                }
            }
        }
    }

    /// Automatically detects and reloads the active wallpaper based on current configuration.
    pub fn reload_wallpaper(&mut self) -> Result<()> {
        let t = get_translations(self.config.language);

        #[cfg(feature = "wallpaper")]
        let path = {
            let manual_str = self.config.manual_wallpaper_path.as_deref();
            if self.config.wallpaper_backend != WallpaperBackend::Manual {
                let monitors = crate::wallpaper::get_wallpaper_monitors(
                    &self.config.wallpaper_backend,
                    manual_str,
                )?;
                if monitors.has_divergent_wallpapers() {
                    let sorted = monitors.sorted_outputs();
                    self.active_monitors = sorted;
                    self.current_monitor_idx =
                        if let Some(ref primary) = self.config.primary_monitor {
                            self.active_monitors
                                .iter()
                                .position(|(name, _)| name == primary)
                                .unwrap_or(0)
                        } else {
                            0
                        };
                    self.active_monitors
                        .get(self.current_monitor_idx)
                        .map(|(_, p)| p.clone())
                        .ok_or_else(|| {
                            crate::error::TermonetError::WallpaperNotFound(
                                t.tui.wallpaper_error_no_active.to_string(),
                            )
                        })?
                } else {
                    self.active_monitors.clear();
                    self.current_monitor_idx = 0;
                    monitors
                        .resolve_primary(self.config.primary_monitor.as_deref())
                        .ok_or_else(|| {
                            crate::error::TermonetError::WallpaperNotFound(
                                t.tui.wallpaper_error_no_active.to_string(),
                            )
                        })?
                }
            } else {
                self.active_monitors.clear();
                self.current_monitor_idx = 0;
                crate::wallpaper::get_current_wallpaper(
                    &self.config.wallpaper_backend,
                    manual_str,
                    self.config.primary_monitor.as_deref(),
                )?
            }
        };

        #[cfg(all(not(feature = "wallpaper"), feature = "images"))]
        let path = {
            if self.config.wallpaper_backend != WallpaperBackend::Manual {
                return Err(crate::error::TermonetError::WallpaperNotFound(
                    t.tui.status_wallpaper_disabled.to_string(),
                ));
            }
            self.active_monitors.clear();
            self.current_monitor_idx = 0;
            let raw = self
                .config
                .manual_wallpaper_path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    crate::error::TermonetError::WallpaperNotFound(
                        t.tui.wallpaper_error_no_manual_path.to_string(),
                    )
                })?;
            let candidate = crate::config::paths::AppPaths::resolve_user_path(raw);
            if !candidate.exists() {
                return Err(crate::error::TermonetError::WallpaperNotFound(format!(
                    "{}: {}",
                    t.tui.wallpaper_error_not_found,
                    candidate.display()
                )));
            }
            candidate
        };

        #[cfg(feature = "images")]
        {
            self.monitor_palettes.clear();
            let options = self.effective_palette_options();
            let (palette, candidates) =
                GeneratedPalette::from_image_path_with_candidates(&path, options)?;
            if let Some(hash) = crate::config::AppStateCache::compute_hash(&path) {
                self.monitor_palettes
                    .insert(path.clone(), (hash, palette.clone(), candidates.clone()));
            }
            let path_str = path.display().to_string();
            self.palette = Some(palette);
            self.wallpaper_path = Some(path_str);
            self.custom_seed_color = None;
            self.active_preset = None;
            self.active_preset_hash = None;
            self.seed_candidates = candidates;
            self.selected_seed_idx = 0;
            self.clamp_theme_row();
            self.set_status(t.tui.status_wallpaper_reloaded.to_string(), false);
            Ok(())
        }

        #[cfg(not(feature = "images"))]
        {
            Err(crate::error::TermonetError::WallpaperNotFound(
                t.tui.status_wallpaper_disabled.to_string(),
            ))
        }
    }

    /// Cycles forward through active multi-monitor outputs on Step 1 (`Theme`), previewing the wallpaper in memory.
    pub fn cycle_monitor_wallpaper(&mut self) {
        self.cycle_monitor_wallpaper_dir(true);
    }

    /// Cycles through active multi-monitor outputs in the requested direction (`forward` / backward).
    pub fn cycle_monitor_wallpaper_dir(&mut self, forward: bool) {
        if self.active_preset.is_some() {
            return;
        }
        if self.active_monitors.len() <= 1 {
            return;
        }
        let t = get_translations(self.config.language);

        let len = self.active_monitors.len();
        self.current_monitor_idx = if forward {
            (self.current_monitor_idx + 1) % len
        } else if self.current_monitor_idx == 0 {
            len - 1
        } else {
            self.current_monitor_idx - 1
        };
        let (name, path) = self.active_monitors[self.current_monitor_idx].clone();

        #[cfg(feature = "images")]
        {
            let current_hash = crate::config::AppStateCache::compute_hash(&path);
            let cached_palette = current_hash.as_deref().and_then(|hash| {
                self.monitor_palettes
                    .get(&path)
                    .filter(|(saved_hash, _, _)| saved_hash == hash)
                    .map(|(_, pal, cands)| (pal.clone(), cands.clone()))
            });

            let options = self.effective_palette_options();
            let palette_res = match cached_palette {
                Some((pal, cands)) => {
                    let regenerated = GeneratedPalette::from_seed_color_with_options(
                        pal.seed_color.into(),
                        options,
                    );
                    Ok((regenerated, cands))
                }
                None => GeneratedPalette::from_image_path_with_candidates(&path, options).inspect(
                    |(pal, cands)| {
                        if let Some(hash) = current_hash.clone() {
                            self.monitor_palettes
                                .insert(path.clone(), (hash, pal.clone(), cands.clone()));
                        }
                    },
                ),
            };

            match palette_res {
                Ok((palette, candidates)) => {
                    self.config.primary_monitor = Some(name.clone());
                    self.wallpaper_path = Some(path.display().to_string());
                    self.custom_seed_color = None;
                    self.active_preset = None;
                    self.active_preset_hash = None;
                    self.palette = Some(palette);
                    self.seed_candidates = candidates;
                    self.selected_seed_idx = 0;
                    self.clamp_theme_row();
                    self.set_status(format!("{} {}", t.tui.status_monitor_switched, name), false);
                }
                Err(e) => {
                    self.set_status(
                        format!(
                            "{} ({}): {}",
                            t.tui.wallpaper_error_decode,
                            name,
                            e.display_with(t)
                        ),
                        true,
                    );
                }
            }
        }

        #[cfg(not(feature = "images"))]
        {
            let _ = (name, path);
            self.set_status(t.tui.status_images_disabled.to_string(), true);
        }
    }

    /// Switches to automatic wallpaper detection mode, generates a new palette from
    /// the actively detected wallpaper, and persists the setting only if detection succeeds.
    pub fn switch_to_auto_and_reload(&mut self) -> Result<()> {
        #[cfg(feature = "wallpaper")]
        {
            let prev_backend = self.config.wallpaper_backend;
            let prev_preset = self.config.preset.clone();
            self.config.wallpaper_backend = WallpaperBackend::Auto;
            self.config.preset = None;
            if let Err(e) = self.reload_wallpaper() {
                self.config.wallpaper_backend = prev_backend;
                self.config.preset = prev_preset;
                return Err(e);
            }
            self.save_config_target(&self.config)?;
            Ok(())
        }

        #[cfg(not(feature = "wallpaper"))]
        {
            let t = get_translations(self.config.language);
            Err(crate::error::TermonetError::WallpaperNotFound(
                t.tui.status_wallpaper_disabled.to_string(),
            ))
        }
    }

    /// Handles keyboard interaction when typing a manual wallpaper path.
    pub fn handle_wallpaper_input_key(&mut self, key: KeyEvent) {
        if !matches!(self.active_modal, Some(ActiveModal::WallpaperInput(_))) {
            return;
        }

        match key.code {
            KeyCode::Esc => {
                self.active_modal = None;
            }
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.active_modal = None;
            }
            KeyCode::Enter => {
                let input = self
                    .wallpaper_input()
                    .map(|s| s.input.clone())
                    .unwrap_or_default();
                self.apply_manual_wallpaper(&input);
            }
            KeyCode::Backspace => {
                if let Some(input_state) = self.wallpaper_input_mut()
                    && input_state.cursor_pos > 0
                    && let Some((prev_idx, _)) = input_state.input[..input_state.cursor_pos]
                        .char_indices()
                        .last()
                {
                    input_state.input.remove(prev_idx);
                    input_state.cursor_pos = prev_idx;
                    input_state.error_msg = None;
                }
            }
            KeyCode::Delete => {
                if let Some(input_state) = self.wallpaper_input_mut()
                    && input_state.cursor_pos < input_state.input.len()
                {
                    input_state.input.remove(input_state.cursor_pos);
                    input_state.error_msg = None;
                }
            }
            KeyCode::Left => {
                if let Some(input_state) = self.wallpaper_input_mut()
                    && input_state.cursor_pos > 0
                    && let Some((prev_idx, _)) = input_state.input[..input_state.cursor_pos]
                        .char_indices()
                        .last()
                {
                    input_state.cursor_pos = prev_idx;
                }
            }
            KeyCode::Right => {
                if let Some(input_state) = self.wallpaper_input_mut()
                    && input_state.cursor_pos < input_state.input.len()
                {
                    if let Some((next_offset, _)) = input_state.input[input_state.cursor_pos..]
                        .char_indices()
                        .nth(1)
                    {
                        input_state.cursor_pos += next_offset;
                    } else {
                        input_state.cursor_pos = input_state.input.len();
                    }
                }
            }
            KeyCode::Home => {
                if let Some(input_state) = self.wallpaper_input_mut() {
                    input_state.cursor_pos = 0;
                }
            }
            KeyCode::End => {
                if let Some(input_state) = self.wallpaper_input_mut() {
                    input_state.cursor_pos = input_state.input.len();
                }
            }
            KeyCode::Char(c)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
            {
                if let Some(input_state) = self.wallpaper_input_mut() {
                    input_state.input.insert(input_state.cursor_pos, c);
                    input_state.cursor_pos += c.len_utf8();
                    input_state.error_msg = None;
                }
            }
            _ => {}
        }
    }

    /// Renders templates for all enabled programs, safely writes them, and executes reload hooks in background.
    pub fn apply_theme(&mut self) -> Result<()> {
        let t = get_translations(self.config.language);
        let Some(ref palette) = self.palette else {
            return Err(crate::error::TermonetError::Config(
                t.tui.status_no_palette.into(),
            ));
        };

        let is_dark = self.is_dark_mode();
        let ctx = self.template_engine.build_context(palette, is_dark);
        let default_tpl_dir = if self.custom_templates_dir.is_none() {
            AppPaths::templates_dir().ok()
        } else {
            None
        };
        let effective_tpl_dir = self
            .custom_templates_dir
            .as_deref()
            .or(default_tpl_dir.as_deref());
        let safety_ctx = crate::template::rules::PathSafetyContext::resolve_with_templates_dir(
            effective_tpl_dir,
        )
        .ok();
        let mut rule_errors = Vec::new();

        let create_backups = self.effective_create_backups();

        // 1. Render and apply each enabled program, collecting failures and deduplicating hooks
        let mut seen_hooks = std::collections::HashSet::new();
        let mut pending_hooks = Vec::new();
        for prog in &self.programs {
            if prog.enabled
                && let Some(ref rule) = prog.rule
            {
                let res = rule.apply_from_templates_dir_in_batch(
                    &self.template_engine,
                    &ctx,
                    create_backups,
                    effective_tpl_dir,
                    safety_ctx.as_ref(),
                );
                match res {
                    Ok(()) => {
                        if prog.hook_enabled
                            && let Some(cmd) = rule.effective_reload_cmd()
                            && seen_hooks.insert(cmd)
                        {
                            pending_hooks.push(cmd);
                        }
                    }
                    Err(err) => {
                        rule_errors.push(format!("{}: {}", prog.name, err));
                    }
                }
            }
        }

        for cmd in pending_hooks {
            crate::template::ProgramRule::spawn_hook_detached(cmd);
        }

        // 2. Synchronize enabled programs into configuration without wiping IDs
        // that were temporarily absent from `self.programs` (e.g. parse error or offline catalog).
        let mut next_enabled: Vec<String> =
            Vec::with_capacity(self.config.enabled_programs.len().max(self.programs.len()));
        for existing in &self.config.enabled_programs {
            let loaded = self.programs.iter().find(|p| {
                (!p.id.is_empty() && p.id.eq_ignore_ascii_case(existing))
                    || p.name.eq_ignore_ascii_case(existing)
            });
            if loaded.is_none()
                && !next_enabled
                    .iter()
                    .any(|seen| seen.eq_ignore_ascii_case(existing))
            {
                next_enabled.push(existing.clone());
            }
        }
        for prog in self.programs.iter().filter(|p| p.enabled) {
            let key = if prog.id.is_empty() {
                prog.name.to_lowercase()
            } else {
                prog.id.clone()
            };
            if !next_enabled
                .iter()
                .any(|seen| seen.eq_ignore_ascii_case(&key))
            {
                next_enabled.push(key);
            }
        }
        self.config.enabled_programs = next_enabled;

        // 3. Save configuration (persisting any monitor switch or selection update)
        self.save_config_target(&self.config)?;

        if !rule_errors.is_empty() {
            return Err(crate::error::TermonetError::Config(rule_errors.join("; ")));
        }

        // 4. Update state cache only when all enabled rules succeeded
        let state_path = match self.custom_state_path {
            Some(ref p) => p.clone(),
            None => AppPaths::state_file()?,
        };
        let _state_lock = crate::config::AppStateCache::lock_for_path(&state_path)?;

        let rules_dir = self
            .custom_rules_dir
            .clone()
            .or_else(|| AppPaths::rules_dir().ok());
        let templates_dir = self
            .custom_templates_dir
            .clone()
            .or_else(|| AppPaths::templates_dir().ok());
        let config_fp = Some(crate::config::AppStateCache::compute_config_fingerprint(
            &self.config.enabled_programs,
            rules_dir.as_deref(),
            templates_dir.as_deref(),
        ));
        let options = self.effective_palette_options();
        let mut cache =
            crate::config::AppStateCache::load_from_path(&state_path).unwrap_or_default();
        if let (Some(preset_name), Some(preset_hash)) = (
            self.active_preset.as_deref(),
            self.active_preset_hash.as_deref(),
        ) {
            cache.update_source_with_options(
                &crate::config::CacheSource::Preset {
                    name: preset_name,
                    fingerprint: preset_hash,
                },
                is_dark,
                &palette.seed_color,
                config_fp,
                options,
            );
            cache.save_to_path(&state_path)?;
        } else if let Some(color) = self.custom_seed_color {
            cache.update_source_with_options(
                &crate::config::CacheSource::Color(color),
                is_dark,
                &color,
                config_fp,
                options,
            );
            cache.save_to_path(&state_path)?;
        } else if let Some(ref wall_path) = self.wallpaper_path {
            cache.update_source_with_options(
                &crate::config::CacheSource::Wallpaper(std::path::Path::new(wall_path)),
                is_dark,
                &palette.seed_color,
                config_fp,
                options,
            );
            cache.set_seed_candidates(&self.seed_candidates);
            cache.save_to_path(&state_path)?;
        } else {
            cache.update_source_with_options(
                &crate::config::CacheSource::Color(palette.seed_color),
                is_dark,
                &palette.seed_color,
                config_fp,
                options,
            );
            cache.save_to_path(&state_path)?;
        }

        self.set_status(t.tui.status_theme_applied.to_string(), false);
        Ok(())
    }
}
