//! External application template registry management.

#[cfg(feature = "registry")]
pub mod client;
#[cfg(feature = "registry")]
mod ops;
#[cfg(feature = "registry")]
mod storage;
#[cfg(all(test, feature = "registry"))]
mod tests;
pub mod types;

#[cfg(feature = "registry")]
pub use client::{HttpTransport, MAX_ASSET_BYTES, MAX_MANIFEST_BYTES, RegistryTransport};
pub use types::{CatalogEntry, CatalogStatus};
#[cfg(feature = "registry")]
pub use types::{
    InstallPreview, InstalledEntry, InstalledManifest, RegistryManifest, RegistryProgram,
    RepoConfig, UpdateReport, is_valid_sha256_hex, is_version_compatible,
    sanitize_relative_repo_path, sanitize_single_filename, sha256_hex, validate_program_id,
};

#[cfg(feature = "registry")]
use crate::config::{AppConfig, AppPaths, AppStateCache};
#[cfg(feature = "registry")]
use crate::error::{Result, TermonetError};
#[cfg(feature = "registry")]
use crate::template::{ProgramRule, safe_write};
#[cfg(feature = "registry")]
use std::collections::{HashMap, HashSet};
#[cfg(feature = "registry")]
use std::fs;
#[cfg(feature = "registry")]
use std::io::ErrorKind;
#[cfg(feature = "registry")]
use std::path::{Path, PathBuf};

/// Default official repository identifier.
#[cfg(feature = "registry")]
pub const OFFICIAL_REPO_NAME: &str = "official";
/// Default raw GitHub base URL for the official `termonet-apps` repository.
#[cfg(feature = "registry")]
pub const OFFICIAL_REPO_URL: &str = "https://raw.githubusercontent.com/Denxrc/termonet-apps/main";
/// Weekly auto-update interval in seconds (7 days).
#[cfg(feature = "registry")]
pub const WEEKLY_SYNC_INTERVAL_SECS: u64 = 7 * 24 * 60 * 60;

/// Known unmodified SHA-256 checksums for v1.5.2 built-in assets (used for seamless v1.5 -> v1.6 adoption).
#[cfg(feature = "registry")]
const LEGACY_V1_5_ASSETS: &[(&str, u32, &str, u32, &str)] = &[
    (
        "hyprland",
        2,
        "862aece3cef5f270ebf88f8bc2ea7fdf956ef0c9f26734787ca024f1f76e27c7",
        4,
        "a9c3eb610a041e450f5b2145d3f401ee77a6ea5ebba3edb59587d3d61efdf8f6",
    ),
    (
        "kitty",
        2,
        "01011b49f2f6c29db35a8fa80424b05ca532885d254b6c267bd1e501680d63db",
        4,
        "c618bad0d03722dd58653d23f2f52f0a90f60d2d20bf056023e282338e26ad4a",
    ),
    (
        "rofi",
        2,
        "9a1c2fc8a19e81d32374e3bdd29e5eaecbb28eacff856e17f0f1ec8a43b1441f",
        4,
        "c68e586b3fb129c5dea9d5b0beb23f5a940c661b8e45392ce966d5e684b91238",
    ),
    (
        "waybar",
        2,
        "8c3a648def7246e818905d0d98156b8aa18df5e2e9db818e2a9e50ca7630952e",
        4,
        "8f8f48566e9d6f60341c9490e5a7842fc0c2f53565ac9eeea0a50479be89abcb",
    ),
];

/// Filesystem paths operated on by `RegistryService`.
#[cfg(feature = "registry")]
#[derive(Debug, Clone)]
pub struct RegistryPaths {
    pub repos_dir: PathBuf,
    pub rules_dir: PathBuf,
    pub templates_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub installed_file: PathBuf,
    pub state_file: PathBuf,
}

