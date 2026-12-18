//! Wallpaper query, GNU `getopt_long` parser, `mpv` JSON IPC, and `/proc/<pid>/fd` resolver for `mpvpaper`.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::error::{Result, TermonetError};
use crate::wallpaper::monitor::MonitorWallpapers;
use crate::wallpaper::path::{
    is_playlist_extension, is_supported_wallpaper_extension, resolve_wallpaper_path_with_base,
    sanitize_wallpaper_path_with_base,
};

use super::retain_existing;

const MAX_FD_ENTRIES: usize = 4096;
const MAX_IPC_RESPONSE_BYTES: usize = 64 * 1024;
const IPC_TOTAL_TIMEOUT: Duration = Duration::from_millis(150);
const IPC_IO_TIMEOUT: Duration = Duration::from_millis(40);

/// Parsed command-line arguments from a running `mpvpaper` process.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MpvpaperParsedArgs {
    pub monitors: Vec<String>,
    pub target: Option<String>,
    pub playlist: Option<String>,
    pub ipc_socket: Option<String>,
    pub is_help_only: bool,
}

/// Non-fatal diagnostic note explaining why an `mpvpaper` process yielded no local wallpaper.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MpvpaperDiagnosticNote {
    NetworkUri(String),
    ClosedFdOrEmptyDir(String),
}

impl std::fmt::Display for MpvpaperDiagnosticNote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NetworkUri(uri) => write!(
                f,
                "mpvpaper network/virtual URI ignored (local file required): {uri}"
            ),
            Self::ClosedFdOrEmptyDir(path) => write!(
                f,
                "mpvpaper target '{path}' has no open local media file descriptor in /proc/<pid>/fd and no responsive input-ipc-server"
            ),
        }
    }
}

fn expand_monitor_spec(raw: &str) -> Vec<String> {
    raw.split_whitespace()
        .filter(|s| !s.is_empty())
        .map(|s| {
            if s == "*" || s.eq_ignore_ascii_case("all") {
                "default".to_string()
            } else {
                s.to_string()
            }
        })
        .collect()
}

