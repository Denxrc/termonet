//! Registry catalog sync, background worker polling, and confirmation modals.

use super::{AppState, WizardStep, rules_to_local_catalog};
#[cfg(feature = "registry")]
use super::{ConfirmAction, ConfirmModalState, ProgramItem, RegistryTaskResult};
use crate::i18n::get_translations;
use crate::registry::CatalogStatus;
#[cfg(feature = "registry")]
use crate::registry::{AutoUpdateOutcome, PreparedInstall, RegistryOps};
#[cfg(feature = "registry")]
use crate::template::HookTrustLevel;
use crate::template::ProgramRule;
#[cfg(feature = "registry")]
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
#[cfg(feature = "registry")]
use std::sync::Arc;
#[cfg(feature = "registry")]
use std::sync::mpsc::{self, TryRecvError};

impl AppState {
    /// Attaches a registry service (system or mock) to this `AppState`.
    #[cfg(feature = "registry")]
    pub fn set_registry(&mut self, registry: Arc<dyn RegistryOps>) {
        self.registry = Some(registry);
    }

    /// Runs weekly auto-update at TUI startup without blocking or failing offline.
    #[cfg(feature = "registry")]
    pub fn run_startup_auto_update(&mut self, now_epoch_secs: u64) {
        let Some(ref reg) = self.registry else {
            return;
        };
        let t = get_translations(self.config.language);
        match reg.maybe_auto_update(&self.config, now_epoch_secs) {
            AutoUpdateOutcome::Completed(report) if !report.updated.is_empty() => {
                self.set_status(
                    format!(
                        "{} {}",
                        t.registry_updated_success,
                        report.updated.join(", ")
                    ),
                    false,
                );
            }
            AutoUpdateOutcome::FailedNonFatal(warn) => {
                self.registry_notice = Some(format!("{} {}", t.registry_offline_notice, warn));
            }
            _ => {}
        }
    }

    fn refresh_local_catalog(&mut self) {
        let rules = if let Some(ref rules_dir) = self.custom_rules_dir {
            ProgramRule::load_all_with_warnings_from(Some(rules_dir))
                .map(|(rules, _)| rules)
                .unwrap_or_default()
        } else {
            ProgramRule::load_all().unwrap_or_default()
        };

        let catalog = rules_to_local_catalog(&rules);
        self.programs = rules
            .into_iter()
            .map(|rule| {
                Self::build_program_item_from_rule(
                    rule,
                    &self.config.enabled_programs,
                    Some(CatalogStatus::LocalCustom),
                    self.config.language,
                )
            })
            .collect();

        if self.selected_program_idx >= self.programs.len() {
            self.selected_program_idx = self.programs.len().saturating_sub(1);
        }
        if let Some(ref mut wizard) = self.wizard_state {
            wizard.catalog = catalog;
            wizard.refresh_pending_downloads();
            if wizard.step == WizardStep::Programs && wizard.selected_idx >= wizard.catalog.len() {
                wizard.selected_idx = wizard.catalog.len().saturating_sub(1);
            }
        }
        self.ensure_hook_index_valid();
    }

