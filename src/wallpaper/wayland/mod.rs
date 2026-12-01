//! Wallpaper query implementations for Wayland compositors and daemons.

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::error::{Result, TermonetError};
use crate::process::run_command_with_timeout;
use crate::wallpaper::monitor::MonitorWallpapers;
use crate::wallpaper::path::{
    clean_wallpaper_path, sanitize_wallpaper_path, validate_wallpaper_path,
};

const WAYLAND_CMD_TIMEOUT: Duration = Duration::from_millis(1500);
const MAX_HYPRPAPER_SOCK_BYTES: usize = 64 * 1024;

pub(crate) fn read_hyprpaper_socket_response(stream: &mut UnixStream) -> Vec<u8> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    while buf.len() < MAX_HYPRPAPER_SOCK_BYTES {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let take = n.min(MAX_HYPRPAPER_SOCK_BYTES - buf.len());
                buf.extend_from_slice(&chunk[..take]);
                if buf.ends_with(b"\n") {
                    break;
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    buf
}

fn retain_existing(mut map: HashMap<String, PathBuf>) -> HashMap<String, PathBuf> {
    map.retain(|_, p| validate_wallpaper_path(p));
    map
}

fn parse_awww_cache_bytes(bytes: &[u8]) -> Option<PathBuf> {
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

/// Queries active wallpapers from `awww` or `swww` CLI or disk cache.
/// Prioritizes the modern `awww` binary, falling back to `swww` and finally inspecting cache directories.
pub fn query_awww_or_swww() -> Result<MonitorWallpapers> {
    // 1. Try awww query CLI (with --all to capture all namespaces)
    let mut awww_cmd = Command::new("awww");
    awww_cmd.args(["query", "--all"]);
    if let Ok(output) = run_command_with_timeout(&mut awww_cmd, WAYLAND_CMD_TIMEOUT)
        && output.status.success()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let parsed = retain_existing(parse_awww_or_swww_output(&stdout));
        if !parsed.is_empty() {
            return Ok(MonitorWallpapers { outputs: parsed });
        }
    }

    // 2. Try swww query fallback CLI
    let mut swww_cmd = Command::new("swww");
    swww_cmd.arg("query");
    if let Ok(output) = run_command_with_timeout(&mut swww_cmd, WAYLAND_CMD_TIMEOUT)
        && output.status.success()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let parsed = retain_existing(parse_awww_or_swww_output(&stdout));
        if !parsed.is_empty() {
            return Ok(MonitorWallpapers { outputs: parsed });
        }
    }

    // 3. Fallback: inspect disk cache in $XDG_CACHE_HOME / ~/.cache only if runtime socket/dir exists
    let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from);
    let daemon_running = runtime_dir.as_ref().is_some_and(|rt| {
        rt.join("awww.sock").exists()
            || rt.join("swww.sock").exists()
            || rt.join("swww").is_dir()
            || rt.join("awww").is_dir()
    });
    if daemon_running && let Ok(cached) = query_awww_or_swww_cache() {
        return Ok(cached);
    }

    Err(TermonetError::WallpaperNotFound(
        "No active awww or swww wallpaper detected (checked awww query, swww query, and cache)"
            .into(),
    ))
}