/// Checks whether a target path or URI is a remote/virtual stream rather than a local filesystem path.
#[must_use]
pub fn is_network_or_virtual_uri(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed == "-" {
        return true;
    }
    if let Some((scheme, _)) = trimmed.split_once("://") {
        let valid_scheme = !scheme.is_empty()
            && scheme
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'));
        if valid_scheme {
            return !scheme.eq_ignore_ascii_case("file");
        }
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.starts_with("ytdl:") || lower.starts_with("magnet:")
}

fn strip_file_scheme(raw: &str) -> &str {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed.strip_prefix("file://localhost") {
        rest
    } else if let Some(rest) = trimmed.strip_prefix("file://") {
        rest
    } else {
        trimmed
    }
}

fn tokenize_shell_words(raw: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    let mut escape = false;

    for ch in raw.chars() {
        if escape {
            current.push(ch);
            in_token = true;
            escape = false;
            continue;
        }
        match quote {
            Some('\'') => {
                if ch == '\'' {
                    quote = None;
                } else {
                    current.push(ch);
                }
                in_token = true;
            }
            Some('"') => {
                if ch == '"' {
                    quote = None;
                } else if ch == '\\' {
                    escape = true;
                } else {
                    current.push(ch);
                }
                in_token = true;
            }
            None => {
                if ch.is_whitespace() {
                    if in_token {
                        tokens.push(std::mem::take(&mut current));
                        in_token = false;
                    }
                } else if ch == '\\' {
                    escape = true;
                    in_token = true;
                } else if ch == '\'' || ch == '"' {
                    quote = Some(ch);
                    in_token = true;
                } else {
                    current.push(ch);
                    in_token = true;
                }
            }
            _ => {}
        }
    }
    if escape {
        current.push('\\');
    }
    if in_token {
        tokens.push(current);
    }
    tokens
}

/// Extracts `--playlist` / `playlist` and `--input-ipc-server` / `input-ipc-server` from `-o` / `--mpv-options`.
#[must_use]
pub fn parse_mpv_options(raw: &str) -> (Option<String>, Option<String>) {
    let tokens = tokenize_shell_words(raw);
    let mut playlist = None;
    let mut ipc_socket = None;
    let mut i = 0;

    while i < tokens.len() {
        let key = tokens[i].strip_prefix("--").unwrap_or(&tokens[i]);
        if let Some(val) = key.strip_prefix("playlist=") {
            if !val.is_empty() {
                playlist = Some(val.to_string());
            }
        } else if key == "playlist" {
            if i + 1 < tokens.len() && !tokens[i + 1].is_empty() {
                playlist = Some(tokens[i + 1].clone());
                i += 1;
            }
        } else if let Some(val) = key.strip_prefix("input-ipc-server=") {
            if !val.is_empty() {
                ipc_socket = Some(val.to_string());
            }
        } else if key == "input-ipc-server" && i + 1 < tokens.len() && !tokens[i + 1].is_empty() {
            ipc_socket = Some(tokens[i + 1].clone());
            i += 1;
        }
        i += 1;
    }

    (playlist, ipc_socket)
}

/// Parses `mpvpaper` command-line arguments using GNU `getopt_long` permutation semantics
/// (`hdvfpsa:n:l:o:Z:` and corresponding long flags placed before, between, or after positionals).
#[must_use]
pub fn parse_mpvpaper_args(args: &[String]) -> MpvpaperParsedArgs {
    let mut parsed = MpvpaperParsedArgs::default();
    let mut positionals: Vec<String> = Vec::new();
    let mut stop_opts = false;
    let mut i = 0;

    let mut apply_mpv_opts = |raw: &str| {
        let (pl, ipc) = parse_mpv_options(raw);
        if pl.is_some() {
            parsed.playlist = pl;
        }
        if ipc.is_some() {
            parsed.ipc_socket = ipc;
        }
    };

    while i < args.len() {
        let arg = &args[i];
        if stop_opts || arg == "-" || !arg.starts_with('-') {
            positionals.push(arg.clone());
            i += 1;
            continue;
        }
        if arg == "--" {
            stop_opts = true;
            i += 1;
            continue;
        }

        if let Some(long_body) = arg.strip_prefix("--") {
            let (name, eq_val) = match long_body.split_once('=') {
                Some((k, v)) => (k, Some(v)),
                None => (long_body, None),
            };
            match name {
                "help" | "help-output" => parsed.is_help_only = true,
                "verbose" | "fork" | "auto-pause" | "auto-stop" => {}
                "auto-mode" | "slideshow" | "layer" => {
                    if eq_val.is_none() && i + 1 < args.len() {
                        i += 1;
                    }
                }
                "mpv-options" => {
                    if let Some(v) = eq_val {
                        apply_mpv_opts(v);
                    } else if i + 1 < args.len() {
                        i += 1;
                        apply_mpv_opts(&args[i]);
                    }
                }
                _ => {}
            }
            i += 1;
            continue;
        }

        // Short options cluster (e.g., `-fp`, `-fso "opts"`, `-oval`)
        let short_cluster = &arg[1..];
        let mut consumed_next = false;
        for (byte_idx, ch) in short_cluster.char_indices() {
            match ch {
                'h' | 'd' => parsed.is_help_only = true,
                'v' | 'f' | 'p' | 's' => {}
                'a' | 'n' | 'l' | 'o' | 'Z' => {
                    let tail = &short_cluster[byte_idx + ch.len_utf8()..];
                    let val = if !tail.is_empty() {
                        Some(tail.to_string())
                    } else if i + 1 < args.len() {
                        consumed_next = true;
                        Some(args[i + 1].clone())
                    } else {
                        None
                    };
                    if ch == 'o'
                        && let Some(raw_opts) = val
                    {
                        apply_mpv_opts(&raw_opts);
                    }
                    break;
                }
                _ => {}
            }
        }
        if consumed_next {
            i += 1;
        }
        i += 1;
    }

    if let Some(raw_mon) = positionals.first() {
        parsed.monitors = expand_monitor_spec(raw_mon);
    }
    if let Some(raw_target) = positionals.get(1) {
        parsed.target = Some(raw_target.clone());
    }
    parsed
}

fn query_mpv_ipc_path(socket_path: &Path) -> Option<String> {
    let mut stream = UnixStream::connect(socket_path).ok()?;
    let _ = stream.set_read_timeout(Some(IPC_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(IPC_IO_TIMEOUT));
    stream
        .write_all(b"{\"command\":[\"get_property\",\"path\"],\"request_id\":1}\n")
        .ok()?;
    let _ = stream.flush();

    let deadline = Instant::now() + IPC_TOTAL_TIMEOUT;
    let mut reader = BufReader::new(stream.take(MAX_IPC_RESPONSE_BYTES as u64));
    let mut line = String::new();

    while Instant::now() < deadline {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed)
                    && val.get("request_id").and_then(|id| id.as_i64()) == Some(1)
                {
                    if val.get("error").and_then(|e| e.as_str()) != Some("success") {
                        return None;
                    }
                    return val
                        .get("data")
                        .and_then(|d| d.as_str())
                        .map(|s| s.to_string())
                        .filter(|s| !s.is_empty());
                }
            }
            Err(err)
                if matches!(
                    err.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                continue;
            }
            Err(_) => break,
        }
    }

    None
}

