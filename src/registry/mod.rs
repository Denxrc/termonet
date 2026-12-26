//! External application template registry management.

#[cfg(feature = "registry")]
mod catalog;
#[cfg(feature = "registry")]
pub mod client;
#[cfg(feature = "registry")]
mod install;
#[cfg(feature = "registry")]
mod repos;
#[cfg(feature = "registry")]
mod storage;
#[cfg(all(test, feature = "registry"))]
#[path = "mod_test.rs"]
mod tests;
pub mod types;
#[cfg(feature = "registry")]
mod update;

#[cfg(feature = "registry")]
pub use client::{HttpTransport, MAX_ASSET_BYTES, MAX_MANIFEST_BYTES, RegistryTransport};
pub use types::{CatalogEntry, CatalogStatus};
#[cfg(feature = "registry")]
pub use types::{
    InstallPreview, InstalledEntry, InstalledManifest, InstalledTemplateAsset,
    PreparedTemplateFile, PreviewFileTarget, PreviewPatchTarget, RegistryManifest, RegistryProgram,
    RegistryTemplateAsset, RepoConfig, UpdateReport, grouped_patch_summaries, is_valid_sha256_hex,
    is_version_compatible, sanitize_relative_repo_path, sanitize_single_filename, sha256_hex,
    validate_program_id,
};

#[cfg(feature = "registry")]
use crate::config::{AppConfig, AppPaths};
#[cfg(feature = "registry")]
use crate::error::Result;
#[cfg(feature = "registry")]
use crate::template::ProgramRule;
#[cfg(feature = "registry")]
use std::collections::HashMap;
#[cfg(feature = "registry")]
use std::path::PathBuf;

/// Default official repository identifier.
#[cfg(feature = "registry")]
pub const OFFICIAL_REPO_NAME: &str = "official";
/// Default raw GitHub base URL for the official `termonet-apps` repository.
#[cfg(feature = "registry")]
pub const OFFICIAL_REPO_URL: &str = "https://raw.githubusercontent.com/Denxrc/termonet-apps/main";
/// Weekly auto-update interval in seconds (7 days).
#[cfg(feature = "registry")]
pub const WEEKLY_SYNC_INTERVAL_SECS: u64 = 7 * 24 * 60 * 60;
/// Maximum concurrent HTTP requests issued during multi-repo sync or multi-package prepare.
#[cfg(feature = "registry")]
pub(super) const MAX_CONCURRENT_HTTP_FETCHES: usize = 6;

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
    pub template_bytes: Option<Vec<u8>>,
    pub extra_templates: Vec<PreparedTemplateFile>,
    pub parsed_rule: ProgramRule,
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

/// Assembled catalog entries paired with their loaded local `ProgramRule` definitions and non-fatal warnings.
#[cfg(feature = "registry")]
pub type CatalogWithRules = (Vec<CatalogEntry>, HashMap<String, ProgramRule>, Vec<String>);

/// Trait object interface for registry operations used by the TUI and tests.
#[cfg(feature = "registry")]
pub trait RegistryOps: Send + Sync {
    fn sync_indexes(&self) -> Result<Vec<String>>;
    fn sync_indexes_if_empty(&self) -> Result<Vec<String>>;
    fn catalog(&self) -> Result<(Vec<CatalogEntry>, Vec<String>)>;
    fn catalog_with_rules(&self) -> Result<CatalogWithRules>;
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

    fn catalog_with_rules(&self) -> Result<CatalogWithRules> {
        Self::catalog_with_rules(self)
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
}

/// High-level service managing template repositories, local tracking, and safe installation.
#[cfg(feature = "registry")]
pub struct RegistryService<T: RegistryTransport> {
    pub(super) paths: RegistryPaths,
    pub(super) transport: T,
    pub(super) current_version: String,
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
}