/// Fallback: scans `$XDG_CACHE_HOME/{awww,swww}` and `~/.cache/{awww,swww}` for cached active outputs.
pub fn query_awww_or_swww_cache() -> Result<MonitorWallpapers> {
    let mut cache_dirs = Vec::new();
    if let Some(xdg_cache) = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from) {
        cache_dirs.push(xdg_cache.join("awww"));
        cache_dirs.push(xdg_cache.join("swww"));
    }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        cache_dirs.push(home.join(".cache/awww"));
        cache_dirs.push(home.join(".cache/swww"));
    }
    if cache_dirs.is_empty() {
        return Err(TermonetError::WallpaperNotFound(
            "Neither XDG_CACHE_HOME nor HOME directory is set".into(),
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
                        if let Ok(bytes) = std::fs::read(sub.path())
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
                    && let Ok(bytes) = std::fs::read(&p)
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
        "No active awww/swww wallpapers found in cache".into(),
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
        if trimmed.is_empty() || (trimmed.len() >= 5 && trimmed[..5].eq_ignore_ascii_case("error"))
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
            } else {
                // Short or comma-separated format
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
            let parts: Vec<&str> = prefix.split(':').map(str::trim).collect();
            let is_geometry = parts.get(1).is_some_and(|p| {
                p.contains(',')
                    || p.contains("scale")
                    || (p.contains('x')
                        && p.split('x')
                            .all(|s| s.trim().chars().any(|c| c.is_ascii_digit())))
            });
            if parts.len() >= 3 && !is_geometry && !parts[1].is_empty() {
                (false, parts[1].to_string())
            } else if let Some(first) = parts.first()
                && !first.is_empty()
            {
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

/// Queries active wallpapers from `hyprpaper` via UNIX IPC socket, `hyprctl`, or static config.
pub fn query_hyprpaper() -> Result<MonitorWallpapers> {
    // 1. Try direct Unix domain socket IPC if HYPRLAND_INSTANCE_SIGNATURE is set
    if let Some(signature) = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE") {
        let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                use std::os::unix::fs::MetadataExt;
                let uid = std::fs::metadata("/proc/self")
                    .map(|m| m.uid())
                    .unwrap_or(1000);
                PathBuf::from(format!("/run/user/{}", uid))
            });
        let socket_path = runtime_dir
            .join("hypr")
            .join(signature)
            .join(".hyprpaper.sock");

        if socket_path.exists()
            && let Ok(mut stream) = UnixStream::connect(&socket_path)
        {
            let _ = stream.set_read_timeout(Some(Duration::from_millis(150)));
            let _ = stream.set_write_timeout(Some(Duration::from_millis(150)));
            if stream.write_all(b"listactive\n").is_ok() {
                let raw_bytes = read_hyprpaper_socket_response(&mut stream);
                if !raw_bytes.is_empty() {
                    let response = String::from_utf8_lossy(&raw_bytes);
                    let parsed = retain_existing(parse_hyprpaper_active_output(&response));
                    if !parsed.is_empty() {
                        return Ok(MonitorWallpapers { outputs: parsed });
                    }
                }
            }
        }
    }

    // 2. Try hyprctl hyprpaper listactive CLI
    let mut hypr_cmd = Command::new("hyprctl");
    hypr_cmd.args(["hyprpaper", "listactive"]);
    if let Ok(output) = run_command_with_timeout(&mut hypr_cmd, WAYLAND_CMD_TIMEOUT)
        && output.status.success()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let parsed = retain_existing(parse_hyprpaper_active_output(&stdout));
        if !parsed.is_empty() {
            return Ok(MonitorWallpapers { outputs: parsed });
        }
    }

    // 3. Fallback: Parse $XDG_CONFIG_HOME/hypr/hyprpaper.conf or ~/.config/hypr/hyprpaper.conf
    let mut conf_candidates = Vec::new();
    if let Some(xdg_cfg) = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from) {
        conf_candidates.push(xdg_cfg.join("hypr/hyprpaper.conf"));
    }
    if let Some(h) = std::env::var_os("HOME").map(PathBuf::from) {
        conf_candidates.push(h.join(".config/hypr/hyprpaper.conf"));
    }
    for conf_path in conf_candidates {
        if conf_path.is_file()
            && let Ok(content) = std::fs::read_to_string(&conf_path)
        {
            let parsed = retain_existing(parse_hyprpaper_conf(&content));
            if !parsed.is_empty() {
                return Ok(MonitorWallpapers { outputs: parsed });
            }
        }
    }

    Err(TermonetError::WallpaperNotFound(
        "No active hyprpaper wallpaper detected (socket, hyprctl, and hyprpaper.conf failed)"
            .into(),
    ))
}

/// Parses output from `hyprpaper` IPC / `hyprctl hyprpaper listactive`.
/// Expected formats:
/// - `DP-1 = /home/user/Pictures/wallpaper.png`
/// - `eDP-1 = /home/user/Pictures/wallpaper.png (scale: 1.0)`
/// - `/home/user/Pictures/wallpaper.png`
#[must_use]
pub fn parse_hyprpaper_active_output(raw: &str) -> HashMap<String, PathBuf> {
    let mut map = HashMap::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || (trimmed.len() >= 5 && trimmed[..5].eq_ignore_ascii_case("error"))
            || (trimmed.len() >= 2 && trimmed[..2].eq_ignore_ascii_case("ok"))
        {
            continue;
        }

        if let Some((mon, path_part)) = trimmed
            .split_once('=')
            .or_else(|| trimmed.split_once(':').filter(|(m, _)| !m.contains('/')))
        {
            let mon = mon.trim();
            if let Some(path) = sanitize_wallpaper_path(path_part) {
                map.insert(mon.to_string(), path);
            }
        } else if let Some(path) = sanitize_wallpaper_path(trimmed) {
            map.insert("default".to_string(), path);
        }
    }
    map
}

