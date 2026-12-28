//! Wallpaper query and parsing helpers for `awww` and `swww`.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::config::AppPaths;
use crate::error::{Result, TermonetError};
use crate::process::run_command_with_timeout;
use crate::wallpaper::monitor::MonitorWallpapers;
use crate::wallpaper::non_empty_env_path;
use crate::wallpaper::path::{clean_wallpaper_path, sanitize_wallpaper_path};
use crate::wallpaper::provider::DetailedQueryResult;

use super::{WAYLAND_CMD_TIMEOUT, retain_existing};

pub(crate) const MAX_AWWW_CACHE_BYTES: u64 = 64 * 1024;

pub(crate) fn read_bounded_cache_file(path: &Path) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_AWWW_CACHE_BYTES {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::with_capacity(usize::try_from(meta.len()).unwrap_or(0));
    file.take(MAX_AWWW_CACHE_BYTES + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > MAX_AWWW_CACHE_BYTES {
        return None;
    }
    Some(bytes)
}

pub(super) fn parse_awww_cache_bytes(bytes: &[u8]) -> Option<PathBuf> {
    let text = String::from_utf8_lossy(bytes);
    for segment in text.split(['\0', '\n', '\r']).rev() {
        let seg = segment.trim();
        if seg.is_empty() {
            continue;
        }
        if let Some(path) = clean_wallpaper_path(seg) {
            return Some(path);
        }
    }
    None
}

pub(super) fn is_awww_daemon_running_in(runtime_dir: &Path) -> bool {
    runtime_dir.join("awww.sock").exists()
        || runtime_dir.join("swww.sock").exists()
        || runtime_dir.join("swww").is_dir()
        || runtime_dir.join("awww").is_dir()
}

/// Queries active wallpapers from `awww` / `swww` CLI or disk cache with diagnostic metadata.
pub(crate) fn query_awww_or_swww_detailed() -> DetailedQueryResult {
    let mut raw = None;
    let mut error = None;
    let mut resolved = None;
    let mut ran_any = false;

    // 1. Try awww query CLI (with --all to capture all namespaces)
    let mut awww_cmd = Command::new("awww");
    awww_cmd.args(["query", "--all"]);
    if let Ok(output) = run_command_with_timeout(&mut awww_cmd, WAYLAND_CMD_TIMEOUT) {
        ran_any = true;
        let stdout = String::from_utf8_lossy(&output.stdout);
        raw = Some(format!("Command 'awww query --all':\n{}", stdout.trim()));
        if output.status.success() {
            let parsed = retain_existing(parse_awww_or_swww_output(&stdout));
            if !parsed.is_empty() {
                resolved = Some(MonitorWallpapers { outputs: parsed });
            }
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            if !stderr.is_empty() {
                error = Some(stderr);
            }
        }
    }

    // 2. Try swww query fallback CLI
    if resolved.is_none() {
        let mut swww_cmd = Command::new("swww");
        swww_cmd.arg("query");
        if let Ok(output) = run_command_with_timeout(&mut swww_cmd, WAYLAND_CMD_TIMEOUT) {
            ran_any = true;
            let stdout = String::from_utf8_lossy(&output.stdout);
            raw = Some(format!("Command 'swww query':\n{}", stdout.trim()));
            if output.status.success() {
                let parsed = retain_existing(parse_awww_or_swww_output(&stdout));
                if !parsed.is_empty() {
                    resolved = Some(MonitorWallpapers { outputs: parsed });
                    error = None;
                }
            } else if error.is_none() {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                if !stderr.is_empty() {
                    error = Some(stderr);
                }
            }
        }
    }

    // 3. Fallback: inspect disk cache in $XDG_CACHE_HOME / ~/.cache only if runtime socket/dir exists
    if resolved.is_none() {
        let runtime_dir = crate::wallpaper::runtime_dir_or_fallback();
        if is_awww_daemon_running_in(&runtime_dir)
            && let Ok(cached) = query_awww_or_swww_cache()
        {
            raw = Some(format!(
                "Cache fallback: {} output(s)",
                cached.outputs.len()
            ));
            resolved = Some(cached);
            error = None;
        }
    }

    if !ran_any && resolved.is_none() && error.is_none() {
        error = Some("Neither awww nor swww binary could be executed".into());
    }

    DetailedQueryResult {
        monitors: resolved,
        raw_output: raw,
        error,
    }
}

/// Queries active wallpapers from `awww` or `swww` CLI or disk cache.
/// Prioritizes the modern `awww` binary, falling back to `swww` and finally inspecting cache directories.
pub fn query_awww_or_swww() -> Result<MonitorWallpapers> {
    query_awww_or_swww_detailed().monitors.ok_or_else(|| {
        TermonetError::WallpaperNotFound(
            crate::i18n::current()
                .err
                .wallpaper
                .awww_not_found
                .to_string(),
        )
    })
}

/// Fallback: scans `$XDG_CACHE_HOME/{awww,swww}` and `~/.cache/{awww,swww}` for cached active outputs.
pub fn query_awww_or_swww_cache() -> Result<MonitorWallpapers> {
    let mut cache_dirs = Vec::new();
    if let Some(xdg_cache) = non_empty_env_path("XDG_CACHE_HOME") {
        cache_dirs.push(xdg_cache.join("awww"));
        cache_dirs.push(xdg_cache.join("swww"));
    }
    if let Some(home) = AppPaths::home_dir() {
        cache_dirs.push(home.join(".cache/awww"));
        cache_dirs.push(home.join(".cache/swww"));
    }
    if cache_dirs.is_empty() {
        return Err(TermonetError::WallpaperNotFound(
            crate::i18n::current()
                .err
                .wallpaper
                .cache_or_home_unset
                .to_string(),
        ));
    }

    let mut outputs = HashMap::new();

    for base_dir in cache_dirs {
        if !base_dir.is_dir() {
            continue;
        }

        let Ok(entries) = std::fs::read_dir(&base_dir) else {
            continue;
        };

        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                // e.g. ~/.cache/awww/0.12.1/
                if let Ok(sub_entries) = std::fs::read_dir(&p) {
                    for sub in sub_entries.flatten() {
                        let file_name = sub.file_name().to_string_lossy().to_string();
                        // Ignore internal cache bitmaps/gifs starting with '_' or '.'
                        if file_name.starts_with('_') || file_name.starts_with('.') {
                            continue;
                        }
                        if let Some(bytes) = read_bounded_cache_file(&sub.path())
                            && let Some(path) = parse_awww_cache_bytes(&bytes)
                        {
                            outputs.insert(file_name, path);
                        }
                    }
                }
            } else {
                let file_name = p
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_string();
                if !file_name.starts_with('_')
                    && !file_name.starts_with('.')
                    && let Some(bytes) = read_bounded_cache_file(&p)
                    && let Some(path) = parse_awww_cache_bytes(&bytes)
                {
                    outputs.insert(file_name, path);
                }
            }
        }

        if !outputs.is_empty() {
            return Ok(MonitorWallpapers { outputs });
        }
    }

    Err(TermonetError::WallpaperNotFound(
        crate::i18n::current()
            .err
            .wallpaper
            .awww_cache_empty
            .to_string(),
    ))
}

