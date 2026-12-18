//! Wayland daemon `WallpaperProvider` implementations (`awww`/`swww`, `hyprpaper`, `wpaperd`, `swaybg`, `mpvpaper`).

use std::io::Write;
use std::os::unix::net::UnixStream;
use std::process::Command;
use std::time::Duration;

use crate::error::Result;
use crate::process::run_command_with_timeout;
use crate::wallpaper::monitor::MonitorWallpapers;
use crate::wallpaper::runtime_dir_or_fallback;

use super::{PROVIDER_CMD_TIMEOUT, ProviderDiagnostic, WallpaperProvider, which};

/// Provider for `awww` and `swww` daemons.
#[derive(Debug, Default, Clone, Copy)]
pub struct AwwwProvider;

impl WallpaperProvider for AwwwProvider {
    fn id(&self) -> &'static str {
        "awww"
    }

    fn display_name(&self) -> &'static str {
        "awww / swww"
    }

    fn is_available(&self) -> bool {
        let rt = runtime_dir_or_fallback();
        which("awww")
            || which("swww")
            || rt.join("awww.sock").exists()
            || rt.join("swww.sock").exists()
            || rt.join("awww").is_dir()
            || rt.join("swww").is_dir()
    }

    fn query(&self) -> Result<MonitorWallpapers> {
        crate::wallpaper::wayland::query_awww_or_swww()
    }

    fn query_diagnostic(&self) -> ProviderDiagnostic {
        let mut raw = None;
        let mut error = None;
        let mut resolved = None;
        let mut ran_any = false;

        let mut awww_cmd = Command::new("awww");
        awww_cmd.args(["query", "--all"]);
        if let Ok(out) = run_command_with_timeout(&mut awww_cmd, PROVIDER_CMD_TIMEOUT) {
            ran_any = true;
            let stdout = String::from_utf8_lossy(&out.stdout).to_string();
            raw = Some(format!("Command 'awww query --all':\n{}", stdout.trim()));
            if out.status.success() {
                let parsed = crate::wallpaper::wayland::parse_awww_or_swww_output(&stdout);
                if !parsed.is_empty() {
                    resolved = Some(parsed);
                }
            } else {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                if !stderr.is_empty() {
                    error = Some(stderr);
                }
            }
        }

        if resolved.is_none() {
            let mut swww_cmd = Command::new("swww");
            swww_cmd.arg("query");
            if let Ok(out) = run_command_with_timeout(&mut swww_cmd, PROVIDER_CMD_TIMEOUT) {
                ran_any = true;
                let stdout = String::from_utf8_lossy(&out.stdout).to_string();
                raw = Some(format!("Command 'swww query':\n{}", stdout.trim()));
                if out.status.success() {
                    let parsed = crate::wallpaper::wayland::parse_awww_or_swww_output(&stdout);
                    if !parsed.is_empty() {
                        resolved = Some(parsed);
                        error = None;
                    }
                } else if error.is_none() {
                    let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                    if !stderr.is_empty() {
                        error = Some(stderr);
                    }
                }
            }
        }

        if resolved.is_none() {
            let rt = runtime_dir_or_fallback();
            let daemon_running = rt.join("awww.sock").exists()
                || rt.join("swww.sock").exists()
                || rt.join("swww").is_dir()
                || rt.join("awww").is_dir();
            if daemon_running
                && let Ok(cached) = crate::wallpaper::wayland::query_awww_or_swww_cache()
            {
                raw = Some(format!(
                    "Cache fallback: {} output(s)",
                    cached.outputs.len()
                ));
                resolved = Some(cached.outputs);
                error = None;
            }
        }

        if !ran_any && resolved.is_none() && error.is_none() {
            error = Some("Neither awww nor swww binary could be executed".into());
        }

        ProviderDiagnostic {
            provider_id: self.id(),
            display_name: self.display_name(),
            available: self.is_available(),
            raw_output: raw,
            resolved_monitors: resolved,
            error,
        }
    }
}

/// Provider for `hyprpaper`.
#[derive(Debug, Default, Clone, Copy)]
pub struct HyprpaperProvider;

