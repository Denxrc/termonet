//! Package validation, memory preparation, and atomic commit/rollback installation.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use crate::config::AppPaths;
use crate::error::{Result, TermonetError};
use crate::registry::types::{
    InstalledEntry, InstalledManifest, InstalledTemplateAsset, ParsedSemver, PreparedTemplateFile,
    PreviewFileTarget, PreviewPatchTarget, RegistryManifest, RegistryProgram, RepoConfig,
    is_version_compatible_parsed, parse_semver, sanitize_relative_repo_path,
    sanitize_single_filename, sha256_hex, validate_program_id,
};
use crate::template::{
    HookTrustLevel, ProgramRule, TemplateEngine, classify_reload_cmd, create_safety_backup,
    rules::PathSafetyContext,
};

/// Result of lock-protected update commit revalidation.
pub(super) struct UpdateCommitOutcome {
    pub(super) updated: Vec<String>,
    pub(super) skipped_modified: Vec<String>,
    pub(super) skipped_hook_changed: Vec<String>,
}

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
    normalize_rule_template_field, read_bytes_if_exists, remove_file_if_exists,
    restore_or_remove_file, write_bytes_atomic,
};
use super::{InstallPreview, MAX_ASSET_BYTES, PreparedInstall, RegistryService, RegistryTransport};

