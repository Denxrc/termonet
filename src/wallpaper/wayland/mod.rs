//! Wallpaper query implementations for Wayland compositors and daemons.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::error::{Result, TermonetError};
use crate::wallpaper::monitor::MonitorWallpapers;
use crate::wallpaper::path::validate_wallpaper_path;

mod awww;
mod hyprpaper;
mod mpvpaper;
mod swaybg;
mod wpaperd;

#[cfg(test)]
use awww::parse_awww_cache_bytes;
pub(crate) use awww::query_awww_or_swww_detailed;
#[cfg(test)]
pub(crate) use awww::read_bounded_cache_file;
pub use awww::{parse_awww_or_swww_output, query_awww_or_swww, query_awww_or_swww_cache};
pub(crate) use hyprpaper::query_hyprpaper_detailed;
#[cfg(test)]
pub(crate) use hyprpaper::read_hyprpaper_socket_response;
pub use hyprpaper::{parse_hyprpaper_active_output, parse_hyprpaper_conf, query_hyprpaper};
pub use mpvpaper::{
    MpvpaperDiagnosticNote, MpvpaperParsedArgs, is_network_or_virtual_uri, parse_mpv_options,
    parse_mpvpaper_args, query_mpvpaper, query_mpvpaper_diagnostic_from_proc,
    query_mpvpaper_from_proc,
};
pub use swaybg::{parse_swaybg_args, query_swaybg, query_swaybg_from_proc};
pub use wpaperd::{parse_wpaperctl_output, query_wpaperd, query_wpaperd_from_dir};
pub(crate) use wpaperd::{query_wpaperd_detailed, wpaperd_state_dir_candidates};

pub(super) const WAYLAND_CMD_TIMEOUT: Duration = Duration::from_millis(1500);

pub(super) fn retain_existing(mut map: HashMap<String, PathBuf>) -> HashMap<String, PathBuf> {
    map.retain(|_, p| validate_wallpaper_path(p));
    map
}

/// Scans `/proc` once and collects both `swaybg` and `mpvpaper` wallpapers in a single pass.
pub fn query_swaybg_and_mpvpaper() -> (Result<MonitorWallpapers>, Result<MonitorWallpapers>) {
    query_swaybg_and_mpvpaper_from_proc(Path::new("/proc"))
}

/// Scans `proc_root` once to collect both `swaybg` and `mpvpaper` wallpapers.
pub fn query_swaybg_and_mpvpaper_from_proc(
    proc_root: &Path,
) -> (Result<MonitorWallpapers>, Result<MonitorWallpapers>) {
    use std::os::unix::fs::MetadataExt;

    let Ok(entries) = std::fs::read_dir(proc_root) else {
        let msg = format!("Failed to read {}", proc_root.display());
        return (
            Err(TermonetError::WallpaperNotFound(msg.clone())),
            Err(TermonetError::WallpaperNotFound(msg)),
        );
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

    let mut swaybg_outputs: HashMap<String, PathBuf> = HashMap::new();
    let mut mpvpaper_outputs: HashMap<String, PathBuf> = HashMap::new();
    let mut mpvpaper_notes: Vec<String> = Vec::new();

    for (_pid, proc_dir) in pid_dirs {
        if let Ok(meta) = std::fs::metadata(&proc_dir)
            && meta.uid() != current_uid
        {
            continue;
        }

        let (check_swaybg, check_mpvpaper) =
            if let Ok(mut comm_file) = std::fs::File::open(proc_dir.join("comm")) {
                let mut comm_buf = [0u8; 16];
                if let Ok(n) = comm_file.read(&mut comm_buf) {
                    // Intentional fast-path trade-off: checking kernel `comm` avoids reading
                    // `cmdline` for unrelated processes, though it skips `exec -a` argv[0] aliases.
                    let comm = comm_buf[..n].trim_ascii_end();
                    (comm == b"swaybg", comm == b"mpvpaper")
                } else {
                    (true, true)
                }
            } else {
                // Minimal mock /proc trees without `comm` fall through to `cmdline` checks.
                (true, true)
            };

        if check_swaybg {
            swaybg::collect_swaybg_proc_entry(&proc_dir, &mut swaybg_outputs);
        }
        if check_mpvpaper {
            mpvpaper::collect_mpvpaper_proc_entry(
                &proc_dir,
                &mut mpvpaper_outputs,
                &mut mpvpaper_notes,
            );
        }
    }

    let swaybg_outputs = retain_existing(swaybg_outputs);
    let swaybg_res = if swaybg_outputs.is_empty() {
        Err(TermonetError::WallpaperNotFound(
            crate::i18n::current()
                .err
                .wallpaper
                .swaybg_not_found
                .to_string(),
        ))
    } else {
        Ok(MonitorWallpapers {
            outputs: swaybg_outputs,
        })
    };

    let mpvpaper_outputs = retain_existing(mpvpaper_outputs);
    let mpvpaper_res = if mpvpaper_outputs.is_empty() {
        let msg = if let Some(note) = mpvpaper_notes.first() {
            note.clone()
        } else {
            crate::i18n::current()
                .err
                .wallpaper
                .mpvpaper_not_found
                .to_string()
        };
        Err(TermonetError::WallpaperNotFound(msg))
    } else {
        Ok(MonitorWallpapers {
            outputs: mpvpaper_outputs,
        })
    };

    (swaybg_res, mpvpaper_res)
}

#[cfg(test)]
#[path = "mod_test.rs"]
mod tests;