impl WallpaperProvider for HyprpaperProvider {
    fn id(&self) -> &'static str {
        "hyprpaper"
    }

    fn display_name(&self) -> &'static str {
        "hyprpaper"
    }

    fn is_available(&self) -> bool {
        which("hyprctl")
            || which("hyprpaper")
            || std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some_and(|v| !v.is_empty())
    }

    fn query(&self) -> Result<MonitorWallpapers> {
        crate::wallpaper::wayland::query_hyprpaper()
    }

    fn query_diagnostic(&self) -> ProviderDiagnostic {
        let mut raw = None;
        let mut error = None;
        let mut resolved = None;

        if let Some(socket_path) = crate::wallpaper::wayland::hyprpaper_socket_path()
            && socket_path.exists()
            && let Ok(mut stream) = UnixStream::connect(&socket_path)
        {
            let _ = stream.set_read_timeout(Some(Duration::from_millis(150)));
            let _ = stream.set_write_timeout(Some(Duration::from_millis(150)));
            if stream.write_all(b"listactive\n").is_ok() {
                let raw_bytes =
                    crate::wallpaper::wayland::read_hyprpaper_socket_response(&mut stream);
                if !raw_bytes.is_empty() {
                    let response = String::from_utf8_lossy(&raw_bytes).to_string();
                    raw = Some(format!(
                        "Socket {}:\n{}",
                        socket_path.display(),
                        response.trim()
                    ));
                    let parsed =
                        crate::wallpaper::wayland::parse_hyprpaper_active_output(&response);
                    if !parsed.is_empty() {
                        resolved = Some(parsed);
                    }
                }
            }
        }

        if resolved.is_none() {
            let mut hypr_cmd = Command::new("hyprctl");
            hypr_cmd.args(["hyprpaper", "listactive"]);
            if let Ok(out) = run_command_with_timeout(&mut hypr_cmd, PROVIDER_CMD_TIMEOUT) {
                let stdout = String::from_utf8_lossy(&out.stdout).to_string();
                raw = Some(format!(
                    "Command 'hyprctl hyprpaper listactive':\n{}",
                    stdout.trim()
                ));
                if out.status.success() {
                    let parsed = crate::wallpaper::wayland::parse_hyprpaper_active_output(&stdout);
                    if !parsed.is_empty() {
                        resolved = Some(parsed);
                    }
                } else {
                    error = Some(String::from_utf8_lossy(&out.stderr).to_string());
                }
            }
        }

        if resolved.is_none() {
            for conf in crate::wallpaper::wayland::hyprpaper_conf_candidates() {
                if conf.is_file()
                    && let Ok(content) = std::fs::read_to_string(&conf)
                {
                    let parsed = crate::wallpaper::wayland::parse_hyprpaper_conf(&content);
                    if !parsed.is_empty() {
                        resolved = Some(parsed);
                        raw = Some(format!(
                            "File {} ({} lines)",
                            conf.display(),
                            content.lines().count()
                        ));
                        error = None;
                        break;
                    }
                }
            }
        }

        ProviderDiagnostic {
            provider_id: self.id(),
            display_name: self.display_name(),
            available: self.is_available(),
            raw_output: raw,
            resolved_monitors: resolved,
            error,
        }
    }
}

/// Provider for `wpaperd`.
#[derive(Debug, Default, Clone, Copy)]
pub struct WpaperdProvider;

