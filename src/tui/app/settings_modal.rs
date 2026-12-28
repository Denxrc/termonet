//! Compact non-duplicated system settings modal (`s` / `F2`).

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::config::{DisplayServer, FontMode, Language, TuiStyle, WallpaperBackend};
use crate::i18n::get_translations;

use super::{ActiveModal, AppState, SettingsModalState};

const SETTINGS_MAX_ROW: usize = 8;

impl AppState {
    /// Opens the compact system settings modal overlay.
    pub fn open_settings(&mut self) {
        self.active_modal = Some(ActiveModal::Settings(SettingsModalState {
            selected_idx: 0,
        }));
    }

    /// Handles keyboard input while `ActiveModal::Settings` is open.
    pub fn handle_settings_modal_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                if let Some(ActiveModal::Settings(ref mut s)) = self.active_modal
                    && s.selected_idx > 0
                {
                    s.selected_idx -= 1;
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if let Some(ActiveModal::Settings(ref mut s)) = self.active_modal
                    && s.selected_idx < SETTINGS_MAX_ROW
                {
                    s.selected_idx += 1;
                }
            }
            KeyCode::Esc => {
                self.active_modal = None;
            }
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.active_modal = None;
            }
            KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right => {
                let Some(ActiveModal::Settings(ref s)) = self.active_modal else {
                    return;
                };
                let row = s.selected_idx;

                if row == SETTINGS_MAX_ROW {
                    if matches!(key.code, KeyCode::Enter | KeyCode::Char(' ')) {
                        self.active_modal = None;
                        self.open_wizard_from_main();
                    }
                    return;
                }

                let forward = !matches!(key.code, KeyCode::Left);
                let mut changed = false;

                match row {
                    0 => {
                        self.config.language = match self.config.language {
                            Language::Ru => Language::En,
                            Language::En => Language::Ru,
                        };
                        crate::i18n::set_active_language(self.config.language);
                        self.refresh_localized_program_descriptions();
                        self.status_message = None;
                        self.status_expires_at = None;
                        self.status_is_error = false;
                        changed = true;
                    }
                    1 => {
                        self.config.tui_style = match self.config.tui_style {
                            TuiStyle::Expressive => TuiStyle::Classic,
                            TuiStyle::Classic => TuiStyle::Expressive,
                        };
                        changed = true;
                    }
                    2 => {
                        self.config.font_mode = match self.config.font_mode {
                            FontMode::Pixel => FontMode::Standard,
                            FontMode::Standard => FontMode::Pixel,
                        };
                        changed = true;
                    }
                    3 => {
                        self.config.holiday_mode = if forward {
                            self.config.holiday_mode.cycle_next()
                        } else {
                            self.config.holiday_mode.cycle_prev()
                        };
                        self.refresh_active_holiday();
                        changed = true;
                    }
                    4 => {
                        self.config.display_server = match self.config.display_server {
                            DisplayServer::Wayland => DisplayServer::X11,
                            DisplayServer::X11 => DisplayServer::Wayland,
                        };
                        let supported = self.config.display_server.supported_backends();
                        if !supported.contains(&self.config.wallpaper_backend) {
                            self.config.wallpaper_backend = supported
                                .first()
                                .copied()
                                .unwrap_or(WallpaperBackend::Manual);
                        }
                        changed = true;
                    }
                    5 => {
                        let supported = self.config.display_server.supported_backends();
                        if !supported.is_empty() {
                            let cur_idx = supported
                                .iter()
                                .position(|&b| b == self.config.wallpaper_backend)
                                .unwrap_or(0);
                            let next_idx = if forward {
                                (cur_idx + 1) % supported.len()
                            } else if cur_idx == 0 {
                                supported.len() - 1
                            } else {
                                cur_idx - 1
                            };
                            if let Some(&next_backend) = supported.get(next_idx) {
                                self.config.wallpaper_backend = next_backend;
                                changed = true;
                            }
                        }
                    }
                    6 => {
                        self.config.create_backups = !self.effective_create_backups();
                        self.session_create_backups = None;
                        changed = true;
                    }
                    7 => {
                        self.config.auto_update_rules = !self.config.auto_update_rules;
                        changed = true;
                    }
                    _ => {}
                }

                if changed && let Err(e) = self.save_config_target(&self.config) {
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
}
