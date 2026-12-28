//! Wallpaper query implementations for Desktop Environments (GNOME, KDE Plasma).

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::config::AppPaths;
use crate::config::settings::is_system_dark;
use crate::error::{Result, TermonetError};
use crate::process::run_command_with_timeout;
use crate::wallpaper::monitor::MonitorWallpapers;
use crate::wallpaper::non_empty_env_path;
use crate::wallpaper::path::sanitize_wallpaper_path;
use crate::wallpaper::provider::DetailedQueryResult;

const DE_CMD_TIMEOUT: Duration = Duration::from_millis(1500);

/// Parses and cleans a GNOME or generic desktop wallpaper URI string.
/// Handles stripping quotes, `file://` scheme, and percent decoding.
#[must_use]
pub fn parse_gnome_uri(raw: &str) -> Option<PathBuf> {
    sanitize_wallpaper_path(raw)
}

/// Parses `gsettings list-recursively org.gnome.desktop.background` output into key/value pairs.
pub(crate) fn parse_gsettings_background_list(raw: &str) -> HashMap<&str, &str> {
    let mut map = HashMap::new();
    for line in raw.lines() {
        if let Some(rest) = line.trim().strip_prefix("org.gnome.desktop.background ")
            && let Some((key, val)) = rest.split_once(' ')
        {
            map.insert(key.trim(), val.trim());
        }
    }
    map
}

/// Queries active wallpaper in GNOME desktop via `gsettings` with diagnostic metadata.
pub(crate) fn query_gnome_detailed() -> DetailedQueryResult {
    // Query background keys and color-scheme concurrently (2 subprocesses instead of 3-4 sequential calls)
    let (bg_res, scheme_res) = std::thread::scope(|s| {
        let h_bg = s.spawn(|| {
            let mut cmd = Command::new("gsettings");
            cmd.args(["list-recursively", "org.gnome.desktop.background"]);
            run_command_with_timeout(&mut cmd, DE_CMD_TIMEOUT)
        });
        let h_scheme = s.spawn(|| {
            let mut cmd = Command::new("gsettings");
            cmd.args(["get", "org.gnome.desktop.interface", "color-scheme"]);
            run_command_with_timeout(&mut cmd, DE_CMD_TIMEOUT)
        });
        (h_bg.join().ok(), h_scheme.join().ok())
    });

    // Short-circuit immediately when `gsettings` binary is missing to avoid 3 redundant failed spawns
    if matches!(
        bg_res.as_ref(),
        Some(Err(e)) if e.kind() == std::io::ErrorKind::NotFound
    ) {
        return DetailedQueryResult {
            monitors: None,
            raw_output: None,
            error: Some("gsettings binary not found in PATH".into()),
        };
    }

    let bg_out = bg_res.and_then(std::result::Result::ok);
    let scheme_out = scheme_res.and_then(std::result::Result::ok);

    let bg_stdout = bg_out
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    let bg_map = bg_stdout
        .as_deref()
        .map(parse_gsettings_background_list)
        .unwrap_or_default();

    let mut raw_lines = Vec::new();
    let pic_opt_val = bg_map.get("picture-options").copied();
    let resolved_pic_opt = pic_opt_val.map(str::to_string).or_else(|| {
        let mut pic_cmd = Command::new("gsettings");
        pic_cmd.args(["get", "org.gnome.desktop.background", "picture-options"]);
        let out = run_command_with_timeout(&mut pic_cmd, DE_CMD_TIMEOUT).ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
    });
    if let Some(ref val) = resolved_pic_opt {
        raw_lines.push(format!("picture-options: {val}"));
    }

    let scheme_val = scheme_out
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    if let Some(ref val) = scheme_val {
        raw_lines.push(format!("color-scheme: {val}"));
    }
    if let Some(&val) = bg_map.get("picture-uri-dark") {
        raw_lines.push(format!("picture-uri-dark: {val}"));
    }
    if let Some(&val) = bg_map.get("picture-uri") {
        raw_lines.push(format!("picture-uri: {val}"));
    }

    let raw_output = (!raw_lines.is_empty()).then(|| raw_lines.join("\n"));

    // 0. Check if wallpaper rendering is completely disabled (picture-options == 'none')
    if resolved_pic_opt
        .as_deref()
        .is_some_and(|v| v.trim_matches(|c| c == '\'' || c == '"') == "none")
    {
        return DetailedQueryResult {
            monitors: None,
            raw_output,
            error: Some("GNOME wallpaper rendering is disabled (picture-options is 'none')".into()),
        };
    }

    // 1. Detect light vs dark preference
    let is_dark = scheme_val
        .as_deref()
        .is_some_and(|v| v.contains("prefer-dark"));

    let (primary_key, secondary_key) = if is_dark {
        ("picture-uri-dark", "picture-uri")
    } else {
        ("picture-uri", "picture-uri-dark")
    };

    let is_supported = |p: &Path| {
        p.extension().and_then(|e| e.to_str()).is_some_and(|ext| {
            ext.eq_ignore_ascii_case("png")
                || ext.eq_ignore_ascii_case("jpg")
                || ext.eq_ignore_ascii_case("jpeg")
                || ext.eq_ignore_ascii_case("webp")
                || ext.eq_ignore_ascii_case("gif")
        })
    };

    let resolve_key = |key: &str| -> Option<PathBuf> {
        if let Some(&val) = bg_map.get(key) {
            parse_gnome_uri(val)
        } else {
            query_gsettings_key(key)
        }
    };

    // 2. Query primary key
    if let Some(path) = resolve_key(primary_key)
        && path.is_file()
        && is_supported(&path)
    {
        let mut outputs = HashMap::new();
        outputs.insert("default".to_string(), path);
        return DetailedQueryResult {
            monitors: Some(MonitorWallpapers { outputs }),
            raw_output,
            error: None,
        };
    }

    // 3. Fallback to secondary key
    if let Some(path) = resolve_key(secondary_key)
        && path.is_file()
        && is_supported(&path)
    {
        let mut outputs = HashMap::new();
        outputs.insert("default".to_string(), path);
        return DetailedQueryResult {
            monitors: Some(MonitorWallpapers { outputs }),
            raw_output,
            error: None,
        };
    }

    DetailedQueryResult {
        monitors: None,
        raw_output,
        error: Some(
            crate::i18n::current()
                .err
                .wallpaper
                .gnome_not_found
                .to_string(),
        ),
    }
}