impl WallpaperProvider for WpaperdProvider {
    fn id(&self) -> &'static str {
        "wpaperd"
    }

    fn display_name(&self) -> &'static str {
        "wpaperd"
    }

    fn is_available(&self) -> bool {
        which("wpaperctl")
            || which("wpaperd")
            || crate::wallpaper::wayland::wpaperd_state_dir_candidates()
                .iter()
                .any(|d| d.is_dir())
    }

    fn query(&self) -> Result<MonitorWallpapers> {
        crate::wallpaper::wayland::query_wpaperd()
    }

    fn query_diagnostic(&self) -> ProviderDiagnostic {
        let mut raw = None;
        let mut error = None;
        let mut resolved = None;

        let mut wpaper_cmd = Command::new("wpaperctl");
        wpaper_cmd.arg("all-wallpapers");
        if let Ok(out) = run_command_with_timeout(&mut wpaper_cmd, PROVIDER_CMD_TIMEOUT) {
            let stdout = String::from_utf8_lossy(&out.stdout).to_string();
            raw = Some(format!(
                "Command 'wpaperctl all-wallpapers':\n{}",
                stdout.trim()
            ));
            if out.status.success() {
                let parsed = crate::wallpaper::wayland::parse_wpaperctl_output(&stdout);
                if !parsed.is_empty() {
                    resolved = Some(parsed);
                }
            } else {
                error = Some(String::from_utf8_lossy(&out.stderr).to_string());
            }
        }

        if resolved.is_none() {
            for dir in crate::wallpaper::wayland::wpaperd_state_dir_candidates() {
                if dir.is_dir()
                    && let Ok(monitors) = crate::wallpaper::wayland::query_wpaperd_from_dir(&dir)
                {
                    raw = Some(format!(
                        "Symlinks in {}: {} output(s)",
                        dir.display(),
                        monitors.outputs.len()
                    ));
                    resolved = Some(monitors.outputs);
                    error = None;
                    break;
                }
            }
        }

        ProviderDiagnostic {
            provider_id: self.id(),
            display_name: self.display_name(),
            available: self.is_available(),
            raw_output: raw,
            resolved_monitors: resolved,
            error,
        }
    }
}

/// Provider for `swaybg`.
#[derive(Debug, Default, Clone, Copy)]
pub struct SwaybgProvider;

impl WallpaperProvider for SwaybgProvider {
    fn id(&self) -> &'static str {
        "swaybg"
    }

    fn display_name(&self) -> &'static str {
        "swaybg"
    }

    fn is_available(&self) -> bool {
        which("swaybg") || crate::wallpaper::wayland::query_swaybg().is_ok()
    }

    fn query(&self) -> Result<MonitorWallpapers> {
        crate::wallpaper::wayland::query_swaybg()
    }

    fn query_diagnostic(&self) -> ProviderDiagnostic {
        let mut raw = None;
        let mut resolved = None;
        let mut error = None;

        match crate::wallpaper::wayland::query_swaybg() {
            Ok(monitors) => {
                raw = Some(format!(
                    "Scanned /proc: detected {} active monitor target(s)",
                    monitors.outputs.len()
                ));
                resolved = Some(monitors.outputs);
            }
            Err(e) => {
                error = Some(e.to_string());
            }
        }

        let available = which("swaybg") || resolved.is_some();
        ProviderDiagnostic {
            provider_id: self.id(),
            display_name: self.display_name(),
            available,
            raw_output: raw,
            resolved_monitors: resolved,
            error,
        }
    }
}

/// Provider for `mpvpaper`.
pub struct MpvpaperProvider;

impl WallpaperProvider for MpvpaperProvider {
    fn id(&self) -> &'static str {
        "mpvpaper"
    }

    fn display_name(&self) -> &'static str {
        "mpvpaper"
    }

    fn is_available(&self) -> bool {
        which("mpvpaper") || crate::wallpaper::wayland::query_mpvpaper().is_ok()
    }

    fn query(&self) -> Result<MonitorWallpapers> {
        crate::wallpaper::wayland::query_mpvpaper()
    }

    fn query_diagnostic(&self) -> ProviderDiagnostic {
        let mut raw = None;
        let mut resolved = None;
        let mut error = None;

        let (found, diag_notes) = crate::wallpaper::wayland::query_mpvpaper_diagnostic_from_proc(
            std::path::Path::new("/proc"),
        );
        match found {
            Some(monitors) => {
                let mut summary = format!(
                    "Scanned /proc + IPC/fd: detected {} active monitor target(s)",
                    monitors.outputs.len()
                );
                if !diag_notes.is_empty() {
                    summary.push_str(&format!(" ({})", diag_notes.join("; ")));
                }
                raw = Some(summary);
                resolved = Some(monitors.outputs);
            }
            None => {
                let msg = if diag_notes.is_empty() {
                    "No active mpvpaper process found in proc".to_string()
                } else {
                    diag_notes.join("; ")
                };
                error = Some(msg);
            }
        }

        let available = which("mpvpaper") || resolved.is_some();
        ProviderDiagnostic {
            provider_id: self.id(),
            display_name: self.display_name(),
            available,
            raw_output: raw,
            resolved_monitors: resolved,
            error,
        }
    }
}
