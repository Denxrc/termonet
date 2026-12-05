//! Standard filesystem and XDG path resolutions for Termonet.

use crate::error::{Result, TermonetError};
use directories::{ProjectDirs, UserDirs};
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

static PROJECT_DIRS: OnceLock<Option<ProjectDirs>> = OnceLock::new();

/// Resolves standard XDG paths for configuration, state, and data.
pub struct AppPaths;

impl AppPaths {
    fn project_dirs() -> Result<&'static ProjectDirs> {
        PROJECT_DIRS
            .get_or_init(|| ProjectDirs::from("", "", "termonet"))
            .as_ref()
            .ok_or_else(|| {
                TermonetError::Config("Unable to determine user home or XDG directories".into())
            })
    }

    /// Resolves the current user's home directory, checking non-empty `HOME` first
    /// and falling back to XDG/passwd `UserDirs`.
    #[must_use]
    pub fn home_dir() -> Option<PathBuf> {
        if let Some(home) = std::env::var_os("HOME")
            && !home.is_empty()
        {
            return Some(PathBuf::from(home));
        }
        UserDirs::new().map(|u| u.home_dir().to_path_buf())
    }

    /// Returns the path to the configuration directory (`~/.config/termonet/`).
    pub fn config_dir() -> Result<PathBuf> {
        Ok(Self::project_dirs()?.config_dir().to_path_buf())
    }

    /// Returns the path to the main configuration file (`~/.config/termonet/config.toml`).
    pub fn config_file() -> Result<PathBuf> {
        Ok(Self::config_dir()?.join("config.toml"))
    }

    /// Returns the path to the user templates directory (`~/.config/termonet/templates/`).
    pub fn templates_dir() -> Result<PathBuf> {
        Ok(Self::config_dir()?.join("templates"))
    }

    /// Returns the path to the user rules directory (`~/.config/termonet/rules/`).
    pub fn rules_dir() -> Result<PathBuf> {
        Ok(Self::config_dir()?.join("rules"))
    }

    /// Returns the path to the repository sources directory (`~/.config/termonet/repos/`).
    pub fn repos_dir() -> Result<PathBuf> {
        Ok(Self::config_dir()?.join("repos"))
    }

    /// Returns the path to the user color presets directory (`~/.config/termonet/presets/`).
    pub fn presets_dir() -> Result<PathBuf> {
        Ok(Self::config_dir()?.join("presets"))
    }

    /// Returns the path to the state directory (`~/.local/state/termonet/`).
    pub fn state_dir() -> Result<PathBuf> {
        let dirs = Self::project_dirs()?;
        let path = dirs.state_dir().unwrap_or_else(|| dirs.data_dir());
        Ok(path.to_path_buf())
    }

    /// Returns the path to the cached registry indexes directory (`~/.local/state/termonet/registry_cache/`).
    pub fn registry_cache_dir() -> Result<PathBuf> {
        Ok(Self::state_dir()?.join("registry_cache"))
    }

    /// Returns the path to the installed registry packages manifest (`~/.local/state/termonet/installed.toml`).
    pub fn installed_file() -> Result<PathBuf> {
        Ok(Self::state_dir()?.join("installed.toml"))
    }

    /// Returns the path to the state cache file storing the last applied wallpaper hash.
    pub fn state_file() -> Result<PathBuf> {
        Ok(Self::state_dir()?.join("state.toml"))
    }

    /// Expands `~` prefix to the current user's home directory without trimming whitespace.
    #[must_use]
    pub fn expand_tilde(path: &str) -> PathBuf {
        if let Some(stripped) = path.strip_prefix("~/") {
            let rel = stripped.trim_start_matches('/');
            if let Some(home) = Self::home_dir() {
                if rel.is_empty() {
                    return home;
                }
                if Path::new(rel)
                    .components()
                    .all(|c| !matches!(c, Component::RootDir | Component::Prefix(_)))
                {
                    return home.join(rel);
                }
                return home;
            }
        } else if path == "~"
            && let Some(home) = Self::home_dir()
        {
            return home;
        }
        PathBuf::from(path)
    }

    /// Trims outer whitespace and expands `~` prefix for interactive/CLI user paths.
    #[must_use]
    pub fn expand_tilde_trimmed(path: &str) -> PathBuf {
        Self::expand_tilde(path.trim())
    }
}

#[cfg(test)]
#[path = "paths_tests.rs"]
mod tests;