/// Queries active wallpaper in GNOME desktop via `gsettings`.
pub fn query_gnome() -> Result<MonitorWallpapers> {
    let detail = query_gnome_detailed();
    detail.monitors.ok_or_else(|| {
        TermonetError::WallpaperNotFound(detail.error.unwrap_or_else(|| {
            crate::i18n::current()
                .err
                .wallpaper
                .gnome_not_found
                .to_string()
        }))
    })
}

fn query_gsettings_key(key: &str) -> Option<PathBuf> {
    let mut cmd = Command::new("gsettings");
    cmd.args(["get", "org.gnome.desktop.background", key]);
    let output = run_command_with_timeout(&mut cmd, DE_CMD_TIMEOUT).ok()?;

    if !output.status.success() {
        return None;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_gnome_uri(&stdout)
}

/// Parses KDE Plasma desktop containment configurations from `plasma-org.kde.plasma.desktop-appletsrc`.
///
/// Rules:
/// - Only inspects containments where `plugin=org.kde.desktopcontainment`.
/// - Filters out disabled screens (`lastScreen=-1`, keeps `lastScreen >= 0`).
/// - Extracts `Image=` under `[Containments][ID][Wallpaper]...` or `General`.
/// - Explicitly aliases `lastScreen=0` to `"default"`.
#[must_use]
pub fn parse_kde_containments(content: &str) -> HashMap<String, PathBuf> {
    #[derive(Default)]
    struct ContainmentEntry {
        last_screen: Option<i32>,
        plugin: Option<String>,
        image: Option<String>,
    }

    let mut containments: BTreeMap<String, ContainmentEntry> = BTreeMap::new();
    let mut current_id: Option<String> = None;
    let mut in_wallpaper_sub: bool = false;
    let mut in_root_containment: bool = false;

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            let section = &trimmed[1..trimmed.len() - 1];
            if let Some(after) = section.strip_prefix("Containments][") {
                if let Some((id_str, rest)) = after.split_once(']') {
                    current_id = Some(id_str.to_string());
                    in_root_containment = rest.is_empty();
                    in_wallpaper_sub =
                        rest.starts_with("[Wallpaper]") || rest.contains("][Wallpaper]");
                } else {
                    current_id = Some(after.to_string());
                    in_root_containment = true;
                    in_wallpaper_sub = false;
                }
            } else {
                current_id = None;
                in_root_containment = false;
                in_wallpaper_sub = false;
            }
            continue;
        }

        let Some(ref id) = current_id else {
            continue;
        };

        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim();
            let val = v.trim();
            let entry = containments.entry(id.clone()).or_default();

            if in_root_containment {
                if key == "lastScreen" {
                    entry.last_screen = val.parse::<i32>().ok();
                } else if key == "plugin" {
                    entry.plugin = Some(val.to_string());
                }
            } else if in_wallpaper_sub && key == "Image" {
                entry.image = Some(val.to_string());
            }
        }
    }

    let mut result = HashMap::new();
    let mut primary_path = None;
    let mut lowest_screen: Option<(i32, PathBuf)> = None;

    for entry in containments.values() {
        if let Some(ref plug) = entry.plugin
            && (plug.contains("desktopcontainment")
                || plug.contains("plasma.folder")
                || (!plug.contains("panel") && !plug.contains("dock")))
            && let Some(screen) = entry.last_screen
            && screen >= 0
            && let Some(ref img_str) = entry.image
            && let Some(path) = sanitize_wallpaper_path(img_str)
        {
            let screen_key = screen.to_string();
            if screen == 0 {
                primary_path = Some(path.clone());
            } else if lowest_screen
                .as_ref()
                .is_none_or(|(best_s, _)| screen < *best_s)
            {
                lowest_screen = Some((screen, path.clone()));
            }
            result.insert(screen_key, path);
        }
    }

    if let Some(pri) = primary_path {
        result.insert("default".to_string(), pri);
    } else if let Some((_, first_path)) = lowest_screen {
        result.insert("default".to_string(), first_path);
    }

    result
}