#[cfg(feature = "registry")]
impl RegistryPaths {
    /// Resolves canonical XDG paths for the active user.
    pub fn from_system() -> Result<Self> {
        Ok(Self {
            repos_dir: AppPaths::repos_dir()?,
            rules_dir: AppPaths::rules_dir()?,
            templates_dir: AppPaths::templates_dir()?,
            cache_dir: AppPaths::registry_cache_dir()?,
            installed_file: AppPaths::installed_file()?,
            state_file: AppPaths::state_file()?,
        })
    }
}

/// Validated in-memory program package ready to be previewed and committed to disk.
#[cfg(feature = "registry")]
#[derive(Debug, Clone)]
pub struct PreparedInstall {
    pub preview: InstallPreview,
    pub rule_bytes: Vec<u8>,
    pub template_bytes: Vec<u8>,
    pub parsed_rule: ProgramRule,
    pub upstream_rule_sha256: String,
}

/// Outcome of the weekly automatic registry update check.
#[cfg(feature = "registry")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AutoUpdateOutcome {
    SkippedDisabled,
    SkippedIntervalNotElapsed,
    SkippedNothingInstalled,
    Completed(UpdateReport),
    FailedNonFatal(String),
}

/// Trait object interface for registry operations used by the TUI and tests.
#[cfg(feature = "registry")]
pub trait RegistryOps: Send + Sync {
    fn sync_indexes(&self) -> Result<Vec<String>>;
    fn sync_indexes_if_empty(&self) -> Result<Vec<String>>;
    fn catalog(&self) -> Result<(Vec<CatalogEntry>, Vec<String>)>;
    fn prepare_install(&self, specs: &[String], force: bool) -> Result<Vec<PreparedInstall>>;
    fn commit_install(
        &self,
        prepared: &[PreparedInstall],
        force: bool,
        create_backups: bool,
    ) -> Result<Vec<String>>;
    fn update_installed(&self, force: bool, create_backups: bool) -> Result<UpdateReport>;
    fn update_specific_ids(
        &self,
        ids: &[String],
        force: bool,
        create_backups: bool,
    ) -> Result<UpdateReport>;
    fn remove_program(&self, id: &str) -> Result<()>;
    fn maybe_auto_update(&self, config: &AppConfig, now_epoch_secs: u64) -> AutoUpdateOutcome;
    fn rules_dir(&self) -> &Path;
}

#[cfg(feature = "registry")]
impl<T: RegistryTransport> RegistryOps for RegistryService<T> {
    fn sync_indexes(&self) -> Result<Vec<String>> {
        Self::sync_indexes(self)
    }

    fn sync_indexes_if_empty(&self) -> Result<Vec<String>> {
        Self::sync_indexes_if_empty(self)
    }

    fn catalog(&self) -> Result<(Vec<CatalogEntry>, Vec<String>)> {
        Self::catalog(self)
    }

    fn prepare_install(&self, specs: &[String], force: bool) -> Result<Vec<PreparedInstall>> {
        Self::prepare_install(self, specs, force)
    }

    fn commit_install(
        &self,
        prepared: &[PreparedInstall],
        force: bool,
        create_backups: bool,
    ) -> Result<Vec<String>> {
        Self::commit_install(self, prepared, force, create_backups)
    }

    fn update_installed(&self, force: bool, create_backups: bool) -> Result<UpdateReport> {
        Self::update_installed(self, force, create_backups)
    }

    fn update_specific_ids(
        &self,
        ids: &[String],
        force: bool,
        create_backups: bool,
    ) -> Result<UpdateReport> {
        Self::update_specific_ids(self, ids, force, create_backups)
    }

    fn remove_program(&self, id: &str) -> Result<()> {
        Self::remove_program(self, id)
    }

    fn maybe_auto_update(&self, config: &AppConfig, now_epoch_secs: u64) -> AutoUpdateOutcome {
        Self::maybe_auto_update(self, config, now_epoch_secs)
    }

