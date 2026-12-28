//! Registry catalog sync and background worker polling for `AppState`.

mod actions;
mod worker;

use std::collections::HashMap;
#[cfg(feature = "registry")]
use std::sync::Arc;
#[cfg(feature = "registry")]
use std::sync::mpsc::{self, TryRecvError};

use super::ProgramItem;
#[cfg(feature = "registry")]
use super::RegistryTaskResult;
use super::types::rules_to_local_catalog;
use super::{AppState, WizardStep};
#[cfg(feature = "registry")]
use crate::i18n::get_translations;
use crate::registry::CatalogStatus;
#[cfg(feature = "registry")]
use crate::registry::RegistryOps;
use crate::template::ProgramRule;

impl AppState {
    /// Attaches a registry service (system or mock) to this `AppState`.
    #[cfg(feature = "registry")]
    pub fn set_registry(&mut self, registry: Arc<dyn RegistryOps>) {
        self.registry = Some(registry);
    }

    /// Schedules weekly auto-update to run non-blockingly on a background thread once `run_tui` starts.
    #[cfg(feature = "registry")]
    pub fn schedule_startup_auto_update(&mut self, now_epoch_secs: u64) {
        self.pending_startup_auto_update = Some(now_epoch_secs);
    }

    /// Launches any scheduled startup auto-update task (non-blocking when `async_registry` is enabled).
    pub(crate) fn trigger_scheduled_startup_auto_update(&mut self) {
        #[cfg(feature = "registry")]
        if let Some(now_epoch_secs) = self.pending_startup_auto_update.take() {
            self.run_startup_auto_update(now_epoch_secs);
        }
    }

    /// Runs weekly auto-update at TUI startup without blocking (when `async_registry` is enabled)
    /// or blocking explicit user registry actions.
    #[cfg(feature = "registry")]
    pub fn run_startup_auto_update(&mut self, now_epoch_secs: u64) {
        let Some(ref reg) = self.registry else {
            return;
        };
        let config_snapshot = self.config.clone();
        if self.async_registry {
            if self.pending_startup_task.is_some()
                || self.pending_registry_task.is_some()
                || self.pending_queued_registry_task.is_some()
            {
                return;
            }
            let reg_c = Arc::clone(reg);
            let (tx, rx) = mpsc::channel();
            match std::thread::Builder::new()
                .name("termonet-startup-reg".into())
                .spawn(move || {
                    let outcome = reg_c.maybe_auto_update(&config_snapshot, now_epoch_secs);
                    let _ = tx.send(RegistryTaskResult::StartupAutoUpdate(outcome));
                }) {
                Ok(_) => {
                    self.pending_startup_task = Some(rx);
                }
                Err(_) => {
                    // Startup auto-update is best-effort; skip silently if thread spawn hits EAGAIN.
                    self.pending_startup_task = None;
                }
            }
        } else {
            let outcome = reg.maybe_auto_update(&config_snapshot, now_epoch_secs);
            self.apply_registry_task_result(RegistryTaskResult::StartupAutoUpdate(outcome));
        }
    }

    fn capture_program_toggles(
        programs: &[ProgramItem],
        selected_idx: usize,
    ) -> (HashMap<String, (bool, bool)>, Option<String>) {
        let mut toggles = HashMap::new();
        for p in programs {
            if !matches!(p.catalog_status, Some(CatalogStatus::Available { .. })) {
                toggles.insert(p.id.to_ascii_lowercase(), (p.enabled, p.hook_enabled));
            }
        }
        let selected_id = programs.get(selected_idx).map(|p| p.id.clone());
        (toggles, selected_id)
    }

    fn apply_preserved_program_toggles(
        &mut self,
        mut items: Vec<ProgramItem>,
        toggles: &HashMap<String, (bool, bool)>,
        selected_id: Option<&str>,
    ) {
        for item in &mut items {
            if !matches!(item.catalog_status, Some(CatalogStatus::Available { .. }))
                && let Some(&(prev_enabled, prev_hook)) = toggles.get(&item.id.to_ascii_lowercase())
            {
                item.enabled = prev_enabled;
                item.hook_enabled = prev_hook && item.reload_cmd.is_some();
            }
        }
        self.programs = items;
        if let Some(prev_id) = selected_id
            && let Some(new_idx) = self
                .programs
                .iter()
                .position(|p| p.id.eq_ignore_ascii_case(prev_id))
        {
            self.selected_program_idx = new_idx;
        } else if self.selected_program_idx >= self.programs.len() {
            self.selected_program_idx = self.programs.len().saturating_sub(1);
        }
    }

    fn refresh_local_catalog(&mut self) {
        let (toggles, selected_id) =
            Self::capture_program_toggles(&self.programs, self.selected_program_idx);
        let rules = if let Some(ref rules_dir) = self.custom_rules_dir {
            ProgramRule::load_all_with_warnings_from(Some(rules_dir))
                .map(|(rules, _)| rules)
                .unwrap_or_default()
        } else {
            ProgramRule::load_all().unwrap_or_default()
        };

        let catalog = rules_to_local_catalog(&rules);
        let items: Vec<ProgramItem> = rules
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
        self.apply_preserved_program_toggles(items, &toggles, selected_id.as_deref());
        if let Some(ref mut wizard) = self.wizard_state {
            wizard.catalog = catalog;
            wizard.refresh_pending_downloads();
            if wizard.step == WizardStep::Programs && wizard.selected_idx >= wizard.catalog.len() {
                wizard.selected_idx = wizard.catalog.len().saturating_sub(1);
            }
        }
    }

