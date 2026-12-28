//! First-run configuration wizard interaction and saving.

#[cfg(feature = "registry")]
use super::RegistryTaskResult;
use super::{AppState, EnvSubStep, WizardState, WizardStep};
use crate::config::{
    AppConfig, DisplayServer, FontMode, Language, TuiStyle, TuiTheme, WallpaperBackend,
};
use crate::error::Result;
use crate::i18n::get_translations;
use crate::registry::CatalogStatus;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

impl AppState {
    /// Fetches only `registry.toml` indexes (if cache is empty) upon entering `WizardStep::Programs`.
    pub fn enter_wizard_programs_step(&mut self) {
        #[cfg(feature = "registry")]
        {
            self.registry_notice = None;
            if self.registry.is_some() {
                self.run_or_spawn_registry(|reg| {
                    let res = reg.sync_indexes_if_empty().map(|_| ());
                    RegistryTaskResult::WizardSync(res)
                });
                return;
            }
        }
        self.refresh_catalog();
    }

    pub(super) fn complete_wizard_save(&mut self, mut saved_config: AppConfig) -> Result<()> {
        let t = get_translations(saved_config.language);
        let wallpaper_changed = self.config.display_server != saved_config.display_server
            || self.config.wallpaper_backend != saved_config.wallpaper_backend
            || self.config.primary_monitor != saved_config.primary_monitor
            || self.config.manual_wallpaper_path != saved_config.manual_wallpaper_path;

        if wallpaper_changed {
            saved_config.preset = None;
        }

        if let Err(e) = self.save_config_target(&saved_config) {
            self.set_status(
                format!("{} {}", t.tui.status_config_save_error, e.display_with(t)),
                true,
            );
            return Err(e);
        }

        self.config = saved_config;
        self.refresh_theme_mode();

        self.is_wizard = false;
        self.wizard_state = None;
        self.programs.clear();
        self.refresh_catalog();

        #[cfg(feature = "images")]
        {
            if !wallpaper_changed && self.active_preset.is_some() {
                self.set_status(t.wizard.saved_success.to_string(), false);
            } else if let Err(e) = self.reload_wallpaper() {
                self.set_status(
                    format!(
                        "{} {})",
                        t.tui.status_config_saved_wall_err,
                        e.display_with(t)
                    ),
                    false,
                );
            } else {
                self.set_status(t.wizard.saved_success.to_string(), false);
            }
        }
        #[cfg(not(feature = "images"))]
        {
            self.set_status(t.wizard.saved_success.to_string(), false);
        }
        Ok(())
    }

    /// Finalizes the wizard; when new downloads are pending, opens the confirmation modal before committing.
    pub fn finish_wizard(&mut self) -> Result<()> {
        let Some(ref wizard) = self.wizard_state else {
            return Ok(());
        };
        let saved_config = wizard.config.clone();

        #[cfg(feature = "registry")]
        {
            let t = get_translations(saved_config.language);
            let pending_ids = self.pending_wizard_downloads();

            if !pending_ids.is_empty() {
                if self.registry.is_none() {
                    let err = crate::error::TermonetError::Registry(
                        t.tui.registry_unavailable_err.to_string(),
                    );
                    self.set_status(
                        format!("{} {}", t.tui.status_error_prefix, err.display_with(t)),
                        true,
                    );
                    return Err(err);
                }
                if self.async_registry {
                    let cfg_box = Box::new(saved_config);
                    self.run_or_spawn_registry(move |reg| {
                        let result = reg.prepare_install(&pending_ids, false);
                        RegistryTaskResult::PrepareWizardInstall {
                            saved_config: cfg_box,
                            result,
                        }
                    });
                    return Ok(());
                } else {
                    let Some(ref reg) = self.registry else {
                        let err = crate::error::TermonetError::Registry(
                            t.tui.registry_unavailable_err.to_string(),
                        );
                        self.set_status(
                            format!("{} {}", t.tui.status_error_prefix, err.display_with(t)),
                            true,
                        );
                        return Err(err);
                    };
                    let prepared = match reg.prepare_install(&pending_ids, false) {
                        Ok(p) => p,
                        Err(e) => {
                            self.set_status(
                                format!("{} {}", t.tui.status_error_prefix, e.display_with(t)),
                                true,
                            );
                            return Err(e);
                        }
                    };
                    self.apply_registry_task_result(RegistryTaskResult::PrepareWizardInstall {
                        saved_config: Box::new(saved_config),
                        result: Ok(prepared),
                    });
                    return Ok(());
                }
            }
        }

        self.complete_wizard_save(saved_config)
    }