    fn rules_dir(&self) -> &Path {
        &self.paths.rules_dir
    }
}

/// High-level service managing template repositories, local tracking, and safe installation.
#[cfg(feature = "registry")]
pub struct RegistryService<T: RegistryTransport> {
    paths: RegistryPaths,
    transport: T,
    current_version: String,
}

#[cfg(feature = "registry")]
impl RegistryService<HttpTransport> {
    /// Constructs a `RegistryService` wired to standard XDG paths and HTTPS transport.
    pub fn from_system_paths() -> Result<Self> {
        Ok(Self::with_paths_and_transport(
            RegistryPaths::from_system()?,
            HttpTransport::new(),
            env!("CARGO_PKG_VERSION").to_string(),
        ))
    }
}

#[cfg(feature = "registry")]
use storage::{
    acquire_lock_file, current_epoch_secs, entry_files_present, is_entry_locally_modified,
    join_repo_url,
};

#[cfg(feature = "registry")]
impl<T: RegistryTransport> RegistryService<T> {
    /// Constructs a `RegistryService` with explicit paths, transport, and binary semver.
    #[must_use]
    pub fn with_paths_and_transport(
        paths: RegistryPaths,
        transport: T,
        current_version: String,
    ) -> Self {
        Self {
            paths,
            transport,
            current_version,
        }
    }

    /// Returns a reference to the configured registry paths.
    #[must_use]
    pub fn paths(&self) -> &RegistryPaths {
        &self.paths
    }