    /// Refreshes `programs` and `wizard_state.catalog` from attached registry + local rules.
    pub fn refresh_catalog(&mut self) {
        #[cfg(feature = "registry")]
        {
            let Some(ref reg) = self.registry else {
                self.refresh_local_catalog();
                return;
            };

            let rules_dir = reg.rules_dir().to_path_buf();
            let (local_rules, _) =
                ProgramRule::load_all_with_warnings_from(Some(&rules_dir)).unwrap_or_default();
            let mut rules_by_id: std::collections::HashMap<String, ProgramRule> = local_rules
                .into_iter()
                .map(|r| (r.effective_id(), r))
                .collect();

            match reg.catalog() {
                Ok((catalog, _warnings)) => {
                    let mut items = Vec::with_capacity(catalog.len());
                    for entry in &catalog {
                        match &entry.status {
                            CatalogStatus::Installed { repo, .. } => {
                                if let Some(rule) = rules_by_id.remove(&entry.id) {
                                    items.push(Self::build_program_item_from_rule(
                                        rule,
                                        &self.config.enabled_programs,
                                        Some(entry.status.clone()),
                                        self.config.language,
                                    ));
                                } else {
                                    let enabled = self.config.enabled_programs.iter().any(|p| {
                                        p.eq_ignore_ascii_case(&entry.id)
                                            || p.eq_ignore_ascii_case(&entry.name)
                                    });
                                    items.push(ProgramItem {
                                        id: entry.id.clone(),
                                        name: entry.name.clone(),
                                        output_path: format!("[{repo}] (missing local rule)"),
                                        enabled,
                                        reload_cmd: None,
                                        reload_desc: None,
                                        hook_enabled: false,
                                        rule: None,
                                        catalog_status: Some(entry.status.clone()),
                                    });
                                }
                            }
                            CatalogStatus::LocalCustom => {
                                if let Some(rule) = rules_by_id.remove(&entry.id) {
                                    items.push(Self::build_program_item_from_rule(
                                        rule,
                                        &self.config.enabled_programs,
                                        Some(entry.status.clone()),
                                        self.config.language,
                                    ));
                                }
                            }
                            CatalogStatus::Available { repo, compatible } => {
                                let display_path = if *compatible {
                                    format!("[{repo}]")
                                } else {
                                    let t = get_translations(self.config.language);
                                    format!("[{repo}] {}", t.programs_badge_incompatible)
                                };
                                items.push(ProgramItem {
                                    id: entry.id.clone(),
                                    name: entry.name.clone(),
                                    output_path: display_path,
                                    enabled: false,
                                    reload_cmd: None,
                                    reload_desc: None,
                                    hook_enabled: false,
                                    rule: None,
                                    catalog_status: Some(entry.status.clone()),
                                });
                            }
                        }
                    }
                    self.programs = items;
                    if self.selected_program_idx >= self.programs.len() {
                        self.selected_program_idx = self.programs.len().saturating_sub(1);
                    }
                    if let Some(ref mut wizard) = self.wizard_state {
                        wizard.catalog = catalog;
                        wizard.refresh_pending_downloads();
                        if wizard.step == WizardStep::Programs
                            && wizard.selected_idx >= wizard.catalog.len()
                        {
                            wizard.selected_idx = wizard.catalog.len().saturating_sub(1);
                        }
                    }
                    self.ensure_hook_index_valid();
                }
                Err(err) => {
                    let t = get_translations(self.config.language);
                    self.registry_notice = Some(format!("{} {}", t.registry_offline_notice, err));
                }
            }
        }
        #[cfg(not(feature = "registry"))]
        {
            self.refresh_local_catalog();
        }
    }

    /// Returns whether a background worker thread is currently in flight.
    #[must_use]
    pub fn has_active_background_task(&self) -> bool {
        #[cfg(feature = "registry")]
        {
            self.pending_registry_task.is_some()
        }
        #[cfg(not(feature = "registry"))]
        {
            false
        }
    }

    /// Polls any pending background registry task; returns true when state updated and needs redraw.
    pub fn poll_background_tasks(&mut self) -> bool {
        #[cfg(feature = "registry")]
        {
            let Some(ref rx) = self.pending_registry_task else {
                return false;
            };
            match rx.try_recv() {
                Ok(res) => {
                    self.pending_registry_task = None;
                    self.apply_registry_task_result(res);
                    true
                }
                Err(TryRecvError::Disconnected) => {
                    self.pending_registry_task = None;
                    let t = get_translations(self.config.language);
                    self.set_status(
                        format!("{} Registry worker disconnected", t.status_error_prefix),
                        true,
                    );
                    true
                }
                Err(TryRecvError::Empty) => false,
            }
        }
        #[cfg(not(feature = "registry"))]
        {
            false
        }
    }

    #[cfg(feature = "registry")]
    pub(super) fn run_or_spawn_registry<F>(&mut self, task_fn: F)
    where
        F: FnOnce(Arc<dyn RegistryOps>) -> RegistryTaskResult + Send + 'static,
    {
        let t = get_translations(self.config.language);
        let Some(ref reg) = self.registry else {
            self.set_status(t.registry_unavailable_err.to_string(), true);
            return;
        };

        if self.async_registry {
            if self.pending_registry_task.is_some() {
                return;
            }
            let reg_c = Arc::clone(reg);
            let (tx, rx) = mpsc::channel();
            self.pending_registry_task = Some(rx);
            self.set_status(t.registry_loading.to_string(), false);
            std::thread::spawn(move || {
                let res = task_fn(reg_c);
                let _ = tx.send(res);
            });
        } else {
            let res = task_fn(Arc::clone(reg));
            self.apply_registry_task_result(res);
        }
    }