fn scan_proc_fd_for_media(fd_dir: &Path, preferred_dir: Option<&Path>) -> Option<PathBuf> {
    let entries = std::fs::read_dir(fd_dir).ok()?;
    let mut fds: Vec<(u64, PathBuf)> = entries
        .take(MAX_FD_ENTRIES)
        .flatten()
        .filter_map(|entry| {
            let num = entry.file_name().to_string_lossy().parse::<u64>().ok()?;
            Some((num, entry.path()))
        })
        .collect();
    // Newer / higher file descriptors more reliably correspond to the active playback file.
    fds.sort_by_key(|a| std::cmp::Reverse(a.0));

    let preferred_canonical = preferred_dir.and_then(|d| std::fs::canonicalize(d).ok());
    let mut fallback: Option<PathBuf> = None;

    for (_num, fd_path) in fds {
        let Ok(target) = std::fs::read_link(&fd_path) else {
            continue;
        };
        let target_str = target.to_string_lossy();
        if !target_str.starts_with('/') || target_str.ends_with(" (deleted)") {
            continue;
        }
        if !target.is_file()
            || !is_supported_wallpaper_extension(&target)
            || is_playlist_extension(&target)
        {
            continue;
        }

        if let Some(pref_dir) = preferred_dir {
            let in_dir = target.starts_with(pref_dir)
                || preferred_canonical.as_ref().is_some_and(|canon| {
                    std::fs::canonicalize(&target)
                        .ok()
                        .is_some_and(|t_canon| t_canon.starts_with(canon))
                });
            if in_dir {
                return Some(target);
            }
        }
        if fallback.is_none() {
            fallback = Some(target);
        }
    }

    fallback
}

fn resolve_local_candidate(raw: &str, proc_cwd: Option<&Path>) -> Option<PathBuf> {
    let stripped = strip_file_scheme(raw);
    resolve_wallpaper_path_with_base(stripped, proc_cwd)
        .or_else(|| sanitize_wallpaper_path_with_base(stripped, proc_cwd))
}

/// Queries active wallpapers from `mpvpaper` by inspecting `/proc`, optional `mpv` IPC, and `/proc/<pid>/fd`.
pub fn query_mpvpaper() -> Result<MonitorWallpapers> {
    query_mpvpaper_from_proc(Path::new("/proc"))
}

/// Queries `mpvpaper` instances under a custom `proc_root` and returns structured errors on failure.
pub fn query_mpvpaper_from_proc(proc_root: &Path) -> Result<MonitorWallpapers> {
    let (found, notes) = query_mpvpaper_diagnostic_from_proc(proc_root);
    match found {
        Some(wallpapers) => Ok(wallpapers),
        None => {
            if let Some(first_note) = notes.first() {
                Err(TermonetError::WallpaperNotFound(first_note.clone()))
            } else {
                Err(TermonetError::WallpaperNotFound(
                    "No active mpvpaper process found in proc".into(),
                ))
            }
        }
    }
}

