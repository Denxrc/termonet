//! Background worker result application and install preview helpers.

#![cfg(feature = "registry")]

use crate::i18n::get_translations;
use crate::registry::{AutoUpdateOutcome, CatalogStatus, PreparedInstall};
use crate::template::HookTrustLevel;

use super::super::{ActiveModal, AppState, ConfirmAction, ConfirmModalState, RegistryTaskResult};

impl AppState {
    pub(in crate::tui::app) fn apply_registry_task_result(&mut self, result: RegistryTaskResult) {
        let t = get_translations(self.config.language);
        match result {
            RegistryTaskResult::StartupAutoUpdate(outcome) => match outcome {
                AutoUpdateOutcome::Completed(report) => {
                    // Always refresh catalog after a completed sync so newly discovered
                    // available apps, descriptions, and update badges appear immediately.
                    self.refresh_catalog();
                    if !report.updated.is_empty() {
                        self.set_status(
                            format!(
                                "{} {}",
                                t.tui.registry_updated_success,
                                report.updated.join(", ")
                            ),
                            false,
                        );
                    }
                }
                AutoUpdateOutcome::FailedNonFatal(warn) => {
                    self.registry_notice =
                        Some(format!("{} {}", t.tui.registry_offline_notice, warn));
                }
                _ => {}
            },
            RegistryTaskResult::WizardSync(res) => {
                if let Err(err) = res {
                    self.registry_notice = Some(format!(
                        "{} {}",
                        t.tui.registry_offline_notice,
                        err.display_with(t)
                    ));
                }
                self.refresh_catalog();
                if self.registry_notice.is_none()
                    && self.status_message.as_deref() == Some(t.tui.registry_loading)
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
                    self.active_modal = Some(ActiveModal::Confirm(ConfirmModalState {
                        title: t.tui.registry_confirm_install_title.to_string(),
                        warning_lines,
                        action: ConfirmAction::InstallProgram { id, prepared },
                        scroll: 0,
                        default_cancel: has_yellow,
                        show_yellow_hook_warning: has_yellow,
                        focus_cancel: has_yellow,
                    }));
                    if self.status_message.as_deref() == Some(t.tui.registry_loading) {
                        self.status_message = None;
                    }
                }
                Err(err) => {
                    self.set_status(
                        format!("{} {}", t.tui.status_error_prefix, err.display_with(t)),
                        true,
                    );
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
                            t.tui.registry_confirm_install_title.trim_end(),
                            prepared.len()
                        )
                    } else {
                        t.tui.registry_confirm_install_title.to_string()
                    };
                    self.active_modal = Some(ActiveModal::Confirm(ConfirmModalState {
                        title,
                        warning_lines,
                        action: ConfirmAction::WizardInstall {
                            saved_config,
                            prepared,
                        },
                        scroll: 0,
                        default_cancel: has_yellow,
                        show_yellow_hook_warning: has_yellow,
                        focus_cancel: has_yellow,
                    }));
                    if self.status_message.as_deref() == Some(t.tui.registry_loading) {
                        self.status_message = None;
                    }
                }
                Err(err) => {
                    self.set_status(
                        format!("{} {}", t.tui.status_error_prefix, err.display_with(t)),
                        true,
                    );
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
                                t.tui.registry_modal_update_intro,
                                report.skipped_modified.join(", ")
                            ));
                        }
                        if !report.skipped_hook_changed.is_empty() {
                            warning_lines.push(format!(
                                "{} {}",
                                t.tui.registry_hook_changed_notice,
                                report.skipped_hook_changed.join(", ")
                            ));
                        }
                        warning_lines.push(t.tui.registry_modal_update_desc.to_string());
                        self.active_modal = Some(ActiveModal::Confirm(ConfirmModalState {
                            title: t.tui.registry_confirm_update_title.to_string(),
                            warning_lines,
                            action: ConfirmAction::ForceUpdatePrograms { ids },
                            scroll: 0,
                            default_cancel: true,
                            show_yellow_hook_warning: false,
                            focus_cancel: true,
                        }));
                        if self.status_message.as_deref() == Some(t.tui.registry_loading) {
                            self.status_message = None;
                        }
                    } else if !report.updated.is_empty() {
                        self.set_status(
                            format!(
                                "{} {}",
                                t.tui.registry_updated_success,
                                report.updated.join(", ")
                            ),
                            false,
                        );
                    } else if !report.errors.is_empty() {
                        self.set_status(
                            format!("{} {}", t.tui.status_error_prefix, report.errors.join("; ")),
                            true,
                        );
                    } else {
                        self.set_status(t.tui.registry_up_to_date.to_string(), false);
                    }
                }
                Err(err) => {
                    self.set_status(
                        format!("{} {}", t.tui.status_error_prefix, err.display_with(t)),
                        true,
                    );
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
                        Ok(()) => self.set_status(
                            format!("{} {}", t.tui.registry_installed_success, id),
                            false,
                        ),
                        Err(e) => self.set_status(
                            format!("{} {}", t.tui.status_config_save_error, e.display_with(t)),
                            true,
                        ),
                    }
                }
                Err(err) => {
                    self.set_status(
                        format!("{} {}", t.tui.status_error_prefix, err.display_with(t)),
                        true,
                    );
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
                    self.set_status(
                        format!("{} {}", t.tui.status_error_prefix, err.display_with(t)),
                        true,
                    );
                }
            },
            RegistryTaskResult::ForceUpdate { ids, result } => match result {
                Ok(report) => {
                    self.refresh_catalog();
                    if !report.errors.is_empty() {
                        self.set_status(
                            format!("{} {}", t.tui.status_error_prefix, report.errors.join("; ")),
                            true,
                        );
                    } else if report.updated.is_empty() {
                        self.set_status(
                            format!(
                                "{} {} ({})",
                                t.tui.status_error_prefix,
                                t.tui.registry_no_programs_updated,
                                ids.join(", ")
                            ),
                            true,
                        );
                    } else {
                        self.set_status(
                            format!(
                                "{} {}",
                                t.tui.registry_updated_success,
                                report.updated.join(", ")
                            ),
                            false,
                        );
                    }
                }
                Err(err) => {
                    self.set_status(
                        format!("{} {}", t.tui.status_error_prefix, err.display_with(t)),
                        true,
                    );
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
                        Ok(()) => self.set_status(
                            format!("{} {}", t.tui.registry_removed_success, id),
                            false,
                        ),
                        Err(e) => self.set_status(
                            format!("{} {}", t.tui.status_config_save_error, e.display_with(t)),
                            true,
                        ),
                    }
                }
                Err(err) => {
                    self.set_status(
                        format!("{} {}", t.tui.status_error_prefix, err.display_with(t)),
                        true,
                    );
                }
            },
        }
    }

    /// Returns IDs selected in the wizard that are not yet downloaded from any repository.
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

    fn build_install_warning_lines(prepared: &[PreparedInstall]) -> Vec<String> {
        let mut warning_lines = Vec::new();
        for p in prepared {
            let pv = &p.preview;
            if pv.template_version == 0 {
                warning_lines.push(format!(
                    "{} ({}) [{}] v{}",
                    pv.id, pv.name, pv.repo, pv.rule_version
                ));
            } else {
                warning_lines.push(format!(
                    "{} ({}) [{}] v{}/t{}",
                    pv.id, pv.name, pv.repo, pv.rule_version, pv.template_version
                ));
            }
            if let Some(ref out) = pv.output_path {
                warning_lines.push(format!("output_path: {out}"));
            }
            if let Some(ref target) = pv.target_config {
                warning_lines.push(format!("target_config: {target}"));
            }
            for file in &pv.extra_files {
                warning_lines.push(format!("extra_file: {}", file.display_summary()));
                if let Some(ref target) = file.target_config {
                    warning_lines.push(format!("target_config: {target}"));
                }
            }
            for patch_summary in crate::registry::grouped_patch_summaries(&pv.patches) {
                warning_lines.push(format!("patch: {patch_summary}"));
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
}