/// Parses output from `awww query --all` or `swww query`.
/// Example formats:
/// - `DP-1: 2560x1440, scale: 1, currently displaying: /path/to/image.png`
/// - `DP-1: 2560x1440\t, scale: 1, currently displaying:  crop:center Lanczos3 /path/to/image.png`
/// - `: DP-1: 2560x1440, scale: 1, currently displaying: image: /path/to/image.png`
/// - `test: DP-1: 2560x1440, scale: 1, currently displaying: color: 000000`
/// - `HDMI-A-1: /path/to/image.png`
#[must_use]
pub fn parse_awww_or_swww_output(raw: &str) -> HashMap<String, PathBuf> {
    let mut default_ns_map = HashMap::new();
    let mut custom_ns_map = HashMap::new();

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed
                .get(..5)
                .is_some_and(|p| p.eq_ignore_ascii_case("error"))
        {
            continue;
        }

        // Ignore solid color layers
        if trimmed.contains("currently displaying: color:") {
            continue;
        }

        // Extract path portion
        let (prefix, path_part) =
            if let Some((pfx, path)) = trimmed.split_once("currently displaying:") {
                let clean_path = path.trim().strip_prefix("image:").unwrap_or(path).trim();
                (pfx.trim(), clean_path)
            } else if let Some((_, rhs)) = trimmed.split_once(':') {
                let rhs_trimmed = rhs.trim();
                if sanitize_wallpaper_path(rhs_trimmed).is_some() {
                    (trimmed, rhs_trimmed)
                } else {
                    let last = trimmed.rsplit(',').next().map(str::trim).unwrap_or(trimmed);
                    (trimmed, last)
                }
            } else {
                // Short or comma-separated format without monitor prefix colon
                let last = trimmed.rsplit(',').next().map(str::trim).unwrap_or(trimmed);
                (trimmed, last)
            };

        let Some(path) = sanitize_wallpaper_path(path_part) else {
            continue;
        };

        // Determine namespace and monitor name from prefix
        // Format examples for prefix:
        // 1. ": DP-1: 2560x1440, scale: 1," -> namespace is default (""), monitor is "DP-1"
        // 2. "test: DP-1: 2560x1440, scale: 1," -> namespace is "test", monitor is "DP-1"
        // 3. "DP-1: 2560x1440, scale: 1," -> namespace is default (""), monitor is "DP-1"
        // 4. "HDMI-A-1: /path" -> monitor is "HDMI-A-1"
        let (is_default_ns, monitor) = if prefix.starts_with(':') {
            let after = prefix.strip_prefix(':').unwrap_or(prefix).trim();
            let mon = after
                .split_once(':')
                .map(|(m, _)| m.trim())
                .unwrap_or(after);
            (true, mon.to_string())
        } else {
            let mut parts = prefix.split(':').map(str::trim);
            let first = parts.next().unwrap_or("");
            let second = parts.next();
            let has_third = parts.next().is_some();
            let is_geometry = second.is_some_and(|p| {
                p.contains(',')
                    || p.contains("scale")
                    || (p.contains('x')
                        && p.split('x')
                            .all(|s| s.trim().chars().any(|c| c.is_ascii_digit())))
            });
            if has_third
                && !is_geometry
                && let Some(sec) = second
                && !sec.is_empty()
            {
                (false, sec.to_string())
            } else if !first.is_empty() {
                (true, first.to_string())
            } else {
                continue;
            }
        };

        if is_default_ns {
            default_ns_map.insert(monitor, path);
        } else {
            custom_ns_map.insert(monitor, path);
        }
    }

    // Default namespace has precedence on conflict
    let mut map = custom_ns_map;
    for (mon, path) in default_ns_map {
        map.insert(mon, path);
    }
    map
}
