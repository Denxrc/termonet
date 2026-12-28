//! Installed program updates, weekly background update guard, and removal.

use std::fs;

use crate::config::{AppConfig, AppStateCache};
use crate::error::{Result, TermonetError};
use crate::registry::types::{
    UpdateReport, is_version_compatible_parsed, sanitize_single_filename, validate_program_id,
};
use crate::template::{ProgramRule, TemplateEngine, rules::PathSafetyContext};

use super::install::RegistryLookupIndex;

use super::storage::{
    acquire_lock_file, entry_needs_upgrade, is_entry_locally_modified, read_bytes_if_exists,
    remove_file_if_exists, restore_or_remove_file,
};
use super::{AutoUpdateOutcome, RegistryService, RegistryTransport, WEEKLY_SYNC_INTERVAL_SECS};

impl<T: RegistryTransport> RegistryService<T> {
    /// Updates all tracked installed programs from their pinned repositories.
    pub fn update_installed(&self, force: bool, create_backups: bool) -> Result<UpdateReport> {
        self.update_selected(None, force, create_backups)
    }

    /// Updates only the specified tracked program IDs without touching other installed apps.
    pub fn update_specific_ids(
        &self,
        ids: &[String],
        force: bool,
        create_backups: bool,
    ) -> Result<UpdateReport> {
        self.update_selected(Some(ids), force, create_backups)
    }

    fn update_selected(
        &self,
        filter_ids: Option<&[String]>,
        force: bool,
        create_backups: bool,
    ) -> Result<UpdateReport> {
        let sync_warnings = self.sync_indexes()?;
        let mut report = UpdateReport {
            errors: sync_warnings,
            ..Default::default()
        };

        let installed = self.load_reconciled_installed_manifest()?;
        if installed.installed.is_empty() {
            return Ok(report);
        }

        let (repos, _) = self.load_repos()?;
        let (manifests, _) = self.load_cached_manifests(&repos);
        let lookup =
            RegistryLookupIndex::build(&self.current_version, &repos, &manifests, &installed)?;
        let engine = TemplateEngine::new();
        let safety_ctx = PathSafetyContext::resolve_current()?;
        let mut to_commit = Vec::new();

        for entry in &installed.installed {
            if let Some(allowed) = filter_ids
                && !allowed.iter().any(|id| id == &entry.id)
            {
                continue;
            }
            let Some(&repo) = lookup.enabled_repos_by_name.get(entry.repo.as_str()) else {
                report.errors.push(crate::i18n::render_tpl(
                    crate::i18n::current().err.registry.pinned_repo_disabled,
                    &[("{repo}", &entry.repo), ("{id}", &entry.id)],
                ));
                continue;
            };
            let Some(&upstream) = lookup
                .prog_index
                .get(&(repo.name.as_str(), entry.id.as_str()))
            else {
                report.errors.push(crate::i18n::render_tpl(
                    crate::i18n::current()
                        .err
                        .registry
                        .program_missing_in_pinned,
                    &[("{id}", &entry.id), ("{repo}", &entry.repo)],
                ));
                continue;
            };

            match is_version_compatible_parsed(
                &upstream.min_termonet_version,
                &lookup.parsed_current,
            ) {
                Ok(true) => {}
                Ok(false) => {
                    report.skipped_incompatible.push(entry.id.clone());
                    continue;
                }
                Err(err) => {
                    report.errors.push(err.display_current().to_string());
                    continue;
                }
            }

            if !force && is_entry_locally_modified(&self.paths, entry) {
                report.skipped_modified.push(entry.id.clone());
                continue;
            }

            let needs_upgrade = entry_needs_upgrade(entry, upstream);

            if !needs_upgrade && !force {
                report.up_to_date.push(entry.id.clone());
                continue;
            }

            let current_rule_cmd =
                sanitize_single_filename(&entry.rule_file)
                    .ok()
                    .and_then(|name| {
                        fs::read_to_string(self.paths.rules_dir.join(name))
                            .ok()
                            .and_then(|raw| ProgramRule::from_toml(&raw).ok())
                            .and_then(|r| r.effective_reload_cmd().map(str::to_string))
                    });

            let spec = format!("{}/{}", entry.repo, entry.id);
            match self.prepare_install_with_state(
                &[spec],
                true,
                &repos,
                &lookup,
                &engine,
                &safety_ctx,
            ) {
                Ok(mut prepared) => {
                    if let Some(pkg) = prepared.pop() {
                        let new_cmd = pkg.parsed_rule.effective_reload_cmd();
                        if !force && current_rule_cmd.as_deref() != new_cmd {
                            report.skipped_hook_changed.push(entry.id.clone());
                            continue;
                        }
                        to_commit.push(pkg);
                    }
                }
                Err(err) => report
                    .errors
                    .push(format!("Failed preparing '{}': {}", entry.id, err)),
            }
        }

        if !to_commit.is_empty() {
            match self.commit_updates(&to_commit, force, create_backups) {
                Ok(outcome) => {
                    report.updated.extend(outcome.updated);
                    report.skipped_modified.extend(outcome.skipped_modified);
                    report
                        .skipped_hook_changed
                        .extend(outcome.skipped_hook_changed);
                }
                Err(err) => report
                    .errors
                    .push(format!("Failed committing updates: {err}")),
            }
        }

        Ok(report)
    }