fn strip_hypr_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b == b'#' && (idx == 0 || bytes[idx - 1].is_ascii_whitespace()) {
            return &line[..idx];
        }
    }
    line
}

/// Parses static wallpaper declarations from `hyprpaper.conf`.
/// Supports:
/// - Single-line legacy syntax: `wallpaper = DP-1,/path` or `wallpaper = ,/path`
/// - Modern block syntax: `wallpaper { monitor = DP-1 \n path = /path }` (including single-line blocks)
///
/// Ignores `preload = ...` and comments starting with `#`.
#[must_use]
pub fn parse_hyprpaper_conf(content: &str) -> HashMap<String, PathBuf> {
    let mut map = HashMap::new();
    let mut in_wallpaper_block = false;
    let mut current_block_monitor: Option<String> = None;
    let mut current_block_path: Option<String> = None;

    let flush_block = |map: &mut HashMap<String, PathBuf>,
                       mon: &mut Option<String>,
                       path: &mut Option<String>| {
        if let Some(path_str) = path.take() {
            let m = mon.take().unwrap_or_else(|| "default".to_string());
            let key = if m.is_empty() {
                "default".to_string()
            } else {
                m
            };
            if let Some(p) = sanitize_wallpaper_path(&path_str) {
                map.insert(key, p);
            }
        } else {
            mon.take();
        }
    };

    for line in content.lines() {
        let trimmed = strip_hypr_comment(line).trim();
        if trimmed.is_empty() {
            continue;
        }

        if !in_wallpaper_block
            && trimmed.starts_with("wallpaper")
            && let Some((_, after_brace)) = trimmed.split_once('{')
        {
            in_wallpaper_block = true;
            current_block_monitor = None;
            current_block_path = None;
            let rest = after_brace.trim();
            if !rest.is_empty() {
                let (inner, closed) = if let Some((before_close, _)) = rest.split_once('}') {
                    (before_close, true)
                } else {
                    (rest, false)
                };
                for part in inner.split(';') {
                    if let Some((k, v)) = part.trim().split_once('=') {
                        let k = k.trim();
                        let v = v.trim();
                        if k == "monitor" {
                            current_block_monitor = Some(v.to_string());
                        } else if k == "path" {
                            current_block_path = Some(v.to_string());
                        }
                    }
                }
                if closed {
                    in_wallpaper_block = false;
                    flush_block(
                        &mut map,
                        &mut current_block_monitor,
                        &mut current_block_path,
                    );
                }
            }
            continue;
        }

        if in_wallpaper_block {
            let (inner, closed) = if let Some((before_close, _)) = trimmed.split_once('}') {
                (before_close.trim(), true)
            } else {
                (trimmed, false)
            };
            for part in inner.split(';') {
                if let Some((k, v)) = part.trim().split_once('=') {
                    let k = k.trim();
                    let v = v.trim();
                    if k == "monitor" {
                        current_block_monitor = Some(v.to_string());
                    } else if k == "path" {
                        current_block_path = Some(v.to_string());
                    }
                }
            }
            if closed {
                in_wallpaper_block = false;
                flush_block(
                    &mut map,
                    &mut current_block_monitor,
                    &mut current_block_path,
                );
            }
            continue;
        }

        if let Some(rest) = trimmed.strip_prefix("wallpaper") {
            let rest = rest.trim();
            if let Some(after_eq) = rest.strip_prefix('=') {
                let after_eq = after_eq.trim();
                let (mon, path_str) = if let Some((m, p)) = after_eq.split_once(',') {
                    (m.trim(), p)
                } else {
                    ("default", after_eq)
                };
                let key = if mon.is_empty() {
                    "default".to_string()
                } else {
                    mon.to_string()
                };
                if let Some(path) = sanitize_wallpaper_path(path_str) {
                    map.insert(key, path);
                }
            }
        }
    }
    map
}

/// Queries active wallpapers from `swaybg` by inspecting process commandline args in `/proc`.
pub fn query_swaybg() -> Result<MonitorWallpapers> {
    query_swaybg_from_proc(Path::new("/proc"))
}

