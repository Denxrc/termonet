//! Main screen navigation, hook selection, and key event routing for `AppState`.

use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::i18n::get_translations;

use super::{AppState, Step};

impl AppState {
    /// Advances to the next step.
    pub fn next_step(&mut self) {
        self.current_step = self.current_step.next();
        self.ensure_hook_index_valid();
    }

    /// Returns to the previous step.
    pub fn prev_step(&mut self) {
        self.current_step = self.current_step.previous();
        self.ensure_hook_index_valid();
    }

    /// Sets the current active step directly.
    pub fn set_step(&mut self, step: Step) {
        self.current_step = step;
        self.ensure_hook_index_valid();
    }

    /// Quits the TUI event loop.
    pub fn quit(&mut self) {
        self.is_running = false;
    }

    /// Returns list of indices of programs that are enabled and have an associated reload command.
    pub fn active_hook_indices(&self) -> Vec<usize> {
        self.programs
            .iter()
            .enumerate()
            .filter(|(_, p)| p.enabled && p.reload_cmd.is_some())
            .map(|(idx, _)| idx)
            .collect()
    }

    /// Returns the number of programs that are enabled and have an associated reload command.
    #[must_use]
    pub fn active_hook_count(&self) -> usize {
        self.programs
            .iter()
            .filter(|p| p.enabled && p.reload_cmd.is_some())
            .count()
    }

    pub(super) fn ensure_hook_index_valid(&mut self) {
        let active_count = self.active_hook_count();
        if active_count == 0 {
            self.selected_hook_idx = 0;
        } else if self.selected_hook_idx >= active_count {
            self.selected_hook_idx = active_count.saturating_sub(1);
        }
    }

    /// Toggles the currently selected hook item in Step 3 without allocating an index vector.
    pub fn toggle_current_hook(&mut self) {
        if let Some(p) = self
            .programs
            .iter_mut()
            .filter(|p| p.enabled && p.reload_cmd.is_some())
            .nth(self.selected_hook_idx)
        {
            p.hook_enabled = !p.hook_enabled;
        }
    }

    /// Returns whether a keyboard event should trigger a state update and redraw.
    #[must_use]
    pub fn is_actionable_key(&self, key: &KeyEvent) -> bool {
        match key.kind {
            KeyEventKind::Release => false,
            KeyEventKind::Press => true,
            KeyEventKind::Repeat => {
                if self.wallpaper_input.is_some() {
                    matches!(
                        key.code,
                        KeyCode::Char(_)
                            | KeyCode::Backspace
                            | KeyCode::Delete
                            | KeyCode::Left
                            | KeyCode::Right
                            | KeyCode::Home
                            | KeyCode::End
                    )
                } else {
                    matches!(
                        key.code,
                        KeyCode::Up
                            | KeyCode::Down
                            | KeyCode::Char('j')
                            | KeyCode::Char('k')
                            | KeyCode::PageUp
                            | KeyCode::PageDown
                    )
                }
            }
        }
    }

    /// Handles keyboard events.
    pub fn handle_key(&mut self, key: KeyEvent) {
        if !self.is_actionable_key(&key) {
            return;
        }
        #[cfg(feature = "registry")]
        if self.confirm_modal.is_some() {
            self.handle_confirm_modal_key(key);
            return;
        }

        if self.wallpaper_input.is_some() {
            self.handle_wallpaper_input_key(key);
            return;
        }

        if self.is_wizard {
            self.handle_wizard_key(key);
            return;
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => self.quit(),
            KeyCode::Char('s') | KeyCode::F(2) => self.open_settings(),
            #[cfg(feature = "registry")]
            KeyCode::Char('u') if self.current_step == Step::Programs => {
                self.trigger_registry_update();
            }
            #[cfg(feature = "registry")]
            KeyCode::Char('d') | KeyCode::Delete if self.current_step == Step::Programs => {
                self.trigger_remove_program();
            }
            KeyCode::Char('w') | KeyCode::Char('o') if self.current_step == Step::Palette => {
                self.open_wallpaper_input();
            }
            KeyCode::Char('r') if self.current_step == Step::Palette => {
                if let Err(e) = self.switch_to_auto_and_reload() {
                    let t = get_translations(self.config.language);
                    self.set_status(format!("{} {}", t.status_auto_detect_error, e), true);
                }
            }
            KeyCode::Tab | KeyCode::Char('m') if self.current_step == Step::Palette => {
                self.cycle_monitor_wallpaper();
            }
            KeyCode::Right | KeyCode::Char('l') => self.next_step(),
            KeyCode::Left | KeyCode::Char('h') => self.prev_step(),
            KeyCode::Char('1') => self.set_step(Step::Palette),
            KeyCode::Char('2') => self.set_step(Step::Programs),
            KeyCode::Char('3') => self.set_step(Step::Hooks),
            KeyCode::Char('4') => self.set_step(Step::Apply),

            // Navigation within lists
            KeyCode::Up | KeyCode::Char('k') => match self.current_step {
                Step::Programs if self.selected_program_idx > 0 => {
                    self.selected_program_idx -= 1;
                }
                Step::Hooks if self.selected_hook_idx > 0 => {
                    self.selected_hook_idx -= 1;
                }
                Step::Apply => {
                    self.apply_scroll = self.apply_scroll.saturating_sub(1);
                }
                _ => {}
            },
            KeyCode::Down | KeyCode::Char('j') => match self.current_step {
                Step::Programs if self.selected_program_idx + 1 < self.programs.len() => {
                    self.selected_program_idx += 1;
                }
                Step::Hooks => {
                    let active_len = self.active_hook_count();
                    if active_len > 0 && self.selected_hook_idx + 1 < active_len {
                        self.selected_hook_idx += 1;
                    }
                }
                Step::Apply => {
                    self.apply_scroll = self.apply_scroll.saturating_add(1);
                }
                _ => {}
            },
            KeyCode::PageUp if self.current_step == Step::Apply => {
                self.apply_scroll = self.apply_scroll.saturating_sub(5);
            }
            KeyCode::PageDown if self.current_step == Step::Apply => {
                self.apply_scroll = self.apply_scroll.saturating_add(5);
            }
            KeyCode::Char(' ') => match self.current_step {
                Step::Programs => self.toggle_current_program(),
                Step::Hooks => self.toggle_current_hook(),
                _ => {}
            },
            KeyCode::Enter => {
                if self.current_step == Step::Apply
                    && let Err(e) = self.apply_theme()
                {
                    let t = get_translations(self.config.language);
                    self.set_status(format!("{} {}", t.status_error_prefix, e), true);
                }
            }
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => self.quit(),
            _ => {}
        }
    }
}
