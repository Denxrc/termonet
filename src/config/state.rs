//! State persistence to avoid redundant executions.

use crate::config::AppPaths;
use crate::core::color::RgbColor;
use crate::error::Result;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

/// Source of color palette generation for state caching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheSource<'a> {
    Wallpaper(&'a Path),
    Color(RgbColor),
}

/// State cache tracking the last applied wallpaper, theme mode, and config fingerprint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AppStateCache {
    pub last_wallpaper_path: Option<String>,
    pub last_wallpaper_hash: Option<String>,
    #[serde(default)]
    pub last_seed_color: Option<String>,
    #[serde(default)]
    pub last_is_dark: Option<bool>,
    #[serde(default)]
    pub last_config_fingerprint: Option<String>,
    #[serde(default)]
    pub last_registry_sync_at: Option<u64>,
}

impl AppStateCache {
    /// Loads the cached state from standard state location.
    pub fn load() -> Result<Self> {
        let path = AppPaths::state_file()?;
        Self::load_from_path(path)
    }

    /// Loads the cached state from a specific file path.
    pub fn load_from_path<P: AsRef<Path>>(path: P) -> Result<Self> {
        let path = path.as_ref();
        let content = match fs::read_to_string(path) {
            Ok(c) => c,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        let cache = toml::from_str(&content)?;
        Ok(cache)
    }

    /// Loads the cached state from `path`, resetting to default with a warning string
    /// if the TOML file on disk is corrupted instead of discarding silently.
    pub fn load_with_warning_from_path<P: AsRef<Path>>(path: P) -> Result<(Self, Option<String>)> {
        let path = path.as_ref();
        let content = match fs::read_to_string(path) {
            Ok(c) => c,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok((Self::default(), None)),
            Err(e) => return Err(e.into()),
        };
        match toml::from_str(&content) {
            Ok(cache) => Ok((cache, None)),
            Err(e) => Ok((
                Self::default(),
                Some(format!(
                    "Corrupted state cache {}: {}; resetting cache",
                    path.display(),
                    e
                )),
            )),
        }
    }

    /// Saves the current state cache to disk.
    pub fn save(&self) -> Result<()> {
        let path = AppPaths::state_file()?;
        self.save_to_path(path)
    }

    /// Saves the current state cache to a specific file path atomically.
    pub fn save_to_path<P: AsRef<Path>>(&self, path: P) -> Result<()> {
        let path = path.as_ref();
        let serialized = toml::to_string_pretty(self)?;
        crate::template::safe_write(path, &serialized, false)
    }

    fn metadata_parts_from_meta(meta: &fs::Metadata) -> (u64, u128, u64) {
        let len = meta.len();
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        #[cfg(unix)]
        let ino = {
            use std::os::unix::fs::MetadataExt;
            meta.ino()
        };
        #[cfg(not(unix))]
        let ino = 0u64;
        (len, mtime, ino)
    }

    fn metadata_parts<P: AsRef<Path>>(path: P) -> Option<(u64, u128, u64)> {
        let meta = fs::metadata(path.as_ref()).ok()?;
        Some(Self::metadata_parts_from_meta(&meta))
    }

    /// Computes a lightweight file fingerprint based on size, modification time, and inode.
    #[must_use]
    pub fn compute_hash<P: AsRef<Path>>(wallpaper_path: P) -> Option<String> {
        let (len, mtime, ino) = Self::metadata_parts(wallpaper_path)?;
        Some(format!("{len}:{mtime}:{ino}"))
    }

    /// Updates cache with a specific source, theme mode, and seed color.
    pub fn update_source(&mut self, source: &CacheSource, is_dark: bool, seed_color: &RgbColor) {
        self.update_source_with_fingerprint(source, is_dark, seed_color, None);
    }

    /// Updates cache with a specific source, theme mode, seed color, and config/rules fingerprint.
    pub fn update_source_with_fingerprint(
        &mut self,
        source: &CacheSource,
        is_dark: bool,
        seed_color: &RgbColor,
        config_fingerprint: Option<String>,
    ) {
        self.last_is_dark = Some(is_dark);
        self.last_seed_color = Some(seed_color.to_hex());
        self.last_config_fingerprint = config_fingerprint;
        match source {
            CacheSource::Wallpaper(p) => {
                self.last_wallpaper_path = Some(p.display().to_string());
                self.last_wallpaper_hash = Self::compute_hash(p);
            }
            CacheSource::Color(_) => {
                self.last_wallpaper_path = None;
                self.last_wallpaper_hash = None;
            }
        }
    }

    /// Computes a deterministic FNV-1a fingerprint of enabled programs and on-disk rules/templates.
    #[must_use]
    pub fn compute_config_fingerprint(
        enabled_programs: &[String],
        rules_dir: Option<&Path>,
        templates_dir: Option<&Path>,
    ) -> String {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        let mix = |h: &mut u64, bytes: &[u8]| {
            for &b in bytes {
                *h ^= u64::from(b);
                *h = h.wrapping_mul(0x0100_0000_01b3);
            }
            *h ^= 0xff;
            *h = h.wrapping_mul(0x0100_0000_01b3);
        };

        let mut progs: Vec<String> = enabled_programs.iter().map(|p| p.to_lowercase()).collect();
        progs.sort();
        for p in &progs {
            mix(&mut hash, p.as_bytes());
        }

        fn hash_dir_recursive(dir: &Path, h: &mut u64, mix: &dyn Fn(&mut u64, &[u8])) {
            match fs::read_dir(dir) {
                Ok(entries) => {
                    let mut items: Vec<(std::ffi::OsString, std::path::PathBuf)> = Vec::new();
                    for entry_res in entries {
                        match entry_res {
                            Ok(entry) => {
                                items.push((entry.file_name(), entry.path()));
                            }
                            Err(_) => mix(h, b"read_entry_err"),
                        }
                    }
                    items.sort_by(|a, b| a.0.as_encoded_bytes().cmp(b.0.as_encoded_bytes()));

                    for (file_name, p) in items {
                        mix(h, file_name.as_encoded_bytes());
                        match fs::metadata(&p) {
                            Ok(meta) if meta.is_dir() => {
                                mix(h, b"dir");
                                hash_dir_recursive(&p, h, mix);
                            }
                            Ok(meta) => {
                                let (len, mtime, ino) =
                                    AppStateCache::metadata_parts_from_meta(&meta);
                                mix(h, &len.to_le_bytes());
                                mix(h, &mtime.to_le_bytes());
                                mix(h, &ino.to_le_bytes());
                            }
                            Err(_) => mix(h, b"stat_err"),
                        }
                    }
                }
                Err(e) if e.kind() == ErrorKind::NotFound => mix(h, b"missing_dir"),
                Err(_) => mix(h, b"read_dir_err"),
            }
        }

        if let Some(r_dir) = rules_dir {
            mix(&mut hash, b"rules");
            hash_dir_recursive(r_dir, &mut hash, &mix);
        }
        if let Some(t_dir) = templates_dir {
            mix(&mut hash, b"templates");
            hash_dir_recursive(t_dir, &mut hash, &mix);
        }

        format!("{hash:016x}")
    }

    /// Checks if source, theme mode, and optional config fingerprint match the cached state.
    #[must_use]
    pub fn is_up_to_date_with_config(
        &self,
        source: &CacheSource,
        current_is_dark: bool,
        config_fingerprint: Option<&str>,
    ) -> bool {
        if let Some(fp) = config_fingerprint
            && self.last_config_fingerprint.as_deref() != Some(fp)
        {
            return false;
        }
        self.is_up_to_date(source, current_is_dark)
    }

    /// Checks if source and theme mode match the cached state.
    #[must_use]
    pub fn is_up_to_date(&self, source: &CacheSource, current_is_dark: bool) -> bool {
        if self.last_is_dark != Some(current_is_dark) {
            return false;
        }

        match source {
            CacheSource::Wallpaper(p) => {
                let path_str = p.to_string_lossy();
                let matches_path = self.last_wallpaper_path.as_deref() == Some(path_str.as_ref())
                    || (self.last_wallpaper_path.as_ref().is_some_and(|last| {
                        if let (Ok(p1), Ok(p2)) = (fs::canonicalize(p), fs::canonicalize(last)) {
                            p1 == p2
                        } else {
                            false
                        }
                    }));

                if !matches_path {
                    return false;
                }

                // Require a saved fingerprint and an existing readable file with matching size+mtime.
                match (self.last_wallpaper_hash.as_ref(), Self::compute_hash(p)) {
                    (Some(saved), Some(current)) => saved == &current,
                    _ => false,
                }
            }
            CacheSource::Color(c) => {
                if self.last_wallpaper_path.is_some() {
                    return false;
                }
                self.last_seed_color
                    .as_deref()
                    .is_some_and(|s| RgbColor::from_hex(s).is_ok_and(|saved| saved == *c))
            }
        }
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
