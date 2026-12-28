//! Repository configuration loading, manifest caching, and installed state persistence.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::ErrorKind;
use std::path::PathBuf;

use crate::config::AppStateCache;
use crate::error::{Result, TermonetError};
use crate::template::safe_write;

use super::storage::{acquire_lock_file, current_epoch_secs, entry_files_present, join_repo_url};
use super::{
    InstalledManifest, MAX_MANIFEST_BYTES, OFFICIAL_REPO_NAME, OFFICIAL_REPO_URL, RegistryManifest,
    RegistryService, RegistryTransport, RepoConfig, is_valid_sha256_hex,
    sanitize_relative_repo_path, sanitize_single_filename, validate_program_id,
};

impl<T: RegistryTransport> RegistryService<T> {
    /// Writes `official.toml` in `repos_dir` once if it does not already exist.
    pub fn ensure_default_repo_config(&self) -> Result<()> {
        let official_path = self.paths.repos_dir.join("official.toml");
        if official_path.exists() {
            return Ok(());
        }

        if let Err(err) = fs::create_dir_all(&self.paths.repos_dir) {
            if matches!(
                err.kind(),
                ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem
            ) {
                return Ok(());
            }
            return Err(err.into());
        }

        let default_toml = format!(
            "# Termonet Official Apps Registry\nname = \"{OFFICIAL_REPO_NAME}\"\nurl = \"{OFFICIAL_REPO_URL}\"\npriority = 0\nenabled = true\n"
        );
        if let Err(err) = safe_write(&official_path, &default_toml, false) {
            if let TermonetError::Io(ref io_err) = err
                && matches!(
                    io_err.kind(),
                    ErrorKind::PermissionDenied | ErrorKind::ReadOnlyFilesystem
                )
            {
                return Ok(());
            }
            return Err(err);
        }
        Ok(())
    }

    /// Loads repository source configs from `repos_dir`, sorting by descending priority.
    pub fn load_repos(&self) -> Result<(Vec<RepoConfig>, Vec<String>)> {
        let mut repos = Vec::new();
        let mut warnings = Vec::new();

        if !self.paths.repos_dir.is_dir() {
            return Ok((repos, warnings));
        }

        let mut files: Vec<PathBuf> = fs::read_dir(&self.paths.repos_dir)?
            .filter_map(std::result::Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|ext| ext == "toml"))
            .collect();
        files.sort();

        let mut seen_names = HashSet::new();
        for file in files {
            let re = &crate::i18n::current().err.registry;
            let file_str = file.display().to_string();
            let content = match fs::read_to_string(&file) {
                Ok(c) => c,
                Err(err) => {
                    warnings.push(crate::i18n::render_tpl(
                        re.warn_repo_read,
                        &[("{path}", &file_str), ("{err}", &err.to_string())],
                    ));
                    continue;
                }
            };
            let mut repo: RepoConfig = match toml::from_str(&content) {
                Ok(r) => r,
                Err(err) => {
                    warnings.push(crate::i18n::render_tpl(
                        re.warn_repo_parse,
                        &[("{path}", &file_str), ("{err}", &err.to_string())],
                    ));
                    continue;
                }
            };

            repo.name = repo.name.trim().to_string();
            repo.url = repo.url.trim().trim_end_matches('/').to_string();

            if let Err(err) = validate_program_id(&repo.name) {
                warnings.push(crate::i18n::render_tpl(
                    re.warn_repo_invalid_name,
                    &[
                        ("{path}", &file_str),
                        ("{err}", &err.display_current().to_string()),
                    ],
                ));
                continue;
            }
            if repo.url.is_empty() {
                warnings.push(crate::i18n::render_tpl(
                    re.warn_repo_empty_url,
                    &[("{path}", &file_str)],
                ));
                continue;
            }
            if !seen_names.insert(repo.name.clone()) {
                warnings.push(crate::i18n::render_tpl(
                    re.warn_repo_duplicate_name,
                    &[("{name}", &repo.name), ("{path}", &file_str)],
                ));
                continue;
            }

            repos.push(repo);
        }

