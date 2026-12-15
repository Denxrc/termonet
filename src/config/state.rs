//! State persistence to avoid redundant executions.

use crate::config::AppPaths;
use crate::core::color::RgbColor;
use crate::core::{PaletteOptions, SchemeVariant};
use crate::error::{Result, TermonetError};
use serde::{Deserialize, Serialize};
use std::fs::{self, TryLockError};
use std::io::ErrorKind;
use std::path::Path;
use std::time::{Duration, Instant};

/// Source of color palette generation for state caching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CacheSource<'a> {
    Wallpaper(&'a Path),
    Color(RgbColor),
    Preset { name: &'a str, fingerprint: &'a str },
}

/// State cache tracking the last applied wallpaper/preset, engine options, theme mode, and config fingerprint.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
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
    #[serde(default)]
    pub last_scheme_variant: Option<SchemeVariant>,
    #[serde(default)]
    pub last_contrast_level: Option<f64>,
    #[serde(default)]
    pub last_preset: Option<String>,
    #[serde(default)]
    pub last_preset_fingerprint: Option<String>,
    #[serde(default)]
    pub last_seed_candidates: Option<Vec<String>>,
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

    /// Acquires an exclusive advisory lock (`*.toml.lock`) for `state_path` with a 5s bounded wait.
    pub fn lock_for_path<P: AsRef<Path>>(state_path: P) -> Result<fs::File> {
        let lock_path = state_path.as_ref().with_extension("toml.lock");
        if let Some(parent) = lock_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        let file = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(&lock_path)?;
        let start = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(TryLockError::WouldBlock) if start.elapsed() < Duration::from_secs(5) => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                Err(err) => {
                    return Err(TermonetError::Config(format!(
                        "Failed locking state cache '{}': {err}",
                        lock_path.display()
                    )));
                }
            }
        }
    }

    /// Stores up to 5 seed candidates as lowercase `#rrggbb` strings (`None` if empty).
    pub fn set_seed_candidates(&mut self, candidates: &[RgbColor]) {
        if candidates.is_empty() {
            self.last_seed_candidates = None;
        } else {
            self.last_seed_candidates =
                Some(candidates.iter().take(5).map(RgbColor::to_hex).collect());
        }
    }

    /// Parses valid HEX entries from `last_seed_candidates`, skipping invalid entries.
    #[must_use]
    pub fn cached_seed_candidates(&self) -> Vec<RgbColor> {
        self.last_seed_candidates
            .as_ref()
            .map(|items| {
                items
                    .iter()
                    .filter_map(|s| RgbColor::from_hex(s).ok())
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Updates cache with a specific source, theme mode, and seed color.
    pub fn update_source(&mut self, source: &CacheSource, is_dark: bool, seed_color: &RgbColor) {
        self.update_source_with_options(
            source,
            is_dark,
            seed_color,
            None,
            PaletteOptions::default(),
        );
    }

    /// Updates cache with a specific source, theme mode, seed color, and config/rules fingerprint.
    pub fn update_source_with_fingerprint(
        &mut self,
        source: &CacheSource,
        is_dark: bool,
        seed_color: &RgbColor,
        config_fingerprint: Option<String>,
    ) {
        self.update_source_with_options(
            source,
            is_dark,
            seed_color,
            config_fingerprint,
            PaletteOptions::default(),
        );
    }

    /// Updates cache with a specific source, theme mode, seed color, config fingerprint, and palette engine options.
    pub fn update_source_with_options(
        &mut self,
        source: &CacheSource,
        is_dark: bool,
        seed_color: &RgbColor,
        config_fingerprint: Option<String>,
        options: PaletteOptions,
    ) {
        self.last_is_dark = Some(is_dark);
        self.last_seed_color = Some(seed_color.to_hex());
        self.last_config_fingerprint = config_fingerprint;
        let normalized_contrast = if options.contrast_level == 0.0 {
            0.0
        } else {
            options.contrast_level
        };
        match source {
            CacheSource::Wallpaper(p) => {
                let new_path = Some(p.display().to_string());
                let new_hash = Self::compute_hash(p);
                if self.last_wallpaper_path != new_path || self.last_wallpaper_hash != new_hash {
                    self.last_seed_candidates = None;
                }
                self.last_wallpaper_path = new_path;
                self.last_wallpaper_hash = new_hash;
                self.last_scheme_variant = Some(options.variant);
                self.last_contrast_level = Some(normalized_contrast);
                self.last_preset = None;
                self.last_preset_fingerprint = None;
            }
            CacheSource::Color(_) => {
                self.last_wallpaper_path = None;
                self.last_wallpaper_hash = None;
                self.last_seed_candidates = None;
                self.last_scheme_variant = Some(options.variant);
                self.last_contrast_level = Some(normalized_contrast);
                self.last_preset = None;
                self.last_preset_fingerprint = None;
            }
            CacheSource::Preset { name, fingerprint } => {
                self.last_wallpaper_path = None;
                self.last_wallpaper_hash = None;
                self.last_seed_candidates = None;
                self.last_scheme_variant = None;
                self.last_contrast_level = None;
                self.last_preset = Some((*name).to_string());
                self.last_preset_fingerprint = Some((*fingerprint).to_string());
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

        fn hash_dir_recursive(
            dir: &Path,
            depth: usize,
            h: &mut u64,
            mix: &dyn Fn(&mut u64, &[u8]),
        ) {
            const MAX_FINGERPRINT_DEPTH: usize = 16;
            if depth >= MAX_FINGERPRINT_DEPTH {
                mix(h, b"max_depth");
                return;
            }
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
                        match fs::symlink_metadata(&p) {
                            Ok(meta) if meta.file_type().is_symlink() => {
                                mix(h, b"symlink");
                                match fs::read_link(&p) {
                                    Ok(target) => mix(h, target.as_os_str().as_encoded_bytes()),
                                    Err(_) => mix(h, b"readlink_err"),
                                }
                                // Track target metadata only for non-directory symlinks; never recurse into symlinked dirs.
                                if let Ok(target_meta) = fs::metadata(&p)
                                    && !target_meta.is_dir()
                                {
                                    let (len, mtime, ino) =
                                        AppStateCache::metadata_parts_from_meta(&target_meta);
                                    mix(h, &len.to_le_bytes());
                                    mix(h, &mtime.to_le_bytes());
                                    mix(h, &ino.to_le_bytes());
                                }
                            }
                            Ok(meta) if meta.is_dir() => {
                                mix(h, b"dir");
                                hash_dir_recursive(&p, depth + 1, h, mix);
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
            hash_dir_recursive(r_dir, 0, &mut hash, &mix);
        }
        if let Some(t_dir) = templates_dir {
            mix(&mut hash, b"templates");
            hash_dir_recursive(t_dir, 0, &mut hash, &mix);
        }

        format!("{hash:016x}")
    }

    fn matches_palette_options(&self, options: PaletteOptions) -> bool {
        let cached_variant = self.last_scheme_variant.unwrap_or_default();
        let cached_contrast = self.last_contrast_level.unwrap_or(0.0);
        if !cached_contrast.is_finite() {
            return false;
        }
        let cached_milli = (cached_contrast * 1000.0).round() as i32;
        cached_variant == options.variant && cached_milli == options.contrast_milli()
    }

    /// Checks if source, theme mode, optional config fingerprint, and palette engine options match the cached state.
    #[must_use]
    pub fn is_up_to_date_with_options(
        &self,
        source: &CacheSource,
        current_is_dark: bool,
        config_fingerprint: Option<&str>,
        options: PaletteOptions,
    ) -> bool {
        if let Some(fp) = config_fingerprint
            && self.last_config_fingerprint.as_deref() != Some(fp)
        {
            return false;
        }
        if self.last_is_dark != Some(current_is_dark) {
            return false;
        }

        match source {
            CacheSource::Wallpaper(p) => {
                if self.last_preset.is_some() || !self.matches_palette_options(options) {
                    return false;
                }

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
                if self.last_wallpaper_path.is_some()
                    || self.last_preset.is_some()
                    || !self.matches_palette_options(options)
                {
                    return false;
                }
                self.last_seed_color
                    .as_deref()
                    .is_some_and(|s| RgbColor::from_hex(s).is_ok_and(|saved| saved == *c))
            }
            CacheSource::Preset { name, fingerprint } => {
                self.last_wallpaper_path.is_none()
                    && self.last_preset.as_deref() == Some(*name)
                    && self.last_preset_fingerprint.as_deref() == Some(*fingerprint)
            }
        }
    }

    /// Checks if source, theme mode, and optional config fingerprint match the cached state.
    #[must_use]
    pub fn is_up_to_date_with_config(
        &self,
        source: &CacheSource,
        current_is_dark: bool,
        config_fingerprint: Option<&str>,
    ) -> bool {
        self.is_up_to_date_with_options(
            source,
            current_is_dark,
            config_fingerprint,
            PaletteOptions::default(),
        )
    }

    /// Checks if source and theme mode match the cached state.
    #[must_use]
    pub fn is_up_to_date(&self, source: &CacheSource, current_is_dark: bool) -> bool {
        self.is_up_to_date_with_options(source, current_is_dark, None, PaletteOptions::default())
    }
}

#[cfg(test)]
#[path = "state_tests.rs"]
mod tests;
