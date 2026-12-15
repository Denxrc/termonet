//! Wallpaper query and symlink/CLI parsers for `wpaperd`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::config::AppPaths;
use crate::error::{Result, TermonetError};
use crate::process::run_command_with_timeout;
use crate::wallpaper::monitor::MonitorWallpapers;
use crate::wallpaper::non_empty_env_path;
use crate::wallpaper::path::{sanitize_wallpaper_path, validate_wallpaper_path};

use super::{WAYLAND_CMD_TIMEOUT, retain_existing};

/// Parses output from `wpaperctl all-wallpapers`.
/// Format: `MONITOR: /path/to/wallpaper`
#[must_use]
pub fn parse_wpaperctl_output(raw: &str) -> HashMap<String, PathBuf> {
    let mut map = HashMap::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed
                .get(..5)
                .is_some_and(|p| p.eq_ignore_ascii_case("error"))
        {
            continue;
        }
        if let Some((mon, path_str)) = trimmed.split_once(':') {
            let mon = mon.trim();
            if let Some(path) = sanitize_wallpaper_path(path_str) {
                map.insert(mon.to_string(), path);
            }
        }
    }
    map
}

pub(crate) fn wpaperd_state_dir_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(state_dir) = non_empty_env_path("XDG_STATE_HOME") {
        candidates.push(state_dir.join("wpaperd/wallpapers"));
    }
    if let Some(home) = AppPaths::home_dir() {
        candidates.push(home.join(".local/state/wpaperd/wallpapers"));
        candidates.push(home.join(".cache/wpaperd"));
    }
    candidates
}

/// Queries active wallpapers from `wpaperd` by trying `wpaperctl all-wallpapers` first,
/// falling back to inspecting symlinks in its state/cache directory.
pub fn query_wpaperd() -> Result<MonitorWallpapers> {
    // 1. Try wpaperctl all-wallpapers CLI
    let mut wpaper_cmd = Command::new("wpaperctl");
    wpaper_cmd.arg("all-wallpapers");
    if let Ok(output) = run_command_with_timeout(&mut wpaper_cmd, WAYLAND_CMD_TIMEOUT)
        && output.status.success()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let parsed = retain_existing(parse_wpaperctl_output(&stdout));
        if !parsed.is_empty() {
            return Ok(MonitorWallpapers { outputs: parsed });
        }
    }

    // 2. Fallback: inspect symlinks in state directory
    for dir in wpaperd_state_dir_candidates() {
        if dir.is_dir()
            && let Ok(monitors) = query_wpaperd_from_dir(&dir)
        {
            return Ok(monitors);
        }
    }

    Err(TermonetError::WallpaperNotFound(
        "No active wpaperd wallpapers found".into(),
    ))
}

/// Helper function to inspect symlinks in a wpaperd output directory.
pub fn query_wpaperd_from_dir(dir: &Path) -> Result<MonitorWallpapers> {
    if !dir.exists() || !dir.is_dir() {
        return Err(TermonetError::WallpaperNotFound(format!(
            "wpaperd directory {} does not exist",
            dir.display()
        )));
    }

    let mut outputs = HashMap::new();
    let entries =
        std::fs::read_dir(dir).map_err(|e| TermonetError::WallpaperNotFound(e.to_string()))?;

    for entry in entries.flatten() {
        let file_name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        if let Ok(target) = std::fs::read_link(&path) {
            let resolved = if target.is_absolute() {
                target
            } else if let Some(parent) = path.parent() {
                parent.join(target)
            } else {
                target
            };
            if validate_wallpaper_path(&resolved) {
                outputs.insert(file_name, resolved);
            }
        }
    }

    if outputs.is_empty() {
        Err(TermonetError::WallpaperNotFound(
            "No valid symlinks found in wpaperd directory".into(),
        ))
    } else {
        Ok(MonitorWallpapers { outputs })
    }
}
