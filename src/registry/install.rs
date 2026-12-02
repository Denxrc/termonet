//! Package validation, memory preparation, and atomic commit/rollback installation.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

use crate::error::{Result, TermonetError};
use crate::registry::types::{
    InstalledEntry, InstalledManifest, RegistryManifest, RegistryProgram, RepoConfig,
    is_version_compatible, sanitize_relative_repo_path, sha256_hex, validate_program_id,
};
use crate::template::{
    HookTrustLevel, ProgramRule, TemplateEngine, classify_reload_cmd, create_safety_backup,
    rules::check_target_path_safety,
};

use super::storage::{
    acquire_lock_file, entry_files_present, is_entry_locally_modified, join_repo_url,
    normalize_rule_template_field, read_bytes_if_exists, restore_or_remove_file,
    write_bytes_atomic,
};
use super::{InstallPreview, MAX_ASSET_BYTES, PreparedInstall, RegistryService, RegistryTransport};

impl<T: RegistryTransport> RegistryService<T> {
    fn resolve_target<'a>(
        &self,
        spec: &str,
        repos: &'a [RepoConfig],
        manifests: &'a HashMap<String, RegistryManifest>,
        installed: &InstalledManifest,
        force: bool,
    ) -> Result<(&'a RepoConfig, &'a RegistryProgram)> {
        let (explicit_repo, raw_id) = match spec.split_once('/') {
            Some((r, id)) => {
                validate_program_id(r)?;
                validate_program_id(id)?;
                (Some(r), id)
            }
            None => {
                validate_program_id(spec)?;
                (None, spec)
            }
        };

        if let Some(repo_name) = explicit_repo {
            let repo = repos
                .iter()
                .find(|r| r.enabled && r.name == repo_name)
                .ok_or_else(|| {
                    TermonetError::Registry(format!(
                        "Repository '{repo_name}' is not configured or is disabled"
                    ))
                })?;
            let prog = manifests
                .get(&repo.name)
                .and_then(|m| m.programs.iter().find(|p| p.id == raw_id))
                .ok_or_else(|| {
                    TermonetError::Registry(format!(
                        "Program '{raw_id}' not found in repository '{repo_name}'"
                    ))
                })?;
            return Ok((repo, prog));
        }

        // If already installed and !force, pin to its installed repo
        if !force
            && let Some(entry) = installed.installed.iter().find(|e| e.id == raw_id)
            && let Some(repo) = repos.iter().find(|r| r.enabled && r.name == entry.repo)
            && let Some(prog) = manifests
                .get(&repo.name)
                .and_then(|m| m.programs.iter().find(|p| p.id == raw_id))
        {
            return Ok((repo, prog));
        }

        for repo in repos.iter().filter(|r| r.enabled) {
            if let Some(prog) = manifests
                .get(&repo.name)
                .and_then(|m| m.programs.iter().find(|p| p.id == raw_id))
            {
                return Ok((repo, prog));
            }
        }

        Err(TermonetError::Registry(format!(
            "Program '{raw_id}' not found in any enabled repository"
        )))
    }

    /// Fetches and validates packages in memory so the UI/CLI can preview warnings before writing.
    pub fn prepare_install(&self, specs: &[String], force: bool) -> Result<Vec<PreparedInstall>> {
        if specs.is_empty() {
            return Ok(Vec::new());
        }

        let installed = self.load_reconciled_installed_manifest()?;
        self.sync_indexes_if_empty()?;
        let (repos, _) = self.load_repos()?;
        let (manifests, _) = self.load_cached_manifests(&repos);
        let engine = TemplateEngine::new();

        let mut prepared = Vec::with_capacity(specs.len());
        let mut seen_ids = HashSet::new();

        for spec in specs {
            let (repo, prog) = self.resolve_target(spec, &repos, &manifests, &installed, force)?;
            if !seen_ids.insert(prog.id.clone()) {
                continue;
            }

            if !is_version_compatible(&prog.min_termonet_version, &self.current_version)? {
                return Err(TermonetError::Registry(format!(
                    "Program '{}' requires Termonet >= {} (current version is {})",
                    prog.id, prog.min_termonet_version, self.current_version
                )));
            }

            let rule_file_name = format!("{}.toml", prog.id);
            let tmpl_file_name = format!("{}.tmpl", prog.id);
            let local_rule_path = self.paths.rules_dir.join(&rule_file_name);
            let tracked = installed.installed.iter().find(|e| e.id == prog.id);

            let has_local_conflict = match tracked {
                Some(entry) => {
                    entry.repo != repo.name || is_entry_locally_modified(&self.paths, entry)
                }
                None => fs::symlink_metadata(&local_rule_path).is_ok(),
            };

            if has_local_conflict && !force {
                return Err(TermonetError::Registry(format!(
                    "Local rule or edit conflict for '{}'; pass --force to overwrite",
                    prog.id
                )));
            }

            let rule_rel = sanitize_relative_repo_path(&prog.rule)?;
            let tmpl_rel = sanitize_relative_repo_path(&prog.template)?;
            let rule_url = join_repo_url(&repo.url, rule_rel);
            let tmpl_url = join_repo_url(&repo.url, tmpl_rel);

            let raw_rule = self.transport.fetch_text(&rule_url, MAX_ASSET_BYTES)?;
            let raw_tmpl = self.transport.fetch_text(&tmpl_url, MAX_ASSET_BYTES)?;

            let actual_rule_sha = sha256_hex(raw_rule.as_bytes());
            if !actual_rule_sha.eq_ignore_ascii_case(&prog.rule_sha256) {
                return Err(TermonetError::Registry(format!(
                    "SHA-256 mismatch for '{}': expected {}, got {}",
                    rule_url, prog.rule_sha256, actual_rule_sha
                )));
            }

            let actual_tmpl_sha = sha256_hex(raw_tmpl.as_bytes());
            if !actual_tmpl_sha.eq_ignore_ascii_case(&prog.template_sha256) {
                return Err(TermonetError::Registry(format!(
                    "SHA-256 mismatch for '{}': expected {}, got {}",
                    tmpl_url, prog.template_sha256, actual_tmpl_sha
                )));
            }

            let mut parsed_rule = ProgramRule::from_toml(&raw_rule)?;
            parsed_rule.id = prog.id.clone();
            engine.validate_syntax(&raw_tmpl)?;

            let resolved_out = parsed_rule.resolve_output_path();
            check_target_path_safety(&resolved_out)?;
            if let Some(target_cfg) = parsed_rule.resolve_target_config() {
                check_target_path_safety(&target_cfg)?;
            }

            let reload_trust = match parsed_rule.effective_reload_cmd() {
                Some(cmd) => {
                    let trust = classify_reload_cmd(cmd);
                    if trust == HookTrustLevel::Red {
                        return Err(TermonetError::Registry(format!(
                            "Refusing to prepare '{}': reload_cmd '{}' contains blocked dangerous commands",
                            prog.id, cmd
                        )));
                    }
                    trust
                }
                None => HookTrustLevel::Green,
            };

            let normalized_rule_bytes = normalize_rule_template_field(&raw_rule, &tmpl_file_name)?;
            parsed_rule.template = tmpl_file_name;

            prepared.push(PreparedInstall {
                preview: InstallPreview {
                    id: prog.id.clone(),
                    repo: repo.name.clone(),
                    name: parsed_rule.name.clone(),
                    output_path: parsed_rule.output_path.to_string_lossy().to_string(),
                    target_config: parsed_rule
                        .target_config
                        .as_ref()
                        .map(|p| p.to_string_lossy().to_string()),
                    reload_cmd: parsed_rule.reload_cmd.clone(),
                    reload_trust,
                    has_local_conflict,
                    rule_version: prog.rule_version,
                    template_version: prog.template_version,
                },
                rule_bytes: normalized_rule_bytes,
                template_bytes: raw_tmpl.into_bytes(),
                parsed_rule,
                upstream_rule_sha256: actual_rule_sha,
            });
        }

        Ok(prepared)
    }

    /// Atomically commits pre-validated packages to disk with rollback if a batch write or manifest save fails.
    pub fn commit_install(
        &self,
        prepared: &[PreparedInstall],
        force: bool,
        create_backups: bool,
    ) -> Result<Vec<String>> {
        if prepared.is_empty() {
            return Ok(Vec::new());
        }

        struct RollbackPair {
            rule_path: PathBuf,
            tmpl_path: PathBuf,
            prev_rule: Option<Vec<u8>>,
            prev_tmpl: Option<Vec<u8>>,
        }

        let _lock = acquire_lock_file(&self.installed_lock_path())?;
        let mut manifest = self.load_installed_manifest()?;
        manifest
            .installed
            .retain(|e| entry_files_present(&self.paths, e));

        if !force {
            for item in prepared {
                let id = &item.preview.id;
                let local_rule_path = self.paths.rules_dir.join(format!("{id}.toml"));
                let conflict = match manifest.installed.iter().find(|e| e.id == *id) {
                    Some(entry) => {
                        entry.repo != item.preview.repo
                            || is_entry_locally_modified(&self.paths, entry)
                    }
                    None => fs::symlink_metadata(&local_rule_path).is_ok(),
                };
                if conflict {
                    return Err(TermonetError::Registry(format!(
                        "Local rule or edit conflict for '{}'; pass --force to overwrite",
                        id
                    )));
                }
            }
        }

        let prev_manifest_bytes = read_bytes_if_exists(&self.paths.installed_file)?;
        let mut rollback_stack: Vec<RollbackPair> = Vec::with_capacity(prepared.len());
        let mut installed_ids = Vec::with_capacity(prepared.len());

        let rollback_all = |stack: &[RollbackPair], prev_manifest: Option<&[u8]>| {
            for pair in stack.iter().rev() {
                let _ = restore_or_remove_file(&pair.rule_path, pair.prev_rule.as_deref());
                let _ = restore_or_remove_file(&pair.tmpl_path, pair.prev_tmpl.as_deref());
            }
            let _ = restore_or_remove_file(&self.paths.installed_file, prev_manifest);
        };

        for item in prepared {
            let id = &item.preview.id;
            let rule_file = format!("{id}.toml");
            let tmpl_file = format!("{id}.tmpl");
            let rule_path = self.paths.rules_dir.join(&rule_file);
            let tmpl_path = self.paths.templates_dir.join(&tmpl_file);

            let prev_rule = match read_bytes_if_exists(&rule_path) {
                Ok(b) => b,
                Err(err) => {
                    rollback_all(&rollback_stack, prev_manifest_bytes.as_deref());
                    return Err(err);
                }
            };
            let prev_tmpl = match read_bytes_if_exists(&tmpl_path) {
                Ok(b) => b,
                Err(err) => {
                    rollback_all(&rollback_stack, prev_manifest_bytes.as_deref());
                    return Err(err);
                }
            };

            if force && create_backups {
                if fs::symlink_metadata(&rule_path).is_ok()
                    && let Err(err) = create_safety_backup(&rule_path)
                {
                    rollback_all(&rollback_stack, prev_manifest_bytes.as_deref());
                    return Err(err);
                }
                if fs::symlink_metadata(&tmpl_path).is_ok()
                    && let Err(err) = create_safety_backup(&tmpl_path)
                {
                    rollback_all(&rollback_stack, prev_manifest_bytes.as_deref());
                    return Err(err);
                }
            }

            if let Err(err) = write_bytes_atomic(&rule_path, &item.rule_bytes) {
                rollback_all(&rollback_stack, prev_manifest_bytes.as_deref());
                return Err(err);
            }

            if let Err(err) = write_bytes_atomic(&tmpl_path, &item.template_bytes) {
                let _ = restore_or_remove_file(&rule_path, prev_rule.as_deref());
                rollback_all(&rollback_stack, prev_manifest_bytes.as_deref());
                return Err(err);
            }

            rollback_stack.push(RollbackPair {
                rule_path,
                tmpl_path,
                prev_rule,
                prev_tmpl,
            });

            let new_entry = InstalledEntry {
                id: id.clone(),
                repo: item.preview.repo.clone(),
                rule_file,
                template_file: tmpl_file,
                rule_version: item.preview.rule_version,
                template_version: item.preview.template_version,
                rule_sha256: sha256_hex(&item.rule_bytes),
                template_sha256: sha256_hex(&item.template_bytes),
                upstream_rule_sha256: Some(item.upstream_rule_sha256.clone()),
            };

            if let Some(existing) = manifest.installed.iter_mut().find(|e| e.id == *id) {
                *existing = new_entry;
            } else {
                manifest.installed.push(new_entry);
            }
            installed_ids.push(id.clone());
        }

        if let Err(err) = self.save_installed_manifest(&manifest) {
            rollback_all(&rollback_stack, prev_manifest_bytes.as_deref());
            return Err(err);
        }

        Ok(installed_ids)
    }

    /// Convenience helper calling `prepare_install` followed by `commit_install`.
    pub fn install_programs(
        &self,
        specs: &[String],
        force: bool,
        create_backups: bool,
    ) -> Result<Vec<String>> {
        let prepared = self.prepare_install(specs, force)?;
        self.commit_install(&prepared, force, create_backups)
    }
}
