//! Registry catalog sync and background worker polling for `AppState`.

mod actions;
mod worker;

#[cfg(feature = "registry")]
use std::sync::Arc;
#[cfg(feature = "registry")]
use std::sync::mpsc::{self, TryRecvError};

#[cfg(feature = "registry")]
use super::ProgramItem;
#[cfg(feature = "registry")]
use super::RegistryTaskResult;
use super::types::rules_to_local_catalog;
use super::{AppState, WizardStep};
#[cfg(feature = "registry")]
use crate::i18n::get_translations;
use crate::registry::CatalogStatus;
#[cfg(feature = "registry")]
use crate::registry::{AutoUpdateOutcome, RegistryOps};
use crate::template::ProgramRule;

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
    pub(in crate::tui::app) fn run_or_spawn_registry<F>(&mut self, task_fn: F)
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
}
