//! Wayland daemon `WallpaperProvider` implementations (`awww`/`swww`, `hyprpaper`, `wpaperd`, `swaybg`).

use std::path::PathBuf;
use std::process::Command;

use crate::error::Result;
use crate::process::run_command_with_timeout;
use crate::wallpaper::monitor::MonitorWallpapers;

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
        // Check if awww or swww binaries exist
        which("awww") || which("swww")
    }

    fn query(&self) -> Result<MonitorWallpapers> {
        crate::wallpaper::wayland::query_awww_or_swww()
    }

    fn query_diagnostic(&self) -> ProviderDiagnostic {
        let mut raw = None;
        let mut error = None;
        let mut resolved = None;

        let mut awww_cmd = Command::new("awww");
        awww_cmd.args(["query", "--all"]);
        let mut swww_cmd = Command::new("swww");
        swww_cmd.arg("query");

        if let Ok(out) = run_command_with_timeout(&mut awww_cmd, PROVIDER_CMD_TIMEOUT) {
            let stdout = String::from_utf8_lossy(&out.stdout).to_string();
            raw = Some(format!("Command 'awww query --all':\n{}", stdout.trim()));
            if out.status.success() {
                let parsed = crate::wallpaper::wayland::parse_awww_or_swww_output(&stdout);
                if !parsed.is_empty() {
                    resolved = Some(parsed);
                }
            } else {
                error = Some(String::from_utf8_lossy(&out.stderr).to_string());
            }
        } else if let Ok(out) = run_command_with_timeout(&mut swww_cmd, PROVIDER_CMD_TIMEOUT) {
            let stdout = String::from_utf8_lossy(&out.stdout).to_string();
            raw = Some(format!("Command 'swww query':\n{}", stdout.trim()));
            if out.status.success() {
                let parsed = crate::wallpaper::wayland::parse_awww_or_swww_output(&stdout);
                if !parsed.is_empty() {
                    resolved = Some(parsed);
                }
            } else {
                error = Some(String::from_utf8_lossy(&out.stderr).to_string());
            }
        } else {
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
            || std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
    }

    fn query(&self) -> Result<MonitorWallpapers> {
        crate::wallpaper::wayland::query_hyprpaper()
    }

    fn query_diagnostic(&self) -> ProviderDiagnostic {
        let mut raw = None;
        let mut error = None;
        let mut resolved = None;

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

        if resolved.is_none() {
            let mut candidates = Vec::new();
            if let Some(config_dir) = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from) {
                candidates.push(config_dir.join("hypr/hyprpaper.conf"));
            }
            if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
                candidates.push(home.join(".config/hypr/hyprpaper.conf"));
            }
            for conf in candidates {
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
        which("wpaperctl") || which("wpaperd")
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