    /// Removes registry-tracked rule/template files and unregisters the entry from `installed.toml`.
    pub fn remove_program(&self, id: &str) -> Result<()> {
        validate_program_id(id)?;
        let _lock = acquire_lock_file(&self.installed_lock_path())?;
        let mut manifest = self.load_installed_manifest()?;
        let pos = manifest
            .installed
            .iter()
            .position(|e| e.id == id)
            .ok_or_else(|| {
                TermonetError::Registry(crate::i18n::render_tpl(
                    crate::i18n::current()
                        .err
                        .registry
                        .program_not_registry_managed,
                    &[("{id}", id)],
                ))
            })?;

        let entry = manifest.installed.remove(pos);
        sanitize_single_filename(&entry.rule_file)?;
        if !entry.template_file.is_empty() {
            sanitize_single_filename(&entry.template_file)?;
        }
        for asset in &entry.extra_templates {
            sanitize_single_filename(&asset.file)?;
        }

        let mut target_paths = Vec::with_capacity(2 + entry.extra_templates.len());
        target_paths.push(self.paths.rules_dir.join(&entry.rule_file));
        if !entry.template_file.is_empty() {
            target_paths.push(self.paths.templates_dir.join(&entry.template_file));
        }
        for asset in &entry.extra_templates {
            target_paths.push(self.paths.templates_dir.join(&asset.file));
        }

        let mut backups = Vec::with_capacity(target_paths.len());
        for path in target_paths {
            let prev = read_bytes_if_exists(&path)?;
            backups.push((path, prev));
        }

        for (idx, (path, _)) in backups.iter().enumerate() {
            if let Err(err) = remove_file_if_exists(path) {
                for (prev_path, prev_bytes) in backups[..idx].iter().rev() {
                    let _ = restore_or_remove_file(prev_path, prev_bytes.as_deref());
                }
                return Err(err);
            }
        }

        if let Err(err) = self.save_installed_manifest(&manifest) {
            for (prev_path, prev_bytes) in backups.iter().rev() {
                let _ = restore_or_remove_file(prev_path, prev_bytes.as_deref());
            }
            return Err(err);
        }
        Ok(())
    }

    /// Runs weekly auto-update if enabled, 7 days have elapsed, and tracked apps exist.
    pub fn maybe_auto_update(&self, config: &AppConfig, now_epoch_secs: u64) -> AutoUpdateOutcome {
        if !config.auto_update_rules {
            return AutoUpdateOutcome::SkippedDisabled;
        }

        match self.load_reconciled_installed_manifest() {
            Ok(m) if !m.installed.is_empty() => {}
            Ok(_) => return AutoUpdateOutcome::SkippedNothingInstalled,
            Err(err) => {
                return AutoUpdateOutcome::FailedNonFatal(err.display_current().to_string());
            }
        }

        let state = AppStateCache::load_from_path(&self.paths.state_file).unwrap_or_default();
        if let Some(last_sync) = state.last_registry_sync_at
            && now_epoch_secs.saturating_sub(last_sync) < WEEKLY_SYNC_INTERVAL_SECS
        {
            return AutoUpdateOutcome::SkippedIntervalNotElapsed;
        }

        match self.update_installed(false, config.create_backups) {
            Ok(report) => AutoUpdateOutcome::Completed(report),
            Err(err) => AutoUpdateOutcome::FailedNonFatal(err.display_current().to_string()),
        }
    }
}