    /// Opens the full First-Run Setup Wizard on demand from the active main TUI screen.
    pub fn open_wizard_from_main(&mut self) {
        let wizard = WizardState::new_deferred(self.config.clone(), true);
        self.wizard_state = Some(wizard);
        self.is_wizard = true;
        self.refresh_catalog();
        if let Some(ref mut wizard) = self.wizard_state
            && !wizard.catalog.is_empty()
        {
            wizard.config.enabled_programs.retain(|prog| {
                wizard.catalog.iter().any(|entry| {
                    !matches!(entry.status, CatalogStatus::Available { .. })
                        && (entry.id.eq_ignore_ascii_case(prog)
                            || entry.name.eq_ignore_ascii_case(prog))
                })
            });
        }
    }

    /// Toggles or updates the selected setting in the current wizard step.
    pub fn toggle_wizard_option(&mut self) {
        let mut theme_changed = false;
        {
            let Some(wizard) = &mut self.wizard_state else {
                return;
            };

            match wizard.step {
                WizardStep::Language => {
                    match wizard.selected_idx {
                        0 => wizard.config.language = Language::Ru,
                        1 => wizard.config.language = Language::En,
                        _ => {}
                    }
                    self.config.language = wizard.config.language;
                    crate::i18n::set_active_language(self.config.language);
                }
                WizardStep::Appearance => {
                    match wizard.selected_idx {
                        0 => {
                            wizard.config.tui_theme = TuiTheme::Dark;
                            theme_changed = true;
                        }
                        1 => {
                            wizard.config.tui_theme = TuiTheme::Light;
                            theme_changed = true;
                        }
                        2 => {
                            wizard.config.tui_theme = TuiTheme::System;
                            theme_changed = true;
                        }
                        3 => wizard.config.font_mode = FontMode::Pixel,
                        4 => wizard.config.font_mode = FontMode::Standard,
                        5 => wizard.config.tui_style = TuiStyle::Expressive,
                        6 => wizard.config.tui_style = TuiStyle::Classic,
                        _ => {}
                    }
                    self.config.tui_theme = wizard.config.tui_theme;
                    self.config.font_mode = wizard.config.font_mode;
                    self.config.tui_style = wizard.config.tui_style;
                }
                WizardStep::Environment => match wizard.env_substep {
                    EnvSubStep::ServerAndBackend => {
                        if wizard.selected_idx <= 1 {
                            let target_server = if wizard.selected_idx == 0 {
                                DisplayServer::Wayland
                            } else {
                                DisplayServer::X11
                            };
                            wizard.config.display_server = target_server;
                            let supported = target_server.supported_backends();
                            if !supported.contains(&wizard.config.wallpaper_backend) {
                                wizard.config.wallpaper_backend = supported
                                    .first()
                                    .copied()
                                    .unwrap_or(WallpaperBackend::Manual);
                            }
                        } else {
                            let backends = wizard.config.display_server.supported_backends();
                            let backend_idx = wizard.selected_idx.saturating_sub(2);
                            if let Some(&backend) = backends.get(backend_idx) {
                                wizard.config.wallpaper_backend = backend;
                            }
                        }
                        wizard.selected_idx = wizard
                            .selected_idx
                            .min(wizard.max_options().saturating_sub(1));
                        wizard.discovered_monitors = None;
                    }
                    EnvSubStep::Monitors => {
                        if let Some(ref monitors) = wizard.discovered_monitors
                            && let Some((name, _)) = monitors.get(wizard.selected_idx)
                        {
                            wizard.config.primary_monitor = Some(name.clone());
                        }
                    }
                },
                WizardStep::Programs => {
                    if let Some(entry) = wizard.catalog.get(wizard.selected_idx) {
                        if let CatalogStatus::Available {
                            compatible: false, ..
                        } = entry.status
                        {
                            let t = get_translations(self.config.language);
                            self.set_status(t.tui.registry_incompatible_err.to_string(), true);
                            return;
                        }
                        let before_len = wizard.config.enabled_programs.len();
                        wizard.config.enabled_programs.retain(|p| {
                            !p.eq_ignore_ascii_case(&entry.id)
                                && !p.eq_ignore_ascii_case(&entry.name)
                        });
                        if wizard.config.enabled_programs.len() == before_len {
                            wizard.config.enabled_programs.push(entry.id.clone());
                        }
                        wizard.refresh_pending_downloads();
                    }
                }
                WizardStep::Finish => {
                    match wizard.selected_idx {
                        0 => wizard.config.create_backups = false,
                        1 => wizard.config.create_backups = true,
                        _ => {}
                    }
                    self.config.create_backups = wizard.config.create_backups;
                }
            }
        }
        if theme_changed {
            self.refresh_theme_mode();
        }
    }

