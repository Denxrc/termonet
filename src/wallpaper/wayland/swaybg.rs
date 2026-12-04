//! Wallpaper query and `/proc` cmdline parser for `swaybg`.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::error::{Result, TermonetError};
use crate::wallpaper::monitor::MonitorWallpapers;
use crate::wallpaper::path::sanitize_wallpaper_path;

use super::retain_existing;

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

        // Fast-path rejection via /proc/<pid>/comm (<=16 bytes on stack) to avoid
        // heap-allocating cmdline for every unrelated user process on Linux.
        // If `comm` is absent (e.g. minimal mock /proc trees in tests), fall through to `cmdline`.
        let proc_dir = entry.path();
        if let Ok(mut comm_file) = std::fs::File::open(proc_dir.join("comm")) {
            let mut comm_buf = [0u8; 16];
            if let Ok(n) = comm_file.read(&mut comm_buf)
                && comm_buf[..n].trim_ascii_end() != b"swaybg"
            {
                continue;
            }
        }

        let cmdline_path = proc_dir.join("cmdline");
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