    /// Refreshes `programs` and `wizard_state.catalog` from attached registry + local rules.
    pub fn refresh_catalog(&mut self) {
        #[cfg(feature = "registry")]
        {
            let Some(ref reg) = self.registry else {
                self.refresh_local_catalog();
                return;
            };
            let (toggles, selected_id) =
                Self::capture_program_toggles(&self.programs, self.selected_program_idx);

            match reg.catalog_with_rules() {
                Ok((catalog, mut rules_by_id, _warnings)) => {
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
                                        extra_targets: Vec::new(),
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
                                    format!("[{repo}] {}", t.tui.programs_badge_incompatible)
                                };
                                items.push(ProgramItem {
                                    id: entry.id.clone(),
                                    name: entry.name.clone(),
                                    output_path: display_path,
                                    extra_targets: Vec::new(),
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
                    self.apply_preserved_program_toggles(items, &toggles, selected_id.as_deref());
                    if let Some(ref mut wizard) = self.wizard_state {
                        wizard.catalog = catalog;
                        wizard.refresh_pending_downloads();
                        if wizard.step == WizardStep::Programs
                            && wizard.selected_idx >= wizard.catalog.len()
                        {
                            wizard.selected_idx = wizard.catalog.len().saturating_sub(1);
                        }
                    }
                }
                Err(err) => {
                    let t = get_translations(self.config.language);
                    self.registry_notice = Some(format!(
                        "{} {}",
                        t.tui.registry_offline_notice,
                        err.display_with(t)
                    ));
                }
            }
        }
        #[cfg(not(feature = "registry"))]
        {
            self.refresh_local_catalog();
        }
    }

    /// Returns whether any background worker thread is currently in flight.
    #[must_use]
    pub fn has_active_background_task(&self) -> bool {
        #[cfg(feature = "registry")]
        {
            self.pending_registry_task.is_some()
                || self.pending_startup_task.is_some()
                || self.pending_queued_registry_task.is_some()
        }
        #[cfg(not(feature = "registry"))]
        {
            false
        }
    }

    /// Polls any pending background registry tasks; returns true when state updated and needs redraw.
    pub fn poll_background_tasks(&mut self) -> bool {
        #[cfg(feature = "registry")]
        {
            let mut updated = false;

            if let Some(ref rx) = self.pending_startup_task {
                match rx.try_recv() {
                    Ok(res) => {
                        self.pending_startup_task = None;
                        self.apply_registry_task_result(res);
                        if let Some(queued_task) = self.pending_queued_registry_task.take() {
                            self.run_or_spawn_registry(queued_task);
                        }
                        updated = true;
                    }
                    Err(TryRecvError::Disconnected) => {
                        self.pending_startup_task = None;
                        if let Some(queued_task) = self.pending_queued_registry_task.take() {
                            self.run_or_spawn_registry(queued_task);
                        }
                        updated = true;
                    }
                    Err(TryRecvError::Empty) => {}
                }
            }

            if let Some(ref rx) = self.pending_registry_task {
                match rx.try_recv() {
                    Ok(res) => {
                        self.pending_registry_task = None;
                        self.apply_registry_task_result(res);
                        updated = true;
                    }
                    Err(TryRecvError::Disconnected) => {
                        self.pending_registry_task = None;
                        let t = get_translations(self.config.language);
                        self.set_status(
                            format!("{} Registry worker disconnected", t.tui.status_error_prefix),
                            true,
                        );
                        updated = true;
                    }
                    Err(TryRecvError::Empty) => {}
                }
            }

            updated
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
            self.set_status(t.tui.registry_unavailable_err.to_string(), true);
            return;
        };

        if self.async_registry {
            if self.pending_registry_task.is_some() || self.pending_queued_registry_task.is_some() {
                self.set_status(t.tui.registry_loading.to_string(), false);
                return;
            }
            if self.pending_startup_task.is_some() {
                // Serialize user registry operations behind startup auto-update so concurrent
                // background updates cannot race with user install/remove/update actions.
                self.pending_queued_registry_task = Some(Box::new(task_fn));
                self.set_status(t.tui.registry_loading.to_string(), false);
                return;
            }
            let reg_c = Arc::clone(reg);
            let (tx, rx) = mpsc::channel();
            match std::thread::Builder::new()
                .name("termonet-registry".into())
                .spawn(move || {
                    let res = task_fn(reg_c);
                    let _ = tx.send(res);
                }) {
                Ok(_) => {
                    self.pending_registry_task = Some(rx);
                    self.set_status(t.tui.registry_loading.to_string(), false);
                }
                Err(err) => {
                    self.set_status(format!("{} {}", t.tui.status_error_prefix, err), true);
                }
            }
        } else {
            let res = task_fn(Arc::clone(reg));
            self.apply_registry_task_result(res);
        }
    }
}
