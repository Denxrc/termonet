//! Package validation, memory preparation, and atomic commit/rollback installation.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;

use crate::error::{Result, TermonetError};
use crate::registry::types::{
    InstalledEntry, InstalledManifest, ParsedSemver, RegistryManifest, RegistryProgram, RepoConfig,
    is_version_compatible_parsed, parse_semver, sanitize_relative_repo_path, sha256_hex,
    validate_program_id,
};
use crate::template::{
    HookTrustLevel, ProgramRule, TemplateEngine, classify_reload_cmd, create_safety_backup,
    rules::PathSafetyContext,
};

/// Pre-indexed read-only lookup maps built once per install/update batch.
pub(super) struct RegistryLookupIndex<'a> {
    pub(super) parsed_current: ParsedSemver<'a>,
    pub(super) enabled_repos_by_name: HashMap<&'a str, &'a RepoConfig>,
    pub(super) prog_index: HashMap<(&'a str, &'a str), &'a RegistryProgram>,
    pub(super) installed_by_id: HashMap<&'a str, &'a InstalledEntry>,
}

impl<'a> RegistryLookupIndex<'a> {
    pub(super) fn build(
        current_version: &'a str,
        repos: &'a [RepoConfig],
        manifests: &'a HashMap<String, RegistryManifest>,
        installed: &'a InstalledManifest,
    ) -> Result<Self> {
        let parsed_current = parse_semver(current_version)?;
        let enabled_repos_by_name = repos
            .iter()
            .filter(|r| r.enabled)
            .map(|r| (r.name.as_str(), r))
            .collect();
        // First-wins insertion matches original `.iter().find()` semantics
        let mut prog_index: HashMap<(&'a str, &'a str), &'a RegistryProgram> = HashMap::new();
        for (repo_name, manifest) in manifests {
            for p in &manifest.programs {
                prog_index
                    .entry((repo_name.as_str(), p.id.as_str()))
                    .or_insert(p);
            }
        }
        let mut installed_by_id: HashMap<&'a str, &'a InstalledEntry> = HashMap::new();
        for entry in &installed.installed {
            installed_by_id.entry(entry.id.as_str()).or_insert(entry);
        }
        Ok(Self {
            parsed_current,
            enabled_repos_by_name,
            prog_index,
            installed_by_id,
        })
    }
}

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
        lookup: &RegistryLookupIndex<'a>,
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
            let repo = *lookup.enabled_repos_by_name.get(repo_name).ok_or_else(|| {
                TermonetError::Registry(format!(
                    "Repository '{repo_name}' is not configured or is disabled"
                ))
            })?;
            let prog = *lookup
                .prog_index
                .get(&(repo.name.as_str(), raw_id))
                .ok_or_else(|| {
                    TermonetError::Registry(format!(
                        "Program '{raw_id}' not found in repository '{repo_name}'"
                    ))
                })?;
            return Ok((repo, prog));
        }

        // If already installed and !force, pin to its installed repo
        if !force
            && let Some(entry) = lookup.installed_by_id.get(raw_id)
            && let Some(&repo) = lookup.enabled_repos_by_name.get(entry.repo.as_str())
            && let Some(&prog) = lookup.prog_index.get(&(repo.name.as_str(), raw_id))
        {
            return Ok((repo, prog));
        }

        for repo in repos.iter().filter(|r| r.enabled) {
            if let Some(&prog) = lookup.prog_index.get(&(repo.name.as_str(), raw_id)) {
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
        let (repos, _) = self.load_repos()?;
        self.sync_indexes_if_empty_for(&repos)?;
        let (manifests, _) = self.load_cached_manifests(&repos);
        let lookup =
            RegistryLookupIndex::build(&self.current_version, &repos, &manifests, &installed)?;
        let engine = TemplateEngine::new();
        let safety_ctx = PathSafetyContext::resolve_current()?;

        self.prepare_install_with_state(specs, force, &repos, &lookup, &engine, &safety_ctx)
    }

    pub(super) fn prepare_install_with_state<'a>(
        &self,
        specs: &[String],
        force: bool,
        repos: &'a [RepoConfig],
        lookup: &RegistryLookupIndex<'a>,
        engine: &TemplateEngine,
        safety_ctx: &PathSafetyContext,
    ) -> Result<Vec<PreparedInstall>> {
        if specs.is_empty() {
            return Ok(Vec::new());
        }

        let mut prepared = Vec::with_capacity(specs.len());
        let mut seen_ids = HashSet::new();

        for spec in specs {
            let (repo, prog) = self.resolve_target(spec, repos, lookup, force)?;
            if !seen_ids.insert(prog.id.as_str()) {
                continue;
            }

            if !is_version_compatible_parsed(&prog.min_termonet_version, &lookup.parsed_current)? {
                return Err(TermonetError::Registry(format!(
                    "Program '{}' requires Termonet >= {} (current version is {})",
                    prog.id, prog.min_termonet_version, self.current_version
                )));
            }

            let rule_file_name = format!("{}.toml", prog.id);
            let tmpl_file_name = format!("{}.tmpl", prog.id);
            let local_rule_path = self.paths.rules_dir.join(&rule_file_name);
            let tracked = lookup.installed_by_id.get(prog.id.as_str()).copied();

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
            safety_ctx.check_target_path(&resolved_out)?;
            if let Some(target_cfg) = parsed_rule.resolve_target_config() {
                safety_ctx.check_target_path(&target_cfg)?;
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