        repos.sort_by(|a, b| {
            b.priority
                .cmp(&a.priority)
                .then_with(|| a.name.cmp(&b.name))
        });
        Ok((repos, warnings))
    }

    pub(super) fn load_installed_manifest(&self) -> Result<InstalledManifest> {
        let content = match fs::read_to_string(&self.paths.installed_file) {
            Ok(c) => c,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(InstalledManifest::default()),
            Err(e) => {
                return Err(TermonetError::Config(crate::i18n::render_tpl(
                    crate::i18n::current().err.core.config_read_failed,
                    &[
                        ("{path}", &self.paths.installed_file.display().to_string()),
                        ("{err}", &e.to_string()),
                    ],
                )));
            }
        };
        let manifest: InstalledManifest = toml::from_str(&content).map_err(|e| {
            TermonetError::Config(crate::i18n::render_tpl(
                crate::i18n::current().err.core.config_parse_failed,
                &[
                    ("{path}", &self.paths.installed_file.display().to_string()),
                    ("{err}", &e.to_string()),
                ],
            ))
        })?;
        for entry in &manifest.installed {
            validate_program_id(&entry.id)?;
            sanitize_single_filename(&entry.rule_file)?;
            if !entry.template_file.is_empty() {
                sanitize_single_filename(&entry.template_file)?;
            }
            for asset in &entry.extra_templates {
                sanitize_single_filename(&asset.file)?;
            }
        }
        Ok(manifest)
    }

    /// Loads `installed.toml` and automatically prunes ghost entries whose local files were deleted.
    pub(super) fn load_reconciled_installed_manifest(&self) -> Result<InstalledManifest> {
        let manifest = self.load_installed_manifest()?;
        if manifest
            .installed
            .iter()
            .all(|e| entry_files_present(&self.paths, e))
        {
            return Ok(manifest);
        }

        let _lock = acquire_lock_file(&self.installed_lock_path())?;
        let mut locked = self.load_installed_manifest()?;
        let before = locked.installed.len();
        locked
            .installed
            .retain(|e| entry_files_present(&self.paths, e));
        if locked.installed.len() != before {
            self.save_installed_manifest(&locked)?;
        }
        Ok(locked)
    }

    /// Returns the set of currently installed, reconciled registry program IDs.
    pub(crate) fn installed_program_ids(&self) -> Result<std::collections::HashSet<String>> {
        let manifest = self.load_reconciled_installed_manifest()?;
        Ok(manifest.installed.into_iter().map(|e| e.id).collect())
    }

    pub(super) fn installed_lock_path(&self) -> PathBuf {
        self.paths.installed_file.with_extension("toml.lock")
    }

    pub(super) fn save_installed_manifest(&self, manifest: &InstalledManifest) -> Result<()> {
        let mut sorted = manifest.clone();
        sorted.schema_version = 1;
        sorted.installed.sort_by(|a, b| a.id.cmp(&b.id));
        let serialized = toml::to_string_pretty(&sorted)?;
        safe_write(&self.paths.installed_file, &serialized, false)
    }

    fn validate_manifest(&self, manifest: &RegistryManifest, repo_name: &str) -> Result<()> {
        let re = &crate::i18n::current().err.registry;
        if !matches!(manifest.schema_version, 1 | 2) {
            return Err(TermonetError::Registry(crate::i18n::render_tpl(
                re.unsupported_schema_version,
                &[
                    ("{ver}", &manifest.schema_version.to_string()),
                    ("{repo}", repo_name),
                ],
            )));
        }
        let mut seen_ids = HashSet::new();
        for prog in &manifest.programs {
            validate_program_id(&prog.id)?;
            if !seen_ids.insert(prog.id.as_str()) {
                return Err(TermonetError::Registry(crate::i18n::render_tpl(
                    re.duplicate_program_id,
                    &[("{id}", &prog.id), ("{repo}", repo_name)],
                )));
            }
            sanitize_relative_repo_path(&prog.rule)?;
            if !is_valid_sha256_hex(&prog.rule_sha256) {
                return Err(TermonetError::Registry(crate::i18n::render_tpl(
                    re.invalid_sha256_rule,
                    &[("{id}", &prog.id), ("{repo}", repo_name)],
                )));
            }

            let has_tmpl = !prog.template.is_empty();
            let has_tmpl_sha = !prog.template_sha256.is_empty();
            if manifest.schema_version == 1 {
                if !has_tmpl || !has_tmpl_sha {
                    return Err(TermonetError::Registry(crate::i18n::render_tpl(
                        re.schema_v1_missing_template,
                        &[("{id}", &prog.id), ("{repo}", repo_name)],
                    )));
                }
            } else if has_tmpl != has_tmpl_sha {
                return Err(TermonetError::Registry(crate::i18n::render_tpl(
                    re.manifest_template_pair,
                    &[("{id}", &prog.id), ("{repo}", repo_name)],
                )));
            }

            let mut local_filenames = HashSet::new();
            if has_tmpl {
                sanitize_relative_repo_path(&prog.template)?;
                if !is_valid_sha256_hex(&prog.template_sha256) {
                    return Err(TermonetError::Registry(crate::i18n::render_tpl(
                        re.invalid_sha256_template,
                        &[("{id}", &prog.id), ("{repo}", repo_name)],
                    )));
                }
                local_filenames.insert(format!("{}.tmpl", prog.id));
            }

            for asset in &prog.extra_templates {
                sanitize_relative_repo_path(&asset.path)?;
                let local_name = asset.local_filename()?;
                if !is_valid_sha256_hex(&asset.sha256) {
                    return Err(TermonetError::Registry(crate::i18n::render_tpl(
                        re.invalid_sha256_extra,
                        &[
                            ("{id}", &prog.id),
                            ("{file}", local_name),
                            ("{repo}", repo_name),
                        ],
                    )));
                }
                if !local_filenames.insert(local_name.to_string()) {
                    return Err(TermonetError::Registry(crate::i18n::render_tpl(
                        re.duplicate_extra_template_in_repo,
                        &[
                            ("{file}", local_name),
                            ("{id}", &prog.id),
                            ("{repo}", repo_name),
                        ],
                    )));
                }
            }
        }
        Ok(())
    }

    fn cache_path_for_repo(&self, repo_name: &str) -> Result<PathBuf> {
        let safe_name = sanitize_single_filename(repo_name)?;
        Ok(self.paths.cache_dir.join(format!("{safe_name}.toml")))
    }

    /// Fetches `registry.toml` from all enabled repositories and saves them to cache.
    pub fn sync_indexes(&self) -> Result<Vec<String>> {
        let (repos, mut warnings) = self.load_repos()?;
        let enabled_repos: Vec<RepoConfig> = repos.into_iter().filter(|r| r.enabled).collect();
        if enabled_repos.is_empty() {
            return Err(TermonetError::Registry(
                crate::i18n::current()
                    .err
                    .registry
                    .no_enabled_repos
                    .to_string(),
            ));
        }

        let mut synced_count = 0usize;
        let mut errors = Vec::new();

        let fetched: Vec<Result<String>> = if enabled_repos.len() <= 1 {
            enabled_repos
                .iter()
                .map(|repo| {
                    let url = join_repo_url(&repo.url, "registry.toml");
                    self.transport.fetch_text(&url, MAX_MANIFEST_BYTES)
                })
                .collect()
        } else {
            enum FetchSlot<'scope> {
                Spawned(std::thread::ScopedJoinHandle<'scope, Result<String>>),
                Inline(Result<String>),
            }

            let mut results = Vec::with_capacity(enabled_repos.len());
            for chunk in enabled_repos.chunks(super::MAX_CONCURRENT_HTTP_FETCHES) {
                let chunk_results: Vec<Result<String>> = std::thread::scope(|s| {
                    let slots: Vec<FetchSlot<'_>> = chunk
                        .iter()
                        .map(|repo| {
                            let url = join_repo_url(&repo.url, "registry.toml");
                            let transport = &self.transport;
                            match std::thread::Builder::new()
                                .name("termonet-repo-sync".into())
                                .spawn_scoped(s, move || {
                                    transport.fetch_text(&url, MAX_MANIFEST_BYTES)
                                }) {
                                Ok(handle) => FetchSlot::Spawned(handle),
                                // Fall back to inline fetch under thread exhaustion (`EAGAIN`).
                                Err(_) => {
                                    let fallback_url = join_repo_url(&repo.url, "registry.toml");
                                    FetchSlot::Inline(
                                        transport.fetch_text(&fallback_url, MAX_MANIFEST_BYTES),
                                    )
                                }
                            }
                        })
                        .collect();
                    slots
                        .into_iter()
                        .map(|slot| match slot {
                            FetchSlot::Spawned(h) => h.join().unwrap_or_else(|_| {
                                Err(TermonetError::Registry(
                                    crate::i18n::current()
                                        .err
                                        .registry
                                        .sync_worker_panicked
                                        .to_string(),
                                ))
                            }),
                            FetchSlot::Inline(r) => r,
                        })
                        .collect()
                });
                results.extend(chunk_results);
            }
            results
        };

        for (repo, fetch_res) in enabled_repos.iter().zip(fetched) {
            match fetch_res {
                Ok(raw) => match toml::from_str::<RegistryManifest>(&raw) {
                    Ok(manifest) => match self.validate_manifest(&manifest, &repo.name) {
                        Ok(()) => {
                            let cache_path = self.cache_path_for_repo(&repo.name)?;
                            safe_write(&cache_path, &raw, false)?;
                            synced_count += 1;
                        }
                        Err(err) => errors.push(err.display_current().to_string()),
                    },
                    Err(err) => errors.push(crate::i18n::render_tpl(
                        crate::i18n::current().err.registry.invalid_registry_toml,
                        &[("{repo}", &repo.name), ("{err}", &err.to_string())],
                    )),
                },
                Err(err) => errors.push(crate::i18n::render_tpl(
                    crate::i18n::current().err.registry.sync_repo_failed,
                    &[
                        ("{repo}", &repo.name),
                        ("{err}", &err.display_current().to_string()),
                    ],
                )),
            }
        }

        if synced_count == 0 {
            return Err(TermonetError::Registry(errors.join("; ")));
        }

        warnings.extend(errors);

        let _state_lock = AppStateCache::lock_for_path(&self.paths.state_file)?;
        let (mut state, warn) = AppStateCache::load_with_warning_from_path(&self.paths.state_file)?;
        if let Some(w) = warn {
            warnings.push(w);
        }
        state.last_registry_sync_at = Some(current_epoch_secs());
        state.save_to_path(&self.paths.state_file)?;

        Ok(warnings)
    }

    /// Syncs indexes if any enabled repository is still missing a cached manifest.
    pub fn sync_indexes_if_empty(&self) -> Result<Vec<String>> {
        let (repos, _) = self.load_repos()?;
        self.sync_indexes_if_empty_for(&repos)
    }

    pub(super) fn sync_indexes_if_empty_for(&self, repos: &[RepoConfig]) -> Result<Vec<String>> {
        let enabled: Vec<&RepoConfig> = repos.iter().filter(|r| r.enabled).collect();
        let all_cached = !enabled.is_empty()
            && enabled
                .iter()
                .all(|r| self.cache_path_for_repo(&r.name).is_ok_and(|p| p.is_file()));
        if all_cached {
            Ok(Vec::new())
        } else {
            self.sync_indexes()
        }
    }

    pub(super) fn load_cached_manifests(
        &self,
        repos: &[RepoConfig],
    ) -> (HashMap<String, RegistryManifest>, Vec<String>) {
        let mut map = HashMap::new();
        let mut warnings = Vec::new();
        for repo in repos.iter().filter(|r| r.enabled) {
            let cache_path = match self.cache_path_for_repo(&repo.name) {
                Ok(p) => p,
                Err(err) => {
                    warnings.push(err.display_current().to_string());
                    continue;
                }
            };
            if !cache_path.is_file() {
                continue;
            }
            match fs::read_to_string(&cache_path)
                .map_err(TermonetError::from)
                .and_then(|s| toml::from_str::<RegistryManifest>(&s).map_err(TermonetError::from))
                .and_then(|m| {
                    self.validate_manifest(&m, &repo.name)?;
                    Ok(m)
                }) {
                Ok(manifest) => {
                    map.insert(repo.name.clone(), manifest);
                }
                Err(err) => {
                    warnings.push(crate::i18n::render_tpl(
                        crate::i18n::current().err.registry.warn_corrupted_cache,
                        &[
                            ("{repo}", &repo.name),
                            ("{err}", &err.display_current().to_string()),
                        ],
                    ));
                }
            }
        }
        (map, warnings)
    }
}
