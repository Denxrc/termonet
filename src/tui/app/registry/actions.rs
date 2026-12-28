//! Interactive program toggles, update/removal triggers, and modal input handlers.

#[cfg(feature = "registry")]
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::i18n::get_translations;
use crate::registry::CatalogStatus;

use super::super::AppState;
#[cfg(feature = "registry")]
use super::super::{ActiveModal, ConfirmAction, ConfirmModalState, RegistryTaskResult};

impl AppState {
    /// Toggles the currently selected program item in Step 2, or opens install warning for `[↓]` items.
    pub fn toggle_current_program(&mut self) {
        let Some(item) = self.programs.get(self.selected_program_idx) else {
            return;
        };

        if let Some(CatalogStatus::Available { compatible, .. }) = item.catalog_status {
            let t = get_translations(self.config.language);
            if !compatible {
                self.set_status(t.tui.registry_incompatible_err.to_string(), true);
                return;
            }
            #[cfg(feature = "registry")]
            {
                let item_id = item.id.clone();
                let id_for_task = item_id.clone();
                self.run_or_spawn_registry(move |reg| {
                    let result = reg.prepare_install(std::slice::from_ref(&id_for_task), false);
                    RegistryTaskResult::PrepareSingleInstall {
                        id: item_id,
                        result,
                    }
                });
            }
            #[cfg(not(feature = "registry"))]
            {
                self.set_status(t.tui.registry_unavailable_err.to_string(), true);
            }
            return;
        }

        if let Some(item_mut) = self.programs.get_mut(self.selected_program_idx) {
            item_mut.enabled = !item_mut.enabled;
        }
    }

    /// Triggers manual repository index sync and updates installed programs.
    #[cfg(feature = "registry")]
    pub fn trigger_registry_update(&mut self) {
        let create_backups = self.effective_create_backups();
        self.run_or_spawn_registry(move |reg| {
            let res = reg.update_installed(false, create_backups);
            RegistryTaskResult::CheckUpdates(res)
        });
    }

    /// Prompts to delete downloaded files for a registry-tracked program in Step 2.
    #[cfg(feature = "registry")]
    pub fn trigger_remove_program(&mut self) {
        let t = get_translations(self.config.language);
        let Some(item) = self.programs.get(self.selected_program_idx).cloned() else {
            return;
        };
        if !matches!(item.catalog_status, Some(CatalogStatus::Installed { .. })) {
            self.set_status(t.tui.registry_local_remove_blocked.to_string(), true);
            return;
        }
        let mut warning_lines = vec![
            t.tui.registry_modal_remove_desc.to_string(),
            format!("• rules/{}.toml", item.id),
        ];
        match item.rule.as_ref() {
            Some(rule) => {
                let primary = rule.template.trim();
                if !primary.is_empty() {
                    warning_lines.push(format!("• templates/{primary}"));
                }
                for extra in rule.referenced_extra_template_names() {
                    if extra != primary {
                        warning_lines.push(format!("• templates/{extra}"));
                    }
                }
            }
            None => {
                warning_lines.push(format!("• templates/{}.tmpl", item.id));
            }
        }
        warning_lines.push(t.tui.registry_modal_remove_safe.to_string());
        self.active_modal = Some(ActiveModal::Confirm(ConfirmModalState {
            title: t.tui.registry_confirm_remove_title.to_string(),
            warning_lines,
            action: ConfirmAction::RemoveProgram { id: item.id },
            scroll: 0,
            default_cancel: false,
            show_yellow_hook_warning: false,
            focus_cancel: false,
        }));
    }

    /// Handles keyboard confirmation inside `ConfirmModalState` without cloning modal payloads on scroll/nav.
    #[cfg(feature = "registry")]
    pub fn handle_confirm_modal_key(&mut self, key: KeyEvent) {
        if !matches!(self.active_modal, Some(ActiveModal::Confirm(_))) {
            return;
        }
        let t = get_translations(self.config.language);

        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                if let Some(ActiveModal::Confirm(ref mut m)) = self.active_modal {
                    m.scroll = m.scroll.saturating_sub(1);
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if let Some(ActiveModal::Confirm(ref mut m)) = self.active_modal {
                    m.scroll = m.scroll.saturating_add(1);
                }
            }
            KeyCode::PageUp => {
                if let Some(ActiveModal::Confirm(ref mut m)) = self.active_modal {
                    m.scroll = m.scroll.saturating_sub(5);
                }
            }
            KeyCode::PageDown => {
                if let Some(ActiveModal::Confirm(ref mut m)) = self.active_modal {
                    m.scroll = m.scroll.saturating_add(5);
                }
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Tab => {
                if let Some(ActiveModal::Confirm(ref mut m)) = self.active_modal {
                    m.focus_cancel = !m.focus_cancel;
                }
            }
            KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                self.active_modal = None;
            }
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.active_modal = None;
            }
            KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => {
                let explicit_yes = matches!(key.code, KeyCode::Char('y') | KeyCode::Char('Y'));
                let Some(ActiveModal::Confirm(modal)) = self.active_modal.take() else {
                    return;
                };
                if !explicit_yes && modal.focus_cancel {
                    return;
                }
                if self.registry.is_none() {
                    self.set_status(t.tui.registry_unavailable_err.to_string(), true);
                    return;
                }
                let create_backups = self.effective_create_backups();
                match modal.action {
                    ConfirmAction::InstallProgram { id, prepared } => {
                        self.run_or_spawn_registry(move |reg| {
                            let result = reg.commit_install(&prepared, false, create_backups);
                            RegistryTaskResult::CommitSingleInstall { id, result }
                        });
                    }
                    ConfirmAction::WizardInstall {
                        saved_config,
                        prepared,
                    } => {
                        let bak = saved_config.create_backups;
                        self.run_or_spawn_registry(move |reg| {
                            let result = reg.commit_install(&prepared, false, bak);
                            RegistryTaskResult::CommitWizardInstall {
                                saved_config,
                                result,
                            }
                        });
                    }
                    ConfirmAction::ForceUpdatePrograms { ids } => {
                        let ids_task = ids.clone();
                        self.run_or_spawn_registry(move |reg| {
                            let result = reg.update_specific_ids(&ids_task, true, true);
                            RegistryTaskResult::ForceUpdate { ids, result }
                        });
                    }
                    ConfirmAction::RemoveProgram { id } => {
                        let id_task = id.clone();
                        self.run_or_spawn_registry(move |reg| {
                            let result = reg.remove_program(&id_task);
                            RegistryTaskResult::RemoveProgram { id, result }
                        });
                    }
                }
            }
            _ => {}
        }
    }
}
