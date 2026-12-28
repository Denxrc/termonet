//! Main screen navigation, program hook toggling, and unified key event routing for `AppState`.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::i18n::get_translations;

use super::{ActiveModal, AppState, PreviewRightPane, Step, ThemeControlRow};

impl AppState {
    /// Advances to the next step.
    pub fn next_step(&mut self) {
        self.current_step = self.current_step.next();
    }

    /// Returns to the previous step.
    pub fn prev_step(&mut self) {
        self.current_step = self.current_step.previous();
    }

    /// Sets the current active step directly.
    pub fn set_step(&mut self, step: Step) {
        self.current_step = step;
    }

    /// Quits the TUI event loop.
    pub fn quit(&mut self) {
        self.is_running = false;
    }

    /// Toggles the reload hook for the currently selected program in `Step::Apps`.
    pub fn toggle_selected_program_hook(&mut self) {
        if let Some(item) = self.programs.get_mut(self.selected_program_idx)
            && item.enabled
            && item.reload_cmd.is_some()
        {
            item.hook_enabled = !item.hook_enabled;
        }
    }

    /// Returns whether a keyboard event should trigger a state update and redraw.
    #[must_use]
    pub fn is_actionable_key(&self, key: &KeyEvent) -> bool {
        match key.kind {
            KeyEventKind::Release => false,
            KeyEventKind::Press => true,
            KeyEventKind::Repeat => {
                if matches!(
                    self.active_modal,
                    Some(ActiveModal::WallpaperInput(_) | ActiveModal::ContrastInput(_))
                ) {
                    matches!(
                        key.code,
                        KeyCode::Char(_)
                            | KeyCode::Backspace
                            | KeyCode::Delete
                            | KeyCode::Left
                            | KeyCode::Right
                            | KeyCode::Up
                            | KeyCode::Down
                            | KeyCode::Home
                            | KeyCode::End
                    )
                } else {
                    matches!(
                        key.code,
                        KeyCode::Up
                            | KeyCode::Down
                            | KeyCode::Char('j' | 'k' | '-' | '_' | '+' | '=' | '[' | ']')
                            | KeyCode::PageUp
                            | KeyCode::PageDown
                    )
                }
            }
        }
    }

    /// Handles keyboard events using the strict 4-level priority chain:
    /// 1. `is_actionable_key`
    /// 2. `active_modal`
    /// 3. `is_wizard`
    /// 4. Main screen tabs (`Theme`, `Preview`, `Apps`, `Apply`)
    pub fn handle_key(&mut self, key: KeyEvent) {
        if !self.is_actionable_key(&key) {
            return;
        }

        if let Some(ref modal) = self.active_modal {
            match modal {
                ActiveModal::SourcePicker(_) => self.handle_source_picker_key(key),
                ActiveModal::VariantPicker(_) => self.handle_variant_picker_key(key),
                ActiveModal::Settings(_) => self.handle_settings_modal_key(key),
                ActiveModal::WallpaperInput(_) => self.handle_wallpaper_input_key(key),
                ActiveModal::ContrastInput(_) => self.handle_contrast_input_key(key),
                #[cfg(feature = "registry")]
                ActiveModal::Confirm(_) => self.handle_confirm_modal_key(key),
                ActiveModal::Help => self.handle_help_modal_key(key),
            }
            return;
        }

        if self.is_wizard {
            self.handle_wizard_key(key);
            return;
        }

        // Global shortcuts (Ctrl+C checked before bare 'c')
        if matches!(key.code, KeyCode::Char('c')) && key.modifiers.contains(KeyModifiers::CONTROL) {
            self.quit();
            return;
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => {
                self.quit();
                return;
            }
            KeyCode::Char('?') | KeyCode::F(1) => {
                self.open_help_modal();
                return;
            }
            KeyCode::Char('s') | KeyCode::F(2) => {
                self.open_settings();
                return;
            }
            KeyCode::Char('1') => {
                self.set_step(Step::Theme);
                return;
            }
            KeyCode::Char('2') => {
                self.set_step(Step::Preview);
                return;
            }
            KeyCode::Char('3') => {
                self.set_step(Step::Apps);
                return;
            }
            KeyCode::Char('4') => {
                self.set_step(Step::Apply);
                return;
            }
            KeyCode::Right | KeyCode::Char('l') => {
                self.next_step();
                return;
            }
            KeyCode::Left | KeyCode::Char('h') => {
                self.prev_step();
                return;
            }
            _ => {}
        }

        match self.current_step {
            Step::Theme => self.handle_theme_step_key(key),
            Step::Preview => self.handle_preview_step_key(key),
            Step::Apps => self.handle_apps_step_key(key),
            Step::Apply => self.handle_apply_step_key(key),
        }
    }