/// Inspects `proc_root` for `mpvpaper` processes, returning any discovered local wallpapers plus diagnostic notes.
pub fn query_mpvpaper_diagnostic_from_proc(
    proc_root: &Path,
) -> (Option<MonitorWallpapers>, Vec<String>) {
    use std::os::unix::fs::MetadataExt;

    let mut notes = Vec::new();
    let Ok(entries) = std::fs::read_dir(proc_root) else {
        return (None, notes);
    };

    let current_uid = std::fs::metadata("/proc/self")
        .map(|m| m.uid())
        .unwrap_or(1000);

    let mut pid_dirs: Vec<(u64, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let pid = entry.file_name().to_string_lossy().parse::<u64>().ok()?;
            Some((pid, entry.path()))
        })
        .collect();
    pid_dirs.sort_by_key(|(pid, _)| *pid);

    let mut outputs: HashMap<String, PathBuf> = HashMap::new();

    for (_pid, proc_dir) in pid_dirs {
        if let Ok(meta) = std::fs::metadata(&proc_dir)
            && meta.uid() != current_uid
        {
            continue;
        }

        if let Ok(mut comm_file) = std::fs::File::open(proc_dir.join("comm")) {
            let mut comm_buf = [0u8; 16];
            if let Ok(n) = comm_file.read(&mut comm_buf)
                && comm_buf[..n].trim_ascii_end() != b"mpvpaper"
            {
                continue;
            }
        }

        let Ok(cmdline_bytes) = std::fs::read(proc_dir.join("cmdline")) else {
            continue;
        };
        if cmdline_bytes.is_empty() {
            continue;
        }

        let first_arg = cmdline_bytes.split(|&b| b == 0).next().unwrap_or(&[]);
        if !(first_arg == b"mpvpaper" || first_arg.ends_with(b"/mpvpaper")) {
            continue;
        }

        let args: Vec<String> = cmdline_bytes
            .split(|&b| b == 0)
            .filter(|slice| !slice.is_empty())
            .map(|slice| String::from_utf8_lossy(slice).into_owned())
            .collect();
        if args.is_empty() {
            continue;
        }

        let parsed = parse_mpvpaper_args(&args[1..]);
        if parsed.is_help_only || parsed.monitors.is_empty() {
            continue;
        }

        let proc_cwd = std::fs::read_link(proc_dir.join("cwd")).ok();
        let mut resolved_media: Option<PathBuf> = None;
        let mut blocked_by_ipc_network = false;

        // 1. Live query via optional mpv `input-ipc-server` socket
        if let Some(ipc_raw) = parsed.ipc_socket.as_deref()
            && let Some(sock_path) = resolve_wallpaper_path_with_base(ipc_raw, proc_cwd.as_deref())
            && let Some(ipc_target) = query_mpv_ipc_path(&sock_path)
        {
            if is_network_or_virtual_uri(&ipc_target) {
                notes.push(MpvpaperDiagnosticNote::NetworkUri(ipc_target).to_string());
                blocked_by_ipc_network = true;
            } else if let Some(candidate) =
                resolve_local_candidate(&ipc_target, proc_cwd.as_deref())
                && candidate.is_file()
            {
                resolved_media = Some(candidate);
            }
        }

        // 2. Direct target or directory/playlist -> `/proc/<pid>/fd` fallback
        if resolved_media.is_none() && !blocked_by_ipc_network {
            let target_raw = parsed
                .target
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .or(parsed.playlist.as_deref());
            if let Some(raw) = target_raw {
                if is_network_or_virtual_uri(raw) {
                    notes.push(MpvpaperDiagnosticNote::NetworkUri(raw.to_string()).to_string());
                } else if let Some(candidate) = resolve_local_candidate(raw, proc_cwd.as_deref()) {
                    let needs_fd_scan = candidate.is_dir()
                        || is_playlist_extension(&candidate)
                        || parsed.playlist.is_some();
                    if needs_fd_scan {
                        let pref_dir = candidate.is_dir().then_some(candidate.as_path());
                        if let Some(fd_media) =
                            scan_proc_fd_for_media(&proc_dir.join("fd"), pref_dir)
                        {
                            resolved_media = Some(fd_media);
                        } else {
                            notes.push(
                                MpvpaperDiagnosticNote::ClosedFdOrEmptyDir(
                                    candidate.display().to_string(),
                                )
                                .to_string(),
                            );
                        }
                    } else if candidate.is_file()
                        && (is_supported_wallpaper_extension(&candidate)
                            || candidate.extension().is_none())
                    {
                        resolved_media = Some(candidate);
                    }
                }
            }
        }

        if let Some(media) = resolved_media {
            for mon in parsed.monitors {
                outputs.insert(mon, media.clone());
            }
        }
    }

    let outputs = retain_existing(outputs);
    let found = if outputs.is_empty() {
        None
    } else {
        Some(MonitorWallpapers { outputs })
    };
    (found, notes)
}
