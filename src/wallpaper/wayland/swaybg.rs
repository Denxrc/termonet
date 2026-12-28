//! Wallpaper query and `/proc` cmdline parser for `swaybg`.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::error::{Result, TermonetError};
use crate::wallpaper::monitor::MonitorWallpapers;
use crate::wallpaper::path::sanitize_wallpaper_path_with_base;

use super::retain_existing;

/// Queries active wallpapers from `swaybg` by inspecting process commandline args in `/proc`.
pub fn query_swaybg() -> Result<MonitorWallpapers> {
    query_swaybg_from_proc(Path::new("/proc"))
}

pub(super) fn collect_swaybg_proc_entry(proc_dir: &Path, outputs: &mut HashMap<String, PathBuf>) {
    let cmdline_path = proc_dir.join("cmdline");
    let Ok(cmdline_bytes) = std::fs::read(&cmdline_path) else {
        return;
    };

    if cmdline_bytes.is_empty() {
        return;
    }

    // Fast-path rejection: check if the binary is swaybg or path ends with /swaybg
    let first_arg = cmdline_bytes.split(|&b| b == 0).next().unwrap_or(&[]);
    if !(first_arg == b"swaybg" || first_arg.ends_with(b"/swaybg")) {
        return;
    }

    let args: Vec<String> = cmdline_bytes
        .split(|&b| b == 0)
        .filter(|slice| !slice.is_empty())
        .map(|slice| String::from_utf8_lossy(slice).into_owned())
        .collect();

    if args.is_empty() {
        return;
    }

    let exec = args[0].trim();
    if exec == "swaybg" || exec.ends_with("/swaybg") {
        let proc_cwd = std::fs::read_link(proc_dir.join("cwd")).ok();
        let proc_outputs = parse_swaybg_args_with_base(&args[1..], proc_cwd.as_deref());
        for (mon, path) in proc_outputs {
            outputs.insert(mon, path);
        }
    }
}

/// Helper function to inspect a custom `/proc` directory (facilitates mock unit testing).
pub fn query_swaybg_from_proc(proc_root: &Path) -> Result<MonitorWallpapers> {
    use std::os::unix::fs::MetadataExt;

    let entries = std::fs::read_dir(proc_root).map_err(|e| {
        TermonetError::WallpaperNotFound(crate::i18n::render_tpl(
            crate::i18n::current().err.wallpaper.proc_read_failed,
            &[
                ("{path}", &proc_root.display().to_string()),
                ("{err}", &e.to_string()),
            ],
        ))
    })?;

    let current_uid = std::fs::metadata("/proc/self")
        .map(|m| m.uid())
        .unwrap_or(1000);

    let mut pid_dirs: Vec<(u64, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            let pid = name_str.parse::<u64>().ok()?;
            Some((pid, entry.path()))
        })
        .collect();
    // Sort ascending so newer PIDs deterministically override older swaybg instances.
    pid_dirs.sort_by_key(|(pid, _)| *pid);

    let mut outputs = HashMap::new();

    for (_pid, proc_dir) in pid_dirs {
        // Verify process UID ownership matches current user
        if let Ok(meta) = std::fs::metadata(&proc_dir)
            && meta.uid() != current_uid
        {
            continue;
        }

        // Fast-path rejection via /proc/<pid>/comm (<=16 bytes on stack) to avoid
        // heap-allocating cmdline for every unrelated user process on Linux.
        // If `comm` is absent (e.g. minimal mock /proc trees in tests), fall through to `cmdline`.
        if let Ok(mut comm_file) = std::fs::File::open(proc_dir.join("comm")) {
            let mut comm_buf = [0u8; 16];
            if let Ok(n) = comm_file.read(&mut comm_buf)
                && comm_buf[..n].trim_ascii_end() != b"swaybg"
            {
                continue;
            }
        }

        collect_swaybg_proc_entry(&proc_dir, &mut outputs);
    }

    let outputs = retain_existing(outputs);
    if outputs.is_empty() {
        Err(TermonetError::WallpaperNotFound(
            crate::i18n::current()
                .err
                .wallpaper
                .swaybg_not_found
                .to_string(),
        ))
    } else {
        Ok(MonitorWallpapers { outputs })
    }
}

/// Parses CLI arguments passed to `swaybg` without a process working-directory base.
/// Handles `-o <output> -i <path>`, `-i <path> -o <output>`, `--output=<output> --image=<path>`,
/// and `-i <path>`. Ignores color arguments (`-c`, `--color`, `--color=...`).
#[must_use]
pub fn parse_swaybg_args(args: &[String]) -> HashMap<String, PathBuf> {
    parse_swaybg_args_with_base(args, None)
}

/// Parses CLI arguments passed to `swaybg`, resolving relative image paths against `base_dir`.
#[must_use]
pub fn parse_swaybg_args_with_base(
    args: &[String],
    base_dir: Option<&Path>,
) -> HashMap<String, PathBuf> {
    let mut outputs = HashMap::new();
    let mut current_output: Option<String> = None;
    let mut retro_candidate: Option<PathBuf> = None;
    let mut retro_target_output: Option<String> = None;
    let mut i = 0;

    while i < args.len() {
        let arg = args[i].trim();
        if let Some(val) = arg.strip_prefix("--output=") {
            let mon = val.trim();
            let mon_key = if mon == "*" {
                "default".to_string()
            } else {
                mon.to_string()
            };
            if retro_candidate.is_some() && retro_target_output.is_none() {
                retro_target_output = Some(mon_key.clone());
            }
            current_output = Some(mon_key);
        } else if arg == "-o" || arg == "--output" {
            if i + 1 < args.len() {
                let mon = args[i + 1].trim();
                let mon_key = if mon == "*" {
                    "default".to_string()
                } else {
                    mon.to_string()
                };
                if retro_candidate.is_some() && retro_target_output.is_none() {
                    retro_target_output = Some(mon_key.clone());
                }
                current_output = Some(mon_key);
                i += 1;
            }
        } else if let Some(val) = args[i].strip_prefix("--image=") {
            if let Some(img_path) = sanitize_wallpaper_path_with_base(val, base_dir) {
                if current_output.is_some() {
                    retro_candidate = None;
                    retro_target_output = None;
                } else if outputs.is_empty() && retro_candidate.is_none() {
                    retro_candidate = Some(img_path.clone());
                }
                let mon = current_output
                    .take()
                    .unwrap_or_else(|| "default".to_string());
                outputs.insert(mon, img_path);
            }
        } else if arg == "-i" || arg == "--image" {
            if i + 1 < args.len() {
                if let Some(img_path) = sanitize_wallpaper_path_with_base(&args[i + 1], base_dir) {
                    if current_output.is_some() {
                        retro_candidate = None;
                        retro_target_output = None;
                    } else if outputs.is_empty() && retro_candidate.is_none() {
                        retro_candidate = Some(img_path.clone());
                    }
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

    if let (Some(img), Some(target_mon)) = (retro_candidate, retro_target_output) {
        outputs.remove("default");
        outputs.insert(target_mon, img);
    }

    outputs
}