/// Resolves a KDE Plasma theme package directory (e.g. `/usr/share/wallpapers/Next/`)
/// to a physical image file inside `contents/images/` or `contents/images_dark/`.
#[must_use]
pub fn resolve_kde_theme_package(theme_dir: &Path, is_dark: bool) -> Option<PathBuf> {
    if !theme_dir.is_dir() {
        return None;
    }

    let candidates = if is_dark {
        [
            theme_dir.join("contents/images_dark"),
            theme_dir.join("contents/images"),
        ]
    } else {
        [
            theme_dir.join("contents/images"),
            theme_dir.join("contents/images_dark"),
        ]
    };

    for dir in candidates {
        if !dir.is_dir() {
            continue;
        }

        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };

        let best = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_file()
                    && p.extension().is_some_and(|ext| {
                        let e = ext.to_string_lossy();
                        e.eq_ignore_ascii_case("png")
                            || e.eq_ignore_ascii_case("jpg")
                            || e.eq_ignore_ascii_case("jpeg")
                            || e.eq_ignore_ascii_case("webp")
                    })
            })
            .max_by(|a, b| {
                parse_resolution(a)
                    .cmp(&parse_resolution(b))
                    .then_with(|| a.file_name().cmp(&b.file_name()))
            });

        if best.is_some() {
            return best;
        }
    }

    None
}

fn parse_resolution(p: &Path) -> u64 {
    let stem = p.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
    if let Some((w, h)) = stem.split_once('x')
        && let (Ok(width), Ok(height)) = (w.parse::<u64>(), h.parse::<u64>())
    {
        return width.saturating_mul(height);
    }
    0
}

/// Returns candidate paths for KDE Plasma's `plasma-org.kde.plasma.desktop-appletsrc`.
pub(crate) fn kde_config_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(config_dir) = non_empty_env_path("XDG_CONFIG_HOME") {
        candidates.push(config_dir.join("plasma-org.kde.plasma.desktop-appletsrc"));
    }
    if let Some(home) = AppPaths::home_dir() {
        candidates.push(home.join(".config/plasma-org.kde.plasma.desktop-appletsrc"));
    }
    candidates
}

/// Queries active wallpaper in KDE Plasma via config parsing.
pub fn query_kde() -> Result<MonitorWallpapers> {
    let candidates = kde_config_candidates();

    // Resolve dark/light preference lazily only if a KDE wallpaper resolves to a theme package directory
    let mut cached_is_dark: Option<bool> = None;

    for path in candidates {
        if path.exists()
            && let Ok(content) = std::fs::read_to_string(&path)
        {
            let parsed = parse_kde_containments(&content);
            if !parsed.is_empty() {
                let mut resolved_outputs = HashMap::new();
                for (mon, mut wall_path) in parsed {
                    if !wall_path.exists() && !wall_path.is_absolute() {
                        let sys_path = Path::new("/usr/share/wallpapers").join(&wall_path);
                        if sys_path.exists() {
                            wall_path = sys_path;
                        } else if let Some(home) = AppPaths::home_dir() {
                            let user_path = home.join(".local/share/wallpapers").join(&wall_path);
                            if user_path.exists() {
                                wall_path = user_path;
                            }
                        }
                    }
                    if wall_path.is_dir() {
                        let dark = *cached_is_dark.get_or_insert_with(is_system_dark);
                        if let Some(img) = resolve_kde_theme_package(&wall_path, dark) {
                            wall_path = img;
                        }
                    }
                    if wall_path.is_file() {
                        resolved_outputs.insert(mon, wall_path);
                    }
                }
                if !resolved_outputs.is_empty() {
                    return Ok(MonitorWallpapers {
                        outputs: resolved_outputs,
                    });
                }
            }
        }
    }

    Err(TermonetError::WallpaperNotFound(
        crate::i18n::current()
            .err
            .wallpaper
            .kde_not_found
            .to_string(),
    ))
}

#[cfg(test)]
#[path = "de_test.rs"]
mod tests;