    /// Handles keyboard interaction when the First-Run Wizard is active.
    pub fn handle_wizard_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('q') => self.quit(),
            KeyCode::Esc => {
                if let Some(ref mut w) = self.wizard_state
                    && w.opened_from_main
                {
                    // Cancel and restore original in-memory config without modifying saved config
                    if let Some(orig) = w.original_config.take() {
                        self.config = orig;
                        crate::i18n::set_active_language(self.config.language);
                    }
                    self.refresh_theme_mode();
                    self.is_wizard = false;
                    self.wizard_state = None;
                } else {
                    self.quit();
                }
            }
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => self.quit(),

            // Wizard step navigation
            KeyCode::Right | KeyCode::Char('l') => self.handle_wizard_next(),
            KeyCode::Left | KeyCode::Char('h') => self.handle_wizard_prev(),
            KeyCode::Char('1') => {
                if let Some(ref mut wizard) = self.wizard_state {
                    wizard.step = WizardStep::Language;
                    wizard.selected_idx = 0;
                    wizard.env_substep = EnvSubStep::ServerAndBackend;
                }
            }
            KeyCode::Char('2') => {
                if let Some(ref mut wizard) = self.wizard_state {
                    wizard.step = WizardStep::Appearance;
                    wizard.selected_idx = 0;
                    wizard.env_substep = EnvSubStep::ServerAndBackend;
                }
            }
            KeyCode::Char('3') => {
                if let Some(ref mut wizard) = self.wizard_state {
                    wizard.step = WizardStep::Environment;
                    wizard.selected_idx = 0;
                    wizard.env_substep = EnvSubStep::ServerAndBackend;
                }
            }
            KeyCode::Char('4') => {
                if let Some(ref mut wizard) = self.wizard_state {
                    wizard.step = WizardStep::Programs;
                    wizard.selected_idx = 0;
                }
                self.enter_wizard_programs_step();
            }
            KeyCode::Char('5') => {
                if let Some(ref mut wizard) = self.wizard_state {
                    wizard.step = WizardStep::Finish;
                    wizard.selected_idx = 2;
                }
            }