    fn handle_theme_step_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.clamp_theme_row();
                if self.selected_theme_row > 0 {
                    self.selected_theme_row -= 1;
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.clamp_theme_row();
                let visible_len = self.visible_theme_rows().len();
                if self.selected_theme_row + 1 < visible_len {
                    self.selected_theme_row += 1;
                }
            }
            KeyCode::Enter => {
                self.clamp_theme_row();
                let rows = self.visible_theme_rows();
                if let Some(&row) = rows.get(self.selected_theme_row) {
                    match row {
                        ThemeControlRow::Mode => self.cycle_theme_mode(),
                        ThemeControlRow::Source => self.open_source_picker(),
                        ThemeControlRow::Monitor => self.cycle_monitor_wallpaper(),
                        ThemeControlRow::Seed => self.cycle_seed_candidate(true),
                        ThemeControlRow::Variant => self.open_variant_picker(),
                        ThemeControlRow::Contrast => self.open_contrast_input(),
                    }
                }
            }
            KeyCode::Char(' ') => {
                self.clamp_theme_row();
                let rows = self.visible_theme_rows();
                if let Some(&row) = rows.get(self.selected_theme_row) {
                    match row {
                        ThemeControlRow::Mode => self.cycle_theme_mode(),
                        ThemeControlRow::Source => self.open_source_picker(),
                        ThemeControlRow::Monitor => self.cycle_monitor_wallpaper(),
                        ThemeControlRow::Seed => self.cycle_seed_candidate(true),
                        ThemeControlRow::Variant => self.open_variant_picker(),
                        ThemeControlRow::Contrast => self.cycle_contrast_step(),
                    }
                }
            }
            KeyCode::Char('[') => {
                self.clamp_theme_row();
                let rows = self.visible_theme_rows();
                if let Some(&row) = rows.get(self.selected_theme_row) {
                    match row {
                        ThemeControlRow::Mode => self.cycle_theme_mode_backward(),
                        ThemeControlRow::Monitor => self.cycle_monitor_wallpaper_dir(false),
                        ThemeControlRow::Seed => self.cycle_seed_candidate(false),
                        ThemeControlRow::Contrast => self.adjust_contrast(-0.05),
                        ThemeControlRow::Source | ThemeControlRow::Variant => {}
                    }
                }
            }
            KeyCode::Char(']') => {
                self.clamp_theme_row();
                let rows = self.visible_theme_rows();
                if let Some(&row) = rows.get(self.selected_theme_row) {
                    match row {
                        ThemeControlRow::Mode => self.cycle_theme_mode(),
                        ThemeControlRow::Monitor => self.cycle_monitor_wallpaper_dir(true),
                        ThemeControlRow::Seed => self.cycle_seed_candidate(true),
                        ThemeControlRow::Contrast => self.adjust_contrast(0.05),
                        ThemeControlRow::Source | ThemeControlRow::Variant => {}
                    }
                }
            }
            KeyCode::Char('-') | KeyCode::Char('_') => self.adjust_contrast(-0.05),
            KeyCode::Char('+') | KeyCode::Char('=') => self.adjust_contrast(0.05),
            KeyCode::Char('w') | KeyCode::Char('o') => self.open_wallpaper_input(),
            KeyCode::Char('r') => {
                if let Err(e) = self.switch_to_auto_and_reload() {
                    let t = get_translations(self.config.language);
                    self.set_status(
                        format!("{} {}", t.tui.status_auto_detect_error, e.display_with(t)),
                        true,
                    );
                }
            }
            KeyCode::Char('p') => self.open_source_picker(),
            KeyCode::Char('v') => self.open_variant_picker(),
            KeyCode::Char('t') => self.toggle_dark_light_quick(),
            KeyCode::Char('c') => self.cycle_seed_candidate(true),
            KeyCode::Tab | KeyCode::Char('m') => self.cycle_monitor_wallpaper(),
            _ => {}
        }
    }

    fn handle_preview_step_key(&mut self, key: KeyEvent) {
        if matches!(key.code, KeyCode::Tab | KeyCode::Char(' ')) {
            self.preview_right_pane = match self.preview_right_pane {
                PreviewRightPane::Contrast => PreviewRightPane::AnsiTable,
                PreviewRightPane::AnsiTable => PreviewRightPane::Contrast,
            };
        }
    }

    fn handle_apps_step_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                if self.selected_program_idx > 0 {
                    self.selected_program_idx -= 1;
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.selected_program_idx + 1 < self.programs.len() {
                    self.selected_program_idx += 1;
                }
            }
            KeyCode::Char(' ') | KeyCode::Enter => self.toggle_current_program(),
            KeyCode::Char('x') => self.toggle_selected_program_hook(),
            #[cfg(feature = "registry")]
            KeyCode::Char('u') => self.trigger_registry_update(),
            #[cfg(feature = "registry")]
            KeyCode::Char('d') | KeyCode::Delete => self.trigger_remove_program(),
            _ => {}
        }
    }

    fn handle_apply_step_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Enter => {
                if let Err(e) = self.apply_theme() {
                    let t = get_translations(self.config.language);
                    self.set_status(
                        format!("{} {}", t.tui.status_error_prefix, e.display_with(t)),
                        true,
                    );
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.apply_scroll = self.apply_scroll.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                self.apply_scroll = self.apply_scroll.saturating_add(1);
            }
            KeyCode::PageUp => {
                self.apply_scroll = self.apply_scroll.saturating_sub(5);
            }
            KeyCode::PageDown => {
                self.apply_scroll = self.apply_scroll.saturating_add(5);
            }
            _ => {}
        }
    }
}