/// Helper function to inspect a custom `/proc` directory (facilitates mock unit testing).
pub fn query_swaybg_from_proc(proc_root: &Path) -> Result<MonitorWallpapers> {
    use std::os::unix::fs::MetadataExt;

    let entries = std::fs::read_dir(proc_root).map_err(|e| {
        TermonetError::WallpaperNotFound(format!("Failed to read {}: {e}", proc_root.display()))
    })?;

    let current_uid = std::fs::metadata("/proc/self")
        .map(|m| m.uid())
        .unwrap_or(1000);

    let mut outputs = HashMap::new();

    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }

        // Verify process UID ownership matches current user
        if let Ok(meta) = entry.metadata()
            && meta.uid() != current_uid
        {
            continue;
        }

        let cmdline_path = entry.path().join("cmdline");
        let Ok(cmdline_bytes) = std::fs::read(&cmdline_path) else {
            continue;
        };

        if cmdline_bytes.is_empty() {
            continue;
        }

        // Fast-path rejection: check if the binary is swaybg or path ends with /swaybg
        let first_arg = cmdline_bytes.split(|&b| b == 0).next().unwrap_or(&[]);
        if !(first_arg == b"swaybg" || first_arg.ends_with(b"/swaybg")) {
            continue;
        }

        let args: Vec<String> = cmdline_bytes
            .split(|&b| b == 0)
            .filter(|slice| !slice.is_empty())
            .map(|slice| String::from_utf8_lossy(slice).trim().to_string())
            .collect();

        if args.is_empty() {
            continue;
        }

        let exec = &args[0];
        if exec == "swaybg" || exec.ends_with("/swaybg") {
            let proc_outputs = parse_swaybg_args(&args[1..]);
            for (mon, path) in proc_outputs {
                outputs.insert(mon, path);
            }
        }
    }

    let outputs = retain_existing(outputs);
    if outputs.is_empty() {
        Err(TermonetError::WallpaperNotFound(
            "No active swaybg process found in proc".into(),
        ))
    } else {
        Ok(MonitorWallpapers { outputs })
    }
}

/// Parses CLI arguments passed to `swaybg`.
/// Handles `-o <output> -i <path>`, `--output=<output> --image=<path>`, and `-i <path>`.
/// Ignores color arguments (`-c`, `--color`, `--color=...`).
#[must_use]
pub fn parse_swaybg_args(args: &[String]) -> HashMap<String, PathBuf> {
    let mut outputs = HashMap::new();
    let mut current_output = None;
    let mut i = 0;

    while i < args.len() {
        let arg = &args[i];
        if let Some(val) = arg.strip_prefix("--output=") {
            let mon = val.trim();
            current_output = Some(if mon == "*" {
                "default".to_string()
            } else {
                mon.to_string()
            });
        } else if arg == "-o" || arg == "--output" {
            if i + 1 < args.len() {
                let mon = args[i + 1].trim();
                current_output = Some(if mon == "*" {
                    "default".to_string()
                } else {
                    mon.to_string()
                });
                i += 1;
            }
        } else if let Some(val) = arg.strip_prefix("--image=") {
            if let Some(img_path) = sanitize_wallpaper_path(val) {
                let mon = current_output
                    .take()
                    .unwrap_or_else(|| "default".to_string());
                outputs.insert(mon, img_path);
            }
        } else if arg == "-i" || arg == "--image" {
            if i + 1 < args.len() {
                if let Some(img_path) = sanitize_wallpaper_path(&args[i + 1]) {
                    let mon = current_output
                        .take()
                        .unwrap_or_else(|| "default".to_string());
                    outputs.insert(mon, img_path);
                }
                i += 1;
            }
        } else if (arg == "-c" || arg == "--color") && i + 1 < args.len() {
            i += 1;
        }
        i += 1;
    }

    outputs
}

/// Parses output from `wpaperctl all-wallpapers`.
/// Format: `MONITOR: /path/to/wallpaper`
#[must_use]
pub fn parse_wpaperctl_output(raw: &str) -> HashMap<String, PathBuf> {
    let mut map = HashMap::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.to_lowercase().starts_with("error") {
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
    let mut candidates = Vec::new();
    if let Some(state_dir) = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from) {
        candidates.push(state_dir.join("wpaperd/wallpapers"));
    }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        candidates.push(home.join(".local/state/wpaperd/wallpapers"));
        candidates.push(home.join(".cache/wpaperd"));
    }

    for dir in candidates {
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

#[cfg(test)]
mod tests;
