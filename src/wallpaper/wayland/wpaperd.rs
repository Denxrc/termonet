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
use crate::wallpaper::provider::DetailedQueryResult;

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

/// Queries active wallpapers from `wpaperd` via `wpaperctl` or state symlinks with diagnostics.
pub(crate) fn query_wpaperd_detailed() -> DetailedQueryResult {
    let mut raw = None;
    let mut error = None;
    let mut resolved = None;

    // 1. Try wpaperctl all-wallpapers CLI
    let mut wpaper_cmd = Command::new("wpaperctl");
    wpaper_cmd.arg("all-wallpapers");
    if let Ok(output) = run_command_with_timeout(&mut wpaper_cmd, WAYLAND_CMD_TIMEOUT) {
        let stdout = String::from_utf8_lossy(&output.stdout);
        raw = Some(format!(
            "Command 'wpaperctl all-wallpapers':\n{}",
            stdout.trim()
        ));
        if output.status.success() {
            let parsed = retain_existing(parse_wpaperctl_output(&stdout));
            if !parsed.is_empty() {
                resolved = Some(MonitorWallpapers { outputs: parsed });
            }
        } else {
            error = Some(String::from_utf8_lossy(&output.stderr).to_string());
        }
    }

    // 2. Fallback: inspect symlinks in state directory
    if resolved.is_none() {
        for dir in wpaperd_state_dir_candidates() {
            if dir.is_dir()
                && let Ok(monitors) = query_wpaperd_from_dir(&dir)
            {
                raw = Some(format!(
                    "Symlinks in {}: {} output(s)",
                    dir.display(),
                    monitors.outputs.len()
                ));
                resolved = Some(monitors);
                error = None;
                break;
            }
        }
    }

    DetailedQueryResult {
        monitors: resolved,
        raw_output: raw,
        error,
    }
}

/// Queries active wallpapers from `wpaperd` by trying `wpaperctl all-wallpapers` first,
/// falling back to inspecting symlinks in its state/cache directory.
pub fn query_wpaperd() -> Result<MonitorWallpapers> {
    query_wpaperd_detailed().monitors.ok_or_else(|| {
        TermonetError::WallpaperNotFound(
            crate::i18n::current()
                .err
                .wallpaper
                .wpaperd_not_found
                .to_string(),
        )
    })
}

/// Helper function to inspect symlinks in a wpaperd output directory.
pub fn query_wpaperd_from_dir(dir: &Path) -> Result<MonitorWallpapers> {
    if !dir.exists() || !dir.is_dir() {
        return Err(TermonetError::WallpaperNotFound(crate::i18n::render_tpl(
            crate::i18n::current().err.wallpaper.wpaperd_dir_missing,
            &[("{path}", &dir.display().to_string())],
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
            crate::i18n::current()
                .err
                .wallpaper
                .wpaperd_no_symlinks
                .to_string(),
        ))
    } else {
        Ok(MonitorWallpapers { outputs })
    }
}