    #[cfg(feature = "registry")]
    pub(super) fn apply_registry_task_result(&mut self, result: RegistryTaskResult) {
        let t = get_translations(self.config.language);
        match result {
            RegistryTaskResult::WizardSync(res) => {
                if let Err(err) = res {
                    self.registry_notice = Some(format!("{} {}", t.registry_offline_notice, err));
                }
                self.refresh_catalog();
                if self.registry_notice.is_none()
                    && self.status_message.as_deref() == Some(t.registry_loading)
                {
                    self.status_message = None;
                }
            }
            RegistryTaskResult::PrepareSingleInstall { id, result } => match result {
                Ok(prepared) => {
                    let has_yellow = prepared
                        .iter()
                        .any(|p| p.preview.reload_trust == HookTrustLevel::Yellow);
                    let warning_lines = Self::build_install_warning_lines(&prepared);
                    self.confirm_modal = Some(ConfirmModalState {
                        title: t.registry_confirm_install_title.to_string(),
                        warning_lines,
                        action: ConfirmAction::InstallProgram { id, prepared },
                        scroll: 0,
                        default_cancel: has_yellow,
                        focus_cancel: has_yellow,
                    });
                    if self.status_message.as_deref() == Some(t.registry_loading) {
                        self.status_message = None;
                    }
                }
                Err(err) => {
                    self.set_status(format!("{} {}", t.status_error_prefix, err), true);
                }
            },
            RegistryTaskResult::PrepareWizardInstall {
                saved_config,
                result,
            } => match result {
                Ok(prepared) => {
                    let has_yellow = prepared
                        .iter()
                        .any(|p| p.preview.reload_trust == HookTrustLevel::Yellow);
                    let warning_lines = Self::build_install_warning_lines(&prepared);
                    let title = if prepared.len() > 1 {
                        format!(
                            "{} ({}) ",
                            t.registry_confirm_install_title.trim_end(),
                            prepared.len()
                        )
                    } else {
                        t.registry_confirm_install_title.to_string()
                    };
                    self.confirm_modal = Some(ConfirmModalState {
                        title,
                        warning_lines,
                        action: ConfirmAction::WizardInstall {
                            saved_config,
                            prepared,
                        },
                        scroll: 0,
                        default_cancel: has_yellow,
                        focus_cancel: has_yellow,
                    });
                    if self.status_message.as_deref() == Some(t.registry_loading) {
                        self.status_message = None;
                    }
                }
                Err(err) => {
                    self.set_status(format!("{} {}", t.status_error_prefix, err), true);
                }
            },
            RegistryTaskResult::CheckUpdates(res) => match res {
                Ok(report) => {
                    self.refresh_catalog();
                    if !report.skipped_modified.is_empty()
                        || !report.skipped_hook_changed.is_empty()
                    {
                        let mut ids = Vec::new();
                        for id in report
                            .skipped_modified
                            .iter()
                            .chain(report.skipped_hook_changed.iter())
                        {
                            if !ids.contains(id) {
                                ids.push(id.clone());
                            }
                        }
                        let mut warning_lines = Vec::new();
                        if !report.skipped_modified.is_empty() {
                            warning_lines.push(format!(
                                "⚠ {} {}",
                                t.registry_modal_update_intro,
                                report.skipped_modified.join(", ")
                            ));
                        }
                        if !report.skipped_hook_changed.is_empty() {
                            warning_lines.push(format!(
                                "{} {}",
                                t.registry_hook_changed_notice,
                                report.skipped_hook_changed.join(", ")
                            ));
                        }
                        warning_lines.push(t.registry_modal_update_desc.to_string());
                        self.confirm_modal = Some(ConfirmModalState {
                            title: t.registry_confirm_update_title.to_string(),
                            warning_lines,
                            action: ConfirmAction::ForceUpdatePrograms { ids },
                            scroll: 0,
                            default_cancel: true,
                            focus_cancel: true,
                        });
                        if self.status_message.as_deref() == Some(t.registry_loading) {
                            self.status_message = None;
                        }
                    } else if !report.updated.is_empty() {
                        self.set_status(
                            format!(
                                "{} {}",
                                t.registry_updated_success,
                                report.updated.join(", ")
                            ),
                            false,
                        );
                    } else if !report.errors.is_empty() {
                        self.set_status(
                            format!("{} {}", t.status_error_prefix, report.errors.join("; ")),
                            true,
                        );
                    } else {
                        self.set_status(t.registry_up_to_date.to_string(), false);
                    }
                }
                Err(err) => {
                    self.set_status(format!("{} {}", t.status_error_prefix, err), true);
                }
            },
            RegistryTaskResult::CommitSingleInstall { id, result } => match result {
                Ok(_) => {
                    if !self
                        .config
                        .enabled_programs
                        .iter()
                        .any(|p| p.eq_ignore_ascii_case(&id))
                    {
                        self.config.enabled_programs.push(id.clone());
                    }
                    let save_res = self.save_config_target(&self.config);
                    self.refresh_catalog();
                    match save_res {
                        Ok(()) => self
                            .set_status(format!("{} {}", t.registry_installed_success, id), false),
                        Err(e) => {
                            self.set_status(format!("{} {}", t.status_config_save_error, e), true)
                        }
                    }
                }
                Err(err) => {
                    self.set_status(format!("{} {}", t.status_error_prefix, err), true);
                }
            },
            RegistryTaskResult::CommitWizardInstall {
                saved_config,
                result,
            } => match result {
                Ok(_) => {
                    let _ = self.complete_wizard_save(*saved_config);
                }
                Err(err) => {
                    self.set_status(format!("{} {}", t.status_error_prefix, err), true);
                }
            },
            RegistryTaskResult::ForceUpdate { ids, result } => match result {
                Ok(report) => {
                    self.refresh_catalog();
                    if !report.errors.is_empty() {
                        self.set_status(
                            format!("{} {}", t.status_error_prefix, report.errors.join("; ")),
                            true,
                        );
                    } else if report.updated.is_empty() {
                        self.set_status(
                            format!(
                                "{} {} ({})",
                                t.status_error_prefix,
                                t.registry_no_programs_updated,
                                ids.join(", ")
                            ),
                            true,
                        );
                    } else {
                        self.set_status(
                            format!(
                                "{} {}",
                                t.registry_updated_success,
                                report.updated.join(", ")
                            ),
                            false,
                        );
                    }
                }
                Err(err) => {
                    self.set_status(format!("{} {}", t.status_error_prefix, err), true);
                }
            },
            RegistryTaskResult::RemoveProgram { id, result } => match result {
                Ok(()) => {
                    self.config
                        .enabled_programs
                        .retain(|p| !p.eq_ignore_ascii_case(&id));
                    let save_res = self.save_config_target(&self.config);
                    self.refresh_catalog();
                    match save_res {
                        Ok(()) => {
                            self.set_status(format!("{} {}", t.registry_removed_success, id), false)
                        }
                        Err(e) => {
                            self.set_status(format!("{} {}", t.status_config_save_error, e), true)
                        }
                    }
                }
                Err(err) => {
                    self.set_status(format!("{} {}", t.status_error_prefix, err), true);
                }
            },
        }
    }

