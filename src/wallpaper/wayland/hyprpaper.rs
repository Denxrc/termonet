//! Wallpaper query and config/IPC parsers for `hyprpaper`.

use std::collections::HashMap;
use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use crate::config::AppPaths;
use crate::error::{Result, TermonetError};
use crate::process::run_command_with_timeout;
use crate::wallpaper::monitor::MonitorWallpapers;
use crate::wallpaper::path::sanitize_wallpaper_path;
use crate::wallpaper::provider::DetailedQueryResult;
use crate::wallpaper::{non_empty_env_path, runtime_dir_or_fallback};

use super::{WAYLAND_CMD_TIMEOUT, retain_existing};

const MAX_HYPRPAPER_SOCK_BYTES: usize = 64 * 1024;
const FOLLOWUP_DRAIN_TIMEOUT: Duration = Duration::from_millis(25);

pub(crate) fn read_hyprpaper_socket_response(stream: &mut UnixStream) -> Vec<u8> {
    let orig_timeout = stream.read_timeout().ok().flatten();
    let mut short_timeout_applied = false;
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    while buf.len() < MAX_HYPRPAPER_SOCK_BYTES {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                let take = n.min(MAX_HYPRPAPER_SOCK_BYTES - buf.len());
                buf.extend_from_slice(&chunk[..take]);
                if buf.ends_with(b"\n") && !short_timeout_applied {
                    short_timeout_applied = true;
                    if orig_timeout.is_none_or(|t| t > FOLLOWUP_DRAIN_TIMEOUT) {
                        let _ = stream.set_read_timeout(Some(FOLLOWUP_DRAIN_TIMEOUT));
                    }
                }
            }
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    if short_timeout_applied {
        let _ = stream.set_read_timeout(orig_timeout);
    }
    buf
}

pub(crate) fn hyprpaper_socket_path() -> Option<PathBuf> {
    let signature = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").filter(|v| !v.is_empty())?;
    let runtime_dir = runtime_dir_or_fallback();
    Some(
        runtime_dir
            .join("hypr")
            .join(signature)
            .join(".hyprpaper.sock"),
    )
}

pub(crate) fn hyprpaper_conf_candidates() -> Vec<PathBuf> {
    let mut conf_candidates = Vec::new();
    if let Some(xdg_cfg) = non_empty_env_path("XDG_CONFIG_HOME") {
        conf_candidates.push(xdg_cfg.join("hypr/hyprpaper.conf"));
    }
    if let Some(h) = AppPaths::home_dir() {
        conf_candidates.push(h.join(".config/hypr/hyprpaper.conf"));
    }
    conf_candidates
}

/// Queries active wallpapers from `hyprpaper` via socket IPC, `hyprctl`, or config with diagnostics.
pub(crate) fn query_hyprpaper_detailed() -> DetailedQueryResult {
    let mut raw = None;
    let mut error = None;
    let mut resolved = None;

    // 1. Try direct Unix domain socket IPC if HYPRLAND_INSTANCE_SIGNATURE is set
    if let Some(socket_path) = hyprpaper_socket_path()
        && socket_path.exists()
        && let Ok(mut stream) = UnixStream::connect(&socket_path)
    {
        let _ = stream.set_read_timeout(Some(Duration::from_millis(150)));
        let _ = stream.set_write_timeout(Some(Duration::from_millis(150)));
        if stream.write_all(b"listactive\n").is_ok() {
            let raw_bytes = read_hyprpaper_socket_response(&mut stream);
            if !raw_bytes.is_empty() {
                let response = String::from_utf8_lossy(&raw_bytes);
                raw = Some(format!(
                    "Socket {}:\n{}",
                    socket_path.display(),
                    response.trim()
                ));
                let parsed = retain_existing(parse_hyprpaper_active_output(&response));
                if !parsed.is_empty() {
                    resolved = Some(MonitorWallpapers { outputs: parsed });
                }
            }
        }
    }

    // 2. Try hyprctl hyprpaper listactive CLI
    if resolved.is_none() {
        let mut hypr_cmd = Command::new("hyprctl");
        hypr_cmd.args(["hyprpaper", "listactive"]);
        if let Ok(output) = run_command_with_timeout(&mut hypr_cmd, WAYLAND_CMD_TIMEOUT) {
            let stdout = String::from_utf8_lossy(&output.stdout);
            raw = Some(format!(
                "Command 'hyprctl hyprpaper listactive':\n{}",
                stdout.trim()
            ));
            if output.status.success() {
                let parsed = retain_existing(parse_hyprpaper_active_output(&stdout));
                if !parsed.is_empty() {
                    resolved = Some(MonitorWallpapers { outputs: parsed });
                }
            } else {
                error = Some(String::from_utf8_lossy(&output.stderr).to_string());
            }
        }
    }

    // 3. Fallback: Parse $XDG_CONFIG_HOME/hypr/hyprpaper.conf or ~/.config/hypr/hyprpaper.conf
    if resolved.is_none() {
        for conf_path in hyprpaper_conf_candidates() {
            if conf_path.is_file()
                && let Ok(content) = std::fs::read_to_string(&conf_path)
            {
                let parsed = retain_existing(parse_hyprpaper_conf(&content));
                if !parsed.is_empty() {
                    raw = Some(format!(
                        "File {} ({} lines)",
                        conf_path.display(),
                        content.lines().count()
                    ));
                    resolved = Some(MonitorWallpapers { outputs: parsed });
                    error = None;
                    break;
                }
            }
        }
    }

    DetailedQueryResult {
        monitors: resolved,
        raw_output: raw,
        error,
    }
}

/// Queries active wallpapers from `hyprpaper` via UNIX IPC socket, `hyprctl`, or static config.
pub fn query_hyprpaper() -> Result<MonitorWallpapers> {
    query_hyprpaper_detailed().monitors.ok_or_else(|| {
        TermonetError::WallpaperNotFound(
            crate::i18n::current()
                .err
                .wallpaper
                .hyprpaper_not_found
                .to_string(),
        )
    })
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
            || trimmed
                .get(..5)
                .is_some_and(|p| p.eq_ignore_ascii_case("error"))
            || trimmed.eq_ignore_ascii_case("ok")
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