    /// Writes `official.toml` in `repos_dir` once if it does not already exist.
    pub fn ensure_default_repo_config(&self) -> Result<()> {
        let official_path = self.paths.repos_dir.join("official.toml");
        if official_path.exists() {
            return Ok(());
        }

        if let Err(err) = fs::create_dir_all(&self.paths.repos_dir) {
            if err.kind() == std::io::ErrorKind::PermissionDenied || err.raw_os_error() == Some(30)
            {
                return Ok(());
            }
            return Err(err.into());
        }

        let default_toml = format!(
            "# Termonet Official Apps Registry\nname = \"{OFFICIAL_REPO_NAME}\"\nurl = \"{OFFICIAL_REPO_URL}\"\npriority = 0\nenabled = true\n"
        );
        if let Err(err) = safe_write(&official_path, &default_toml, false) {
            if let TermonetError::Io(ref io_err) = err
                && (io_err.kind() == std::io::ErrorKind::PermissionDenied
                    || io_err.raw_os_error() == Some(30))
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
            let content = match fs::read_to_string(&file) {
                Ok(c) => c,
                Err(err) => {
                    warnings.push(format!("Failed to read repo {}: {}", file.display(), err));
                    continue;
                }
            };
            let mut repo: RepoConfig = match toml::from_str(&content) {
                Ok(r) => r,
                Err(err) => {
                    warnings.push(format!("Failed to parse repo {}: {}", file.display(), err));
                    continue;
                }
            };

            repo.name = repo.name.trim().to_string();
            repo.url = repo.url.trim().trim_end_matches('/').to_string();

            if let Err(err) = validate_program_id(&repo.name) {
                warnings.push(format!("Invalid repo name in {}: {}", file.display(), err));
                continue;
            }
            if repo.url.is_empty() {
                warnings.push(format!("Empty repo url in {}", file.display()));
                continue;
            }
            if !seen_names.insert(repo.name.clone()) {
                warnings.push(format!(
                    "Duplicate repo name '{}' in {}; ignoring duplicate",
                    repo.name,
                    file.display()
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

    fn load_installed_manifest(&self) -> Result<InstalledManifest> {
        let content = match fs::read_to_string(&self.paths.installed_file) {
            Ok(c) => c,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(InstalledManifest::default()),
            Err(e) => {
                return Err(TermonetError::Config(format!(
                    "Failed to read {}: {}",
                    self.paths.installed_file.display(),
                    e
                )));
            }
        };
        let manifest: InstalledManifest = toml::from_str(&content).map_err(|e| {
            TermonetError::Config(format!(
                "Failed to parse {}: {}",
                self.paths.installed_file.display(),
                e
            ))
        })?;
        for entry in &manifest.installed {
            validate_program_id(&entry.id)?;
            sanitize_single_filename(&entry.rule_file)?;
            sanitize_single_filename(&entry.template_file)?;
        }
        Ok(manifest)
    }

    /// Loads `installed.toml` and automatically prunes ghost entries whose local files were deleted.
    fn load_reconciled_installed_manifest(&self) -> Result<InstalledManifest> {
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

    fn installed_lock_path(&self) -> PathBuf {
        self.paths.installed_file.with_extension("toml.lock")
    }

    fn state_lock_path(&self) -> PathBuf {
        self.paths.state_file.with_extension("toml.lock")
    }

    fn save_installed_manifest(&self, manifest: &InstalledManifest) -> Result<()> {
        let mut sorted = manifest.clone();
        sorted.schema_version = 1;
        sorted.installed.sort_by(|a, b| a.id.cmp(&b.id));
        let serialized = toml::to_string_pretty(&sorted)?;
        safe_write(&self.paths.installed_file, &serialized, false)
    }

    /// Adopts unmodified v1.5.2 default rules/templates into `installed.toml` once on upgrade.
    pub fn adopt_legacy_v1_5_assets(&self) -> Result<Vec<String>> {
        if self.paths.installed_file.exists() {
            return Ok(Vec::new());
        }

        let mut adopted = Vec::new();
        let mut entries = Vec::new();

        for &(id, rule_ver, rule_sha, tmpl_ver, tmpl_sha) in LEGACY_V1_5_ASSETS {
            let rule_file = format!("{id}.toml");
            let tmpl_file = format!("{id}.tmpl");
            let rule_path = self.paths.rules_dir.join(&rule_file);
            let tmpl_path = self.paths.templates_dir.join(&tmpl_file);

            if !rule_path.is_file() || !tmpl_path.is_file() {
                continue;
            }

            let Ok(rule_bytes) = fs::read(&rule_path) else {
                continue;
            };
            let Ok(tmpl_bytes) = fs::read(&tmpl_path) else {
                continue;
            };

            if sha256_hex(&rule_bytes) == rule_sha && sha256_hex(&tmpl_bytes) == tmpl_sha {
                adopted.push(id.to_string());
                entries.push(InstalledEntry {
                    id: id.to_string(),
                    repo: OFFICIAL_REPO_NAME.to_string(),
                    rule_file,
                    template_file: tmpl_file,
                    rule_version: rule_ver,
                    template_version: tmpl_ver,
                    rule_sha256: rule_sha.to_string(),
                    template_sha256: tmpl_sha.to_string(),
                    upstream_rule_sha256: None,
                });
            }
        }

        if !entries.is_empty() {
            self.save_installed_manifest(&InstalledManifest {
                schema_version: 1,
                installed: entries,
            })?;
        }

        Ok(adopted)
    }

    fn validate_manifest(&self, manifest: &RegistryManifest, repo_name: &str) -> Result<()> {
        if manifest.schema_version != 1 {
            return Err(TermonetError::Registry(format!(
                "Unsupported registry schema_version {} in repo '{}'",
                manifest.schema_version, repo_name
            )));
        }
        let mut seen_ids = HashSet::new();
        for prog in &manifest.programs {
            validate_program_id(&prog.id)?;
            if !seen_ids.insert(prog.id.as_str()) {
                return Err(TermonetError::Registry(format!(
                    "Duplicate program id '{}' in repo '{}'",
                    prog.id, repo_name
                )));
            }
            sanitize_relative_repo_path(&prog.rule)?;
            sanitize_relative_repo_path(&prog.template)?;
            if !is_valid_sha256_hex(&prog.rule_sha256)
                || !is_valid_sha256_hex(&prog.template_sha256)
            {
                return Err(TermonetError::Registry(format!(
                    "Invalid SHA-256 digest length/format for '{}' in repo '{}'",
                    prog.id, repo_name
                )));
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
                "No enabled template repositories configured".into(),
            ));
        }

        let mut synced_count = 0usize;
        let mut errors = Vec::new();

        for repo in &enabled_repos {
            let url = join_repo_url(&repo.url, "registry.toml");
            match self.transport.fetch_text(&url, MAX_MANIFEST_BYTES) {
                Ok(raw) => match toml::from_str::<RegistryManifest>(&raw) {
                    Ok(manifest) => match self.validate_manifest(&manifest, &repo.name) {
                        Ok(()) => {
                            let cache_path = self.cache_path_for_repo(&repo.name)?;
                            safe_write(&cache_path, &raw, false)?;
                            synced_count += 1;
                        }
                        Err(err) => errors.push(err.to_string()),
                    },
                    Err(err) => errors.push(format!(
                        "Invalid registry.toml from '{}': {}",
                        repo.name, err
                    )),
                },
                Err(err) => errors.push(format!("Failed to sync repo '{}': {}", repo.name, err)),
            }
        }

        if synced_count == 0 {
            return Err(TermonetError::Registry(errors.join("; ")));
        }

        warnings.extend(errors);

        let _state_lock = acquire_lock_file(&self.state_lock_path())?;
        let (mut state, warn) = AppStateCache::load_with_warning_from_path(&self.paths.state_file)?;
        if let Some(w) = warn {
            warnings.push(w);
        }
        state.last_registry_sync_at = Some(current_epoch_secs());
        state.save_to_path(&self.paths.state_file)?;

        Ok(warnings)
    }

    /// Syncs indexes only if no cached manifest exists yet for enabled repositories.
    pub fn sync_indexes_if_empty(&self) -> Result<Vec<String>> {
        let (repos, _) = self.load_repos()?;
        let has_any_cache = repos
            .iter()
            .filter(|r| r.enabled)
            .any(|r| self.cache_path_for_repo(&r.name).is_ok_and(|p| p.is_file()));
        if has_any_cache {
            Ok(Vec::new())
        } else {
            self.sync_indexes()
        }
    }

    fn load_cached_manifests(
        &self,
        repos: &[RepoConfig],
    ) -> (HashMap<String, RegistryManifest>, Vec<String>) {
        let mut map = HashMap::new();
        let mut warnings = Vec::new();
        for repo in repos.iter().filter(|r| r.enabled) {
            let cache_path = match self.cache_path_for_repo(&repo.name) {
                Ok(p) => p,
                Err(err) => {
                    warnings.push(err.to_string());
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
                    warnings.push(format!(
                        "Ignored corrupted cache for '{}': {}",
                        repo.name, err
                    ));
                }
            }
        }
        (map, warnings)
    }

    /// Merges installed state, cached remote indexes, and local custom rules into a catalog.
    pub fn catalog(&self) -> Result<(Vec<CatalogEntry>, Vec<String>)> {
        let (repos, mut warnings) = self.load_repos()?;
        let (manifests, cache_warnings) = self.load_cached_manifests(&repos);
        warnings.extend(cache_warnings);

        let installed = self.load_reconciled_installed_manifest()?;
        let installed_by_id: HashMap<&str, &InstalledEntry> = installed
            .installed
            .iter()
            .map(|e| (e.id.as_str(), e))
            .collect();

        let (local_rules, rule_warnings) =
            ProgramRule::load_all_with_warnings_from(Some(&self.paths.rules_dir))?;
        warnings.extend(rule_warnings);
        let local_by_id: HashMap<String, ProgramRule> = local_rules
            .into_iter()
            .map(|r| (r.effective_id(), r))
            .collect();

        let mut entries_by_id: HashMap<String, CatalogEntry> = HashMap::new();

        // 1. Add tracked installed entries pinned to their origin repo
        for entry in &installed.installed {
            let upstream = manifests
                .get(&entry.repo)
                .and_then(|m| m.programs.iter().find(|p| p.id == entry.id));

            let locally_modified = is_entry_locally_modified(&self.paths, entry);
            let update_available = upstream.and_then(|u| {
                let compat = is_version_compatible(&u.min_termonet_version, &self.current_version)
                    .unwrap_or(false);
                if compat
                    && (u.rule_version > entry.rule_version
                        || u.template_version > entry.template_version)
                {
                    Some((u.rule_version, u.template_version))
                } else {
                    None
                }
            });

            let local_rule = local_by_id.get(&entry.id);
            let name = local_rule
                .map(|r| r.name.clone())
                .or_else(|| upstream.map(|u| u.name.clone()))
                .unwrap_or_else(|| entry.id.clone());

            entries_by_id.insert(
                entry.id.clone(),
                CatalogEntry {
                    id: entry.id.clone(),
                    name,
                    category: upstream.map(|u| u.category.clone()).unwrap_or_default(),
                    description: upstream.map(|u| u.description.clone()).unwrap_or_default(),
                    description_ru: upstream
                        .map(|u| u.description_ru.clone())
                        .unwrap_or_default(),
                    status: CatalogStatus::Installed {
                        repo: entry.repo.clone(),
                        update_available,
                        locally_modified,
                    },
                    output_path: local_rule.map(|r| r.output_path.to_string_lossy().to_string()),
                    target_config: local_rule
                        .and_then(|r| r.target_config.as_ref())
                        .map(|p| p.to_string_lossy().to_string()),
                    reload_cmd: local_rule.and_then(|r| r.reload_cmd.clone()),
                    min_termonet_version: upstream.map(|u| u.min_termonet_version.clone()),
                },
            );
        }

        // 2. Add untracked local custom rules
        for (id, rule) in &local_by_id {
            if installed_by_id.contains_key(id.as_str()) {
                continue;
            }
            entries_by_id.insert(
                id.clone(),
                CatalogEntry {
                    id: id.clone(),
                    name: rule.name.clone(),
                    category: "local".to_string(),
                    description: "Custom local rule".to_string(),
                    description_ru: "Пользовательское локальное правило".to_string(),
                    status: CatalogStatus::LocalCustom,
                    output_path: Some(rule.output_path.to_string_lossy().to_string()),
                    target_config: rule
                        .target_config
                        .as_ref()
                        .map(|p| p.to_string_lossy().to_string()),
                    reload_cmd: rule.reload_cmd.clone(),
                    min_termonet_version: None,
                },
            );
        }

        // 3. Add available uninstalled programs deduplicated by repo priority order
        for repo in repos.iter().filter(|r| r.enabled) {
            let Some(manifest) = manifests.get(&repo.name) else {
                continue;
            };
            for prog in &manifest.programs {
                if entries_by_id.contains_key(&prog.id) {
                    continue;
                }
                let compatible =
                    is_version_compatible(&prog.min_termonet_version, &self.current_version)
                        .unwrap_or(false);
                entries_by_id.insert(
                    prog.id.clone(),
                    CatalogEntry {
                        id: prog.id.clone(),
                        name: prog.name.clone(),
                        category: prog.category.clone(),
                        description: prog.description.clone(),
                        description_ru: prog.description_ru.clone(),
                        status: CatalogStatus::Available {
                            repo: repo.name.clone(),
                            compatible,
                        },
                        output_path: None,
                        target_config: None,
                        reload_cmd: None,
                        min_termonet_version: Some(prog.min_termonet_version.clone()),
                    },
                );
            }
        }

        let mut list: Vec<CatalogEntry> = entries_by_id.into_values().collect();
        list.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        Ok((list, warnings))
    }
}