            // Move cursor between options inside active step
            KeyCode::Up | KeyCode::Char('k') => {
                if let Some(ref mut wizard) = self.wizard_state
                    && wizard.selected_idx > 0
                {
                    wizard.selected_idx -= 1;
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if let Some(ref mut wizard) = self.wizard_state {
                    let max = wizard.max_options();
                    if max > 0 && wizard.selected_idx + 1 < max {
                        wizard.selected_idx += 1;
                    }
                }
            }

            // Select or toggle current option
            KeyCode::Char(' ') => {
                let current_step = self.wizard_state.as_ref().map(|w| w.step);
                let selected_idx = self
                    .wizard_state
                    .as_ref()
                    .map(|w| w.selected_idx)
                    .unwrap_or(0);
                if current_step == Some(WizardStep::Finish) && selected_idx == 2 {
                    if let Err(e) = self.finish_wizard() {
                        let t = get_translations(self.config.language);
                        self.set_status(
                            format!("{} {}", t.tui.status_error_prefix, e.display_with(t)),
                            true,
                        );
                    }
                } else {
                    self.toggle_wizard_option();
                }
            }

            KeyCode::Char('w') => {
                let in_env_backend = self.wizard_state.as_ref().is_some_and(|w| {
                    w.step == WizardStep::Environment
                        && w.env_substep == EnvSubStep::ServerAndBackend
                });
                if in_env_backend {
                    self.open_wallpaper_input();
                }
            }

            KeyCode::Enter => self.handle_wizard_enter(),
            _ => {}
        }
    }

    fn handle_wizard_next(&mut self) {
        let mut entered_programs = false;
        if let Some(ref mut wizard) = self.wizard_state {
            if wizard.step == WizardStep::Environment {
                match wizard.env_substep {
                    EnvSubStep::ServerAndBackend => {
                        #[cfg(feature = "wallpaper")]
                        {
                            let manual_str = wizard.config.manual_wallpaper_path.as_deref();
                            if let Ok(monitors) = crate::wallpaper::get_wallpaper_monitors(
                                &wizard.config.wallpaper_backend,
                                manual_str,
                            ) && monitors.has_divergent_wallpapers()
                            {
                                let sorted = monitors.sorted_outputs();
                                let cur_idx =
                                    if let Some(ref primary) = wizard.config.primary_monitor {
                                        sorted
                                            .iter()
                                            .position(|(name, _)| name == primary)
                                            .unwrap_or(0)
                                    } else {
                                        if let Some(first) = sorted.first() {
                                            wizard.config.primary_monitor = Some(first.0.clone());
                                        }
                                        0
                                    };
                                wizard.discovered_monitors = Some(sorted);
                                wizard.env_substep = EnvSubStep::Monitors;
                                wizard.selected_idx = cur_idx;
                                return;
                            }
                        }

                        wizard.discovered_monitors = None;
                        wizard.env_substep = EnvSubStep::ServerAndBackend;
                        wizard.step = WizardStep::Programs;
                        wizard.selected_idx = 0;
                        entered_programs = true;
                    }
                    EnvSubStep::Monitors => {
                        wizard.step = WizardStep::Programs;
                        wizard.selected_idx = 0;
                        entered_programs = true;
                    }
                }
            } else {
                wizard.step = wizard.step.next();
                wizard.selected_idx = if wizard.step == WizardStep::Finish {
                    2
                } else {
                    0
                };
                if wizard.step == WizardStep::Programs {
                    entered_programs = true;
                }
            }
        }
        if entered_programs {
            self.enter_wizard_programs_step();
        }
    }

    fn handle_wizard_prev(&mut self) {
        let mut entered_programs = false;
        if let Some(ref mut wizard) = self.wizard_state {
            if wizard.step == WizardStep::Programs {
                if wizard.discovered_monitors.is_some() {
                    wizard.step = WizardStep::Environment;
                    wizard.env_substep = EnvSubStep::Monitors;
                    wizard.selected_idx = wizard
                        .config
                        .primary_monitor
                        .as_ref()
                        .and_then(|p| {
                            wizard
                                .discovered_monitors
                                .as_ref()?
                                .iter()
                                .position(|(n, _)| n == p)
                        })
                        .unwrap_or(0);
                } else {
                    wizard.step = WizardStep::Environment;
                    wizard.env_substep = EnvSubStep::ServerAndBackend;
                    wizard.selected_idx = 0;
                }
            } else if wizard.step == WizardStep::Environment {
                match wizard.env_substep {
                    EnvSubStep::Monitors => {
                        wizard.env_substep = EnvSubStep::ServerAndBackend;
                        wizard.selected_idx = 0;
                    }
                    EnvSubStep::ServerAndBackend => {
                        wizard.step = WizardStep::Appearance;
                        wizard.selected_idx = 0;
                    }
                }
            } else {
                wizard.step = wizard.step.prev();
                wizard.selected_idx = if wizard.step == WizardStep::Finish {
                    2
                } else {
                    0
                };
                if wizard.step == WizardStep::Programs {
                    entered_programs = true;
                }
            }
        }
        if entered_programs {
            self.enter_wizard_programs_step();
        }
    }

    fn handle_wizard_enter(&mut self) {
        let current_step = self.wizard_state.as_ref().map(|w| w.step);
        let selected_idx = self
            .wizard_state
            .as_ref()
            .map(|w| w.selected_idx)
            .unwrap_or(0);

        if current_step == Some(WizardStep::Finish) {
            if selected_idx == 2 {
                if let Err(e) = self.finish_wizard() {
                    let t = get_translations(self.config.language);
                    self.set_status(
                        format!("{} {}", t.tui.status_error_prefix, e.display_with(t)),
                        true,
                    );
                }
            } else {
                self.toggle_wizard_option();
                if let Some(ref mut wizard) = self.wizard_state {
                    wizard.selected_idx = 2;
                }
            }
        } else if current_step == Some(WizardStep::Environment)
            && self.wizard_state.as_ref().map(|w| w.env_substep)
                == Some(EnvSubStep::ServerAndBackend)
        {
            let is_manual = if let Some(ref w) = self.wizard_state {
                if w.selected_idx >= 2 {
                    let backends = w.config.display_server.supported_backends();
                    backends.get(w.selected_idx - 2) == Some(&WallpaperBackend::Manual)
                } else {
                    false
                }
            } else {
                false
            };

            self.toggle_wizard_option();
            if is_manual {
                self.open_wallpaper_input();
            }
        } else {
            // Toggle current option without jumping screens
            self.toggle_wizard_option();
        }
    }
}