fn validate_toml_value_jinja(val: &toml::Value, engine: &TemplateEngine) -> Result<()> {
    match val {
        toml::Value::String(s) => engine.validate_syntax(s),
        toml::Value::Array(items) => {
            for item in items {
                validate_toml_value_jinja(item, engine)?;
            }
            Ok(())
        }
        toml::Value::Table(table) => {
            for (key, nested) in table {
                engine.validate_syntax(key)?;
                validate_toml_value_jinja(nested, engine)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn has_untracked_template_conflict<'a>(
    templates_dir: &Path,
    tracked: Option<&InstalledEntry>,
    primary_filename: Option<&'a str>,
    extra_filenames: impl IntoIterator<Item = &'a str>,
) -> Result<bool> {
    let mut owned: HashSet<&str> = HashSet::new();
    if let Some(entry) = tracked {
        if !entry.template_file.is_empty() {
            owned.insert(entry.template_file.as_str());
        }
        for asset in &entry.extra_templates {
            owned.insert(asset.file.as_str());
        }
    }

    for fname in primary_filename.into_iter().chain(extra_filenames) {
        sanitize_single_filename(fname)?;
        if owned.contains(fname) {
            continue;
        }
        // Only treat non-directories (regular files and symlinks) as conflicts so tests
        // simulating write failures with a blocking directory still exercise rollback.
        if fs::symlink_metadata(templates_dir.join(fname)).is_ok_and(|m| !m.is_dir()) {
            return Ok(true);
        }
    }

    Ok(false)
}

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
            let re = &crate::i18n::current().err.registry;
            let repo = *lookup.enabled_repos_by_name.get(repo_name).ok_or_else(|| {
                TermonetError::Registry(crate::i18n::render_tpl(
                    re.repo_disabled_or_missing,
                    &[("{repo}", repo_name)],
                ))
            })?;
            let prog = *lookup
                .prog_index
                .get(&(repo.name.as_str(), raw_id))
                .ok_or_else(|| {
                    TermonetError::Registry(crate::i18n::render_tpl(
                        re.program_not_found_in_repo,
                        &[("{id}", raw_id), ("{repo}", repo_name)],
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

        Err(TermonetError::Registry(crate::i18n::render_tpl(
            crate::i18n::current().err.registry.program_not_found_any,
            &[("{id}", raw_id)],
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

        struct ExtraFetchPlan {
            local_filename: String,
            version: u32,
            sha256: String,
            url_idx: usize,
        }

        struct PackageFetchPlan<'b> {
            repo: &'b RepoConfig,
            prog: &'b RegistryProgram,
            has_local_conflict: bool,
            primary_tmpl_name: Option<String>,
            rule_url_idx: usize,
            tmpl_url_idx: Option<usize>,
            extras: Vec<ExtraFetchPlan>,
        }

        let mut plans: Vec<PackageFetchPlan<'a>> = Vec::with_capacity(specs.len());
        let mut fetch_urls: Vec<String> = Vec::with_capacity(specs.len() * 2);
        let mut seen_ids = HashSet::new();

        // Phase 1: resolve targets, validate metadata/conflicts, and collect all remote URLs.
        for spec in specs {
            let (repo, prog) = self.resolve_target(spec, repos, lookup, force)?;
            if !seen_ids.insert(prog.id.as_str()) {
                continue;
            }

            if !is_version_compatible_parsed(&prog.min_termonet_version, &lookup.parsed_current)? {
                return Err(TermonetError::Registry(crate::i18n::render_tpl(
                    crate::i18n::current().err.registry.requires_newer_termonet,
                    &[
                        ("{id}", &prog.id),
                        ("{min}", &prog.min_termonet_version),
                        ("{current}", &self.current_version),
                    ],
                )));
            }

            let rule_file_name = format!("{}.toml", prog.id);
            let local_rule_path = self.paths.rules_dir.join(&rule_file_name);
            let tracked = lookup.installed_by_id.get(prog.id.as_str()).copied();

            let has_primary_manifest = !prog.template.is_empty();
            if has_primary_manifest == prog.template_sha256.is_empty() {
                return Err(TermonetError::Registry(crate::i18n::render_tpl(
                    crate::i18n::current()
                        .err
                        .registry
                        .manifest_inconsistent_template,
                    &[("{id}", &prog.id)],
                )));
            }
            let primary_tmpl_name = has_primary_manifest.then(|| format!("{}.tmpl", prog.id));
            let mut incoming_extra_names = Vec::with_capacity(prog.extra_templates.len());
            for asset in &prog.extra_templates {
                incoming_extra_names.push(asset.local_filename()?);
            }

            let rule_or_tracked_conflict = match tracked {
                Some(entry) => {
                    entry.repo != repo.name || is_entry_locally_modified(&self.paths, entry)
                }
                None => fs::symlink_metadata(&local_rule_path).is_ok(),
            };
            let has_local_conflict = rule_or_tracked_conflict
                || has_untracked_template_conflict(
                    &self.paths.templates_dir,
                    tracked,
                    primary_tmpl_name.as_deref(),
                    incoming_extra_names,
                )?;

            if has_local_conflict && !force {
                return Err(TermonetError::Registry(crate::i18n::render_tpl(
                    crate::i18n::current().err.registry.local_conflict,
                    &[("{id}", &prog.id)],
                )));
            }

            let rule_rel = sanitize_relative_repo_path(&prog.rule)?;
            let rule_url_idx = fetch_urls.len();
            fetch_urls.push(join_repo_url(&repo.url, rule_rel));

            let tmpl_url_idx = if has_primary_manifest {
                let tmpl_rel = sanitize_relative_repo_path(&prog.template)?;
                let idx = fetch_urls.len();
                fetch_urls.push(join_repo_url(&repo.url, tmpl_rel));
                Some(idx)
            } else {
                None
            };

            let mut seen_local_names = HashSet::new();
            if let Some(ref primary_name) = primary_tmpl_name {
                seen_local_names.insert(primary_name.clone());
            }
            let mut extras = Vec::with_capacity(prog.extra_templates.len());
            for asset in &prog.extra_templates {
                let asset_rel = sanitize_relative_repo_path(&asset.path)?;
                let local_filename = asset.local_filename()?.to_string();
                if !seen_local_names.insert(local_filename.clone()) {
                    return Err(TermonetError::Registry(crate::i18n::render_tpl(
                        crate::i18n::current().err.registry.duplicate_local_template,
                        &[("{file}", &local_filename), ("{id}", &prog.id)],
                    )));
                }
                let url_idx = fetch_urls.len();
                fetch_urls.push(join_repo_url(&repo.url, asset_rel));
                extras.push(ExtraFetchPlan {
                    local_filename,
                    version: asset.version,
                    sha256: asset.sha256.clone(),
                    url_idx,
                });
            }

            plans.push(PackageFetchPlan {
                repo,
                prog,
                has_local_conflict,
                primary_tmpl_name,
                rule_url_idx,
                tmpl_url_idx,
                extras,
            });
        }

        // Phase 2: fetch all planned assets with bounded concurrency.
        let mut fetched_texts: Vec<Option<Result<String>>> = if fetch_urls.len() <= 1 {
            fetch_urls
                .iter()
                .map(|url| Some(self.transport.fetch_text(url, MAX_ASSET_BYTES)))
                .collect()
        } else {
            enum FetchSlot<'scope> {
                Spawned(std::thread::ScopedJoinHandle<'scope, Result<String>>),
                Inline(Result<String>),
            }

            let mut results = Vec::with_capacity(fetch_urls.len());
            for chunk in fetch_urls.chunks(super::MAX_CONCURRENT_HTTP_FETCHES) {
                let chunk_results: Vec<Option<Result<String>>> = std::thread::scope(|s| {
                    let slots: Vec<FetchSlot<'_>> = chunk
                        .iter()
                        .map(|url| {
                            let transport = &self.transport;
                            match std::thread::Builder::new()
                                .name("termonet-asset-fetch".into())
                                .spawn_scoped(s, move || transport.fetch_text(url, MAX_ASSET_BYTES))
                            {
                                Ok(handle) => FetchSlot::Spawned(handle),
                                // Fall back to inline fetch under thread exhaustion (`EAGAIN`).
                                Err(_) => {
                                    FetchSlot::Inline(transport.fetch_text(url, MAX_ASSET_BYTES))
                                }
                            }
                        })
                        .collect();
                    slots
                        .into_iter()
                        .map(|slot| {
                            let res = match slot {
                                FetchSlot::Spawned(h) => h.join().unwrap_or_else(|_| {
                                    Err(TermonetError::Registry(
                                        crate::i18n::current()
                                            .err
                                            .registry
                                            .asset_worker_panicked
                                            .to_string(),
                                    ))
                                }),
                                FetchSlot::Inline(r) => r,
                            };
                            Some(res)
                        })
                        .collect()
                });
                results.extend(chunk_results);
            }
            results
        };

        let mut prepared = Vec::with_capacity(plans.len());

        // Phase 3: verify SHA-256 digests, template syntax, safety policy, and hooks in order.
        for plan in plans {
            let re = &crate::i18n::current().err.registry;
            let repo = plan.repo;
            let prog = plan.prog;
            let rule_url = &fetch_urls[plan.rule_url_idx];
            let raw_rule = fetched_texts[plan.rule_url_idx].take().unwrap_or_else(|| {
                Err(TermonetError::Registry(crate::i18n::render_tpl(
                    re.missing_fetched_asset,
                    &[("{kind}", "rule")],
                )))
            })?;

            let actual_rule_sha = sha256_hex(raw_rule.as_bytes());
            if !actual_rule_sha.eq_ignore_ascii_case(&prog.rule_sha256) {
                return Err(TermonetError::Registry(crate::i18n::render_tpl(
                    re.sha256_mismatch,
                    &[
                        ("{url}", rule_url),
                        ("{expected}", &prog.rule_sha256),
                        ("{actual}", &actual_rule_sha),
                    ],
                )));
            }

            let template_bytes = if let Some(tmpl_idx) = plan.tmpl_url_idx {
                let tmpl_url = &fetch_urls[tmpl_idx];
                let raw_tmpl = fetched_texts[tmpl_idx].take().unwrap_or_else(|| {
                    Err(TermonetError::Registry(crate::i18n::render_tpl(
                        re.missing_fetched_asset,
                        &[("{kind}", "template")],
                    )))
                })?;
                let actual_tmpl_sha = sha256_hex(raw_tmpl.as_bytes());
                if !actual_tmpl_sha.eq_ignore_ascii_case(&prog.template_sha256) {
                    return Err(TermonetError::Registry(crate::i18n::render_tpl(
                        re.sha256_mismatch,
                        &[
                            ("{url}", tmpl_url),
                            ("{expected}", &prog.template_sha256),
                            ("{actual}", &actual_tmpl_sha),
                        ],
                    )));
                }
                engine.validate_syntax(&raw_tmpl)?;
                Some(raw_tmpl.into_bytes())
            } else {
                None
            };

            let mut available_templates = HashSet::new();
            if let Some(ref primary_name) = plan.primary_tmpl_name {
                available_templates.insert(primary_name.clone());
            }
            let mut extra_templates = Vec::with_capacity(plan.extras.len());
            for extra in plan.extras {
                let asset_url = &fetch_urls[extra.url_idx];
                let raw_asset = fetched_texts[extra.url_idx].take().unwrap_or_else(|| {
                    Err(TermonetError::Registry(crate::i18n::render_tpl(
                        re.missing_fetched_asset,
                        &[("{kind}", "extra template")],
                    )))
                })?;
                let actual_sha = sha256_hex(raw_asset.as_bytes());
                if !actual_sha.eq_ignore_ascii_case(&extra.sha256) {
                    return Err(TermonetError::Registry(crate::i18n::render_tpl(
                        re.sha256_mismatch,
                        &[
                            ("{url}", asset_url),
                            ("{expected}", &extra.sha256),
                            ("{actual}", &actual_sha),
                        ],
                    )));
                }
                engine.validate_syntax(&raw_asset)?;
                available_templates.insert(extra.local_filename.clone());
                extra_templates.push(PreparedTemplateFile {
                    local_filename: extra.local_filename,
                    version: extra.version,
                    sha256: actual_sha,
                    bytes: raw_asset.into_bytes(),
                });
            }

            let mut parsed_rule = ProgramRule::from_toml(&raw_rule)?;
            parsed_rule.id = prog.id.clone();

            if parsed_rule.has_primary_target() && plan.primary_tmpl_name.is_none() {
                return Err(TermonetError::Registry(crate::i18n::render_tpl(
                    re.primary_target_without_manifest_tpl,
                    &[("{id}", &prog.id)],
                )));
            }

            for ext_tpl in parsed_rule.referenced_extra_template_names() {
                sanitize_single_filename(ext_tpl)?;
                if !available_templates.contains(ext_tpl) {
                    return Err(TermonetError::Registry(crate::i18n::render_tpl(
                        re.undeclared_template,
                        &[("{id}", &prog.id), ("{tpl}", ext_tpl)],
                    )));
                }
            }

            for file in &parsed_rule.files {
                if let Some(ref content) = file.content {
                    engine.validate_syntax(content)?;
                }
                let resolved_file_out = AppPaths::expand_tilde(&file.output_path.to_string_lossy());
                safety_ctx.check_target_path(&resolved_file_out)?;
                if let Some(ref target_cfg) = file.target_config {
                    let resolved_cfg = AppPaths::expand_tilde(&target_cfg.to_string_lossy());
                    safety_ctx.check_target_path(&resolved_cfg)?;
                }
            }

            for patch in &parsed_rule.patches {
                if let Some(ref content) = patch.content {
                    engine.validate_syntax(content)?;
                }
                for (key, val) in &patch.set {
                    engine.validate_syntax(key)?;
                    validate_toml_value_jinja(val, engine)?;
                }
                let resolved_patch = AppPaths::expand_tilde(&patch.path.to_string_lossy());
                safety_ctx.check_target_path(&resolved_patch)?;
            }

            if parsed_rule.has_primary_target() {
                let resolved_out = parsed_rule.resolve_output_path();
                safety_ctx.check_target_path(&resolved_out)?;
                if let Some(target_cfg) = parsed_rule.resolve_target_config() {
                    safety_ctx.check_target_path(&target_cfg)?;
                }
            }

            let reload_trust = match parsed_rule.effective_reload_cmd() {
                Some(cmd) => {
                    let trust = classify_reload_cmd(cmd);
                    if trust == HookTrustLevel::Red {
                        return Err(TermonetError::Registry(crate::i18n::render_tpl(
                            re.blocked_reload_cmd,
                            &[("{id}", &prog.id), ("{cmd}", cmd)],
                        )));
                    }
                    trust
                }
                None => HookTrustLevel::Green,
            };

            let expected_primary_in_rule = parsed_rule
                .has_primary_target()
                .then_some(plan.primary_tmpl_name.as_deref())
                .flatten();
            let normalized_rule_bytes =
                normalize_rule_template_field(&raw_rule, expected_primary_in_rule)?;
            if let Some(primary_name) = expected_primary_in_rule {
                parsed_rule.template = primary_name.to_string();
            }

            let output_path = parsed_rule
                .has_primary_target()
                .then(|| parsed_rule.output_path.to_string_lossy().to_string());
            let target_config = if parsed_rule.has_primary_target() {
                parsed_rule
                    .target_config
                    .as_ref()
                    .map(|p| p.to_string_lossy().to_string())
            } else {
                None
            };
            let extra_files = parsed_rule
                .files
                .iter()
                .map(|f| PreviewFileTarget {
                    output_path: f.output_path.to_string_lossy().to_string(),
                    target_config: f
                        .target_config
                        .as_ref()
                        .map(|p| p.to_string_lossy().to_string()),
                    write_mode: f.write_mode,
                    when: f.when,
                })
                .collect();
            let patches = parsed_rule
                .patches
                .iter()
                .map(|p| PreviewPatchTarget {
                    path: p.path.to_string_lossy().to_string(),
                    format: p.format,
                    create_if_missing: p.create_if_missing,
                    when: p.when,
                })
                .collect();

            prepared.push(PreparedInstall {
                preview: InstallPreview {
                    id: prog.id.clone(),
                    repo: repo.name.clone(),
                    name: parsed_rule.name.clone(),
                    output_path,
                    target_config,
                    extra_files,
                    patches,
                    reload_cmd: parsed_rule.reload_cmd.clone(),
                    reload_trust,
                    has_local_conflict: plan.has_local_conflict,
                    rule_version: prog.rule_version,
                    template_version: prog.template_version,
                },
                rule_bytes: normalized_rule_bytes,
                template_bytes,
                extra_templates,
                parsed_rule,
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

        let _lock = acquire_lock_file(&self.installed_lock_path())?;
        let mut manifest = self.load_installed_manifest()?;
        manifest
            .installed
            .retain(|e| entry_files_present(&self.paths, e));

        if !force {
            for item in prepared {
                let id = &item.preview.id;
                validate_program_id(id)?;
                let local_rule_path = self.paths.rules_dir.join(format!("{id}.toml"));
                let existing = manifest.installed.iter().find(|e| e.id == *id);
                let rule_or_tracked_conflict = match existing {
                    Some(entry) => {
                        entry.repo != item.preview.repo
                            || is_entry_locally_modified(&self.paths, entry)
                    }
                    None => fs::symlink_metadata(&local_rule_path).is_ok(),
                };
                let primary_name = item.template_bytes.as_ref().map(|_| format!("{id}.tmpl"));
                let conflict = rule_or_tracked_conflict
                    || has_untracked_template_conflict(
                        &self.paths.templates_dir,
                        existing,
                        primary_name.as_deref(),
                        item.extra_templates
                            .iter()
                            .map(|e| e.local_filename.as_str()),
                    )?;
                if conflict {
                    return Err(TermonetError::Registry(crate::i18n::render_tpl(
                        crate::i18n::current().err.registry.local_conflict,
                        &[("{id}", id)],
                    )));
                }
            }
        }

        let refs: Vec<&PreparedInstall> = prepared.iter().collect();
        self.commit_locked(&mut manifest, &refs, force, create_backups)
    }

    /// Revalidates installed state under `installed.toml.lock` and commits only still-eligible updates.
    /// Never resurrects packages removed concurrently during fetch, and re-checks local modifications
    /// and reload hooks when `force` is false.
    pub(super) fn commit_updates(
        &self,
        prepared: &[PreparedInstall],
        force: bool,
        create_backups: bool,
    ) -> Result<UpdateCommitOutcome> {
        if prepared.is_empty() {
            return Ok(UpdateCommitOutcome {
                updated: Vec::new(),
                skipped_modified: Vec::new(),
                skipped_hook_changed: Vec::new(),
            });
        }

        let _lock = acquire_lock_file(&self.installed_lock_path())?;
        let mut manifest = self.load_installed_manifest()?;
        manifest
            .installed
            .retain(|e| entry_files_present(&self.paths, e));

        let mut eligible: Vec<&PreparedInstall> = Vec::with_capacity(prepared.len());
        let mut skipped_modified = Vec::new();
        let mut skipped_hook_changed = Vec::new();

        for item in prepared {
            let id = &item.preview.id;
            validate_program_id(id)?;
            let Some(existing) = manifest.installed.iter().find(|e| e.id == *id) else {
                // Skip packages removed concurrently while updates were downloading.
                continue;
            };
            if !force {
                let primary_name = item.template_bytes.as_ref().map(|_| format!("{id}.tmpl"));
                let modified_or_conflict = existing.repo != item.preview.repo
                    || is_entry_locally_modified(&self.paths, existing)
                    || has_untracked_template_conflict(
                        &self.paths.templates_dir,
                        Some(existing),
                        primary_name.as_deref(),
                        item.extra_templates
                            .iter()
                            .map(|e| e.local_filename.as_str()),
                    )?;
                if modified_or_conflict {
                    skipped_modified.push(id.clone());
                    continue;
                }

                let current_rule_cmd =
                    sanitize_single_filename(&existing.rule_file)
                        .ok()
                        .and_then(|name| {
                            fs::read_to_string(self.paths.rules_dir.join(name))
                                .ok()
                                .and_then(|raw| ProgramRule::from_toml(&raw).ok())
                                .and_then(|r| r.effective_reload_cmd().map(str::to_string))
                        });
                if current_rule_cmd.as_deref() != item.parsed_rule.effective_reload_cmd() {
                    skipped_hook_changed.push(id.clone());
                    continue;
                }
            }
            eligible.push(item);
        }

        if eligible.is_empty() {
            return Ok(UpdateCommitOutcome {
                updated: Vec::new(),
                skipped_modified,
                skipped_hook_changed,
            });
        }

        let updated = self.commit_locked(&mut manifest, &eligible, force, create_backups)?;
        Ok(UpdateCommitOutcome {
            updated,
            skipped_modified,
            skipped_hook_changed,
        })
    }

    fn commit_locked(
        &self,
        manifest: &mut InstalledManifest,
        prepared: &[&PreparedInstall],
        force: bool,
        create_backups: bool,
    ) -> Result<Vec<String>> {
        struct RollbackFile {
            path: PathBuf,
            prev_bytes: Option<Vec<u8>>,
        }

        // Enforce exclusive cross-package ownership of every template filename under templates/.
        let batch_ids: HashSet<&str> = prepared.iter().map(|i| i.preview.id.as_str()).collect();
        let mut template_owners: HashMap<String, String> = HashMap::new();
        for entry in &manifest.installed {
            if batch_ids.contains(entry.id.as_str()) {
                continue;
            }
            if !entry.template_file.is_empty() {
                template_owners.insert(entry.template_file.clone(), entry.id.clone());
            }
            for asset in &entry.extra_templates {
                template_owners.insert(asset.file.clone(), entry.id.clone());
            }
        }

        let mut batch_claimed = HashSet::new();
        for item in prepared {
            let id = &item.preview.id;
            validate_program_id(id)?;
            let mut claimed: Vec<String> = Vec::with_capacity(1 + item.extra_templates.len());
            if item.template_bytes.is_some() {
                claimed.push(format!("{id}.tmpl"));
            }
            for extra in &item.extra_templates {
                sanitize_single_filename(&extra.local_filename)?;
                if claimed.contains(&extra.local_filename) {
                    return Err(TermonetError::Registry(crate::i18n::render_tpl(
                        crate::i18n::current().err.registry.duplicate_local_template,
                        &[("{file}", &extra.local_filename), ("{id}", id)],
                    )));
                }
                claimed.push(extra.local_filename.clone());
            }
            for filename in claimed {
                if let Some(owner) = template_owners.get(&filename) {
                    return Err(TermonetError::Registry(crate::i18n::render_tpl(
                        crate::i18n::current()
                            .err
                            .registry
                            .template_filename_collision,
                        &[("{file}", &filename), ("{id}", id), ("{owner}", owner)],
                    )));
                }
                template_owners.insert(filename.clone(), id.clone());
                batch_claimed.insert(filename);
            }
        }

        let prev_manifest_bytes = read_bytes_if_exists(&self.paths.installed_file)?;
        let mut rollback_stack: Vec<RollbackFile> = Vec::with_capacity(prepared.len() * 3);
        let mut installed_ids = Vec::with_capacity(prepared.len());

        let rollback_all = |stack: &[RollbackFile], prev_manifest: Option<&[u8]>| {
            for entry in stack.iter().rev() {
                let _ = restore_or_remove_file(&entry.path, entry.prev_bytes.as_deref());
            }
            let _ = restore_or_remove_file(&self.paths.installed_file, prev_manifest);
        };

        let write_tracked =
            |path: PathBuf, bytes: &[u8], stack: &mut Vec<RollbackFile>| -> Result<()> {
                let prev_bytes = read_bytes_if_exists(&path)?;
                if force
                    && create_backups
                    && fs::symlink_metadata(&path).is_ok()
                    && let Err(err) = create_safety_backup(&path)
                {
                    return Err(err);
                }
                write_bytes_atomic(&path, bytes)?;
                stack.push(RollbackFile { path, prev_bytes });
                Ok(())
            };

        for item in prepared {
            let id = &item.preview.id;
            let rule_file = format!("{id}.toml");
            let rule_path = self.paths.rules_dir.join(&rule_file);

            if let Err(err) = write_tracked(rule_path, &item.rule_bytes, &mut rollback_stack) {
                rollback_all(&rollback_stack, prev_manifest_bytes.as_deref());
                return Err(err);
            }

            let mut new_template_names = HashSet::new();
            let template_file = if let Some(ref tmpl_bytes) = item.template_bytes {
                let tmpl_name = format!("{id}.tmpl");
                let tmpl_path = self.paths.templates_dir.join(&tmpl_name);
                if let Err(err) = write_tracked(tmpl_path, tmpl_bytes, &mut rollback_stack) {
                    rollback_all(&rollback_stack, prev_manifest_bytes.as_deref());
                    return Err(err);
                }
                new_template_names.insert(tmpl_name.clone());
                tmpl_name
            } else {
                String::new()
            };

            let mut installed_extras = Vec::with_capacity(item.extra_templates.len());
            for extra in &item.extra_templates {
                let extra_path = self.paths.templates_dir.join(&extra.local_filename);
                if let Err(err) = write_tracked(extra_path, &extra.bytes, &mut rollback_stack) {
                    rollback_all(&rollback_stack, prev_manifest_bytes.as_deref());
                    return Err(err);
                }
                new_template_names.insert(extra.local_filename.clone());
                installed_extras.push(InstalledTemplateAsset {
                    file: extra.local_filename.clone(),
                    version: extra.version,
                    sha256: sha256_hex(&extra.bytes),
                });
            }

            // Delete any obsolete templates from an older installation of this package
            // unless another package in the same batch now claims that filename.
            if let Some(existing) = manifest.installed.iter().find(|e| e.id == *id) {
                let mut old_names = Vec::new();
                if !existing.template_file.is_empty() {
                    old_names.push(existing.template_file.as_str());
                }
                for old_extra in &existing.extra_templates {
                    old_names.push(old_extra.file.as_str());
                }

                for old_name in old_names {
                    if new_template_names.contains(old_name) || batch_claimed.contains(old_name) {
                        continue;
                    }
                    if sanitize_single_filename(old_name).is_err() {
                        continue;
                    }
                    let old_path = self.paths.templates_dir.join(old_name);
                    let prev_bytes = match read_bytes_if_exists(&old_path) {
                        Ok(b) => b,
                        Err(err) => {
                            rollback_all(&rollback_stack, prev_manifest_bytes.as_deref());
                            return Err(err);
                        }
                    };
                    if let Err(err) = remove_file_if_exists(&old_path) {
                        rollback_all(&rollback_stack, prev_manifest_bytes.as_deref());
                        return Err(err);
                    }
                    rollback_stack.push(RollbackFile {
                        path: old_path,
                        prev_bytes,
                    });
                }
            }

            let new_entry = InstalledEntry {
                id: id.clone(),
                repo: item.preview.repo.clone(),
                rule_file,
                template_file: template_file.clone(),
                rule_version: item.preview.rule_version,
                template_version: if template_file.is_empty() {
                    0
                } else {
                    item.preview.template_version
                },
                rule_sha256: sha256_hex(&item.rule_bytes),
                template_sha256: item
                    .template_bytes
                    .as_deref()
                    .map(sha256_hex)
                    .unwrap_or_default(),
                extra_templates: installed_extras,
            };

            if let Some(existing) = manifest.installed.iter_mut().find(|e| e.id == *id) {
                *existing = new_entry;
            } else {
                manifest.installed.push(new_entry);
            }
            installed_ids.push(id.clone());
        }

        if let Err(err) = self.save_installed_manifest(manifest) {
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