    /// Returns IDs selected in the wizard that are not yet downloaded from any repository.
    #[cfg(feature = "registry")]
    #[must_use]
    pub fn pending_wizard_downloads(&self) -> Vec<String> {
        let Some(ref wizard) = self.wizard_state else {
            return Vec::new();
        };
        wizard
            .config
            .enabled_programs
            .iter()
            .filter(|id| {
                wizard.catalog.iter().any(|entry| {
                    entry.id.eq_ignore_ascii_case(id)
                        && matches!(entry.status, CatalogStatus::Available { .. })
                })
            })
            .cloned()
            .collect()
    }

    #[cfg(feature = "registry")]
    fn build_install_warning_lines(prepared: &[PreparedInstall]) -> Vec<String> {
        let mut warning_lines = Vec::new();
        for p in prepared {
            let pv = &p.preview;
            warning_lines.push(format!(
                "{} ({}) [{}] v{}/t{}",
                pv.id, pv.name, pv.repo, pv.rule_version, pv.template_version
            ));
            warning_lines.push(format!("output_path: {}", pv.output_path));
            if let Some(ref target) = pv.target_config {
                warning_lines.push(format!("target_config: {target}"));
            }
            if let Some(ref cmd) = pv.reload_cmd {
                let prefix = if pv.reload_trust == HookTrustLevel::Yellow {
                    "WARNING [Yellow] reload_cmd"
                } else {
                    "WARNING reload_cmd"
                };
                warning_lines.push(format!("{prefix}: {cmd}"));
            }
        }
        warning_lines
    }

    /// Toggles the currently selected program item in Step 2, or opens install warning for `[↓]` items.
    pub fn toggle_current_program(&mut self) {
        let Some(item) = self.programs.get(self.selected_program_idx).cloned() else {
            return;
        };

        if let Some(CatalogStatus::Available { compatible, .. }) = item.catalog_status {
            let t = get_translations(self.config.language);
            if !compatible {
                self.set_status(t.registry_incompatible_err.to_string(), true);
                return;
            }
            #[cfg(feature = "registry")]
            {
                let item_id = item.id;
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
                self.set_status(t.registry_unavailable_err.to_string(), true);
            }
            return;
        }

        if let Some(item_mut) = self.programs.get_mut(self.selected_program_idx) {
            item_mut.enabled = !item_mut.enabled;
        }
        self.ensure_hook_index_valid();
    }

    /// Triggers manual repository index sync and updates installed programs.
    #[cfg(feature = "registry")]
    pub fn trigger_registry_update(&mut self) {
        let create_backups = self.config.create_backups;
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
            self.set_status(t.registry_local_remove_blocked.to_string(), true);
            return;
        }
        let template_name = item
            .rule
            .as_ref()
            .map(|r| r.template.clone())
            .unwrap_or_else(|| format!("{}.tmpl", item.id));
        self.confirm_modal = Some(ConfirmModalState {
            title: t.registry_confirm_remove_title.to_string(),
            warning_lines: vec![
                t.registry_modal_remove_desc.to_string(),
                format!("• rules/{}.toml", item.id),
                format!("• templates/{}", template_name),
                t.registry_modal_remove_safe.to_string(),
            ],
            action: ConfirmAction::RemoveProgram { id: item.id },
            scroll: 0,
            default_cancel: false,
            focus_cancel: false,
        });
    }

    /// Handles keyboard confirmation inside `ConfirmModalState`.
    #[cfg(feature = "registry")]
    pub fn handle_confirm_modal_key(&mut self, key: KeyEvent) {
        let Some(modal) = self.confirm_modal.clone() else {
            return;
        };
        let t = get_translations(self.config.language);

        match key.code {
            KeyCode::Up | KeyCode::Char('k') => {
                if let Some(ref mut m) = self.confirm_modal {
                    m.scroll = m.scroll.saturating_sub(1);
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if let Some(ref mut m) = self.confirm_modal {
                    m.scroll = m.scroll.saturating_add(1);
                }
            }
            KeyCode::PageUp => {
                if let Some(ref mut m) = self.confirm_modal {
                    m.scroll = m.scroll.saturating_sub(5);
                }
            }
            KeyCode::PageDown => {
                if let Some(ref mut m) = self.confirm_modal {
                    m.scroll = m.scroll.saturating_add(5);
                }
            }
            KeyCode::Left | KeyCode::Right | KeyCode::Tab => {
                if let Some(ref mut m) = self.confirm_modal {
                    m.focus_cancel = !m.focus_cancel;
                }
            }
            KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                self.confirm_modal = None;
            }
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.confirm_modal = None;
            }
            KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => {
                let explicit_yes = matches!(key.code, KeyCode::Char('y') | KeyCode::Char('Y'));
                if !explicit_yes && modal.focus_cancel {
                    self.confirm_modal = None;
                    return;
                }
                if self.registry.is_none() {
                    self.confirm_modal = None;
                    self.set_status(t.registry_unavailable_err.to_string(), true);
                    return;
                }
                self.confirm_modal = None;
                let create_backups = self.config.create_backups;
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
