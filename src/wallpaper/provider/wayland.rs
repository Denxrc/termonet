//! Wayland daemon `WallpaperProvider` implementations (`awww`/`swww`, `hyprpaper`, `wpaperd`, `swaybg`, `mpvpaper`).

use crate::error::Result;
use crate::wallpaper::monitor::MonitorWallpapers;
use crate::wallpaper::runtime_dir_or_fallback;

use super::{ProviderDiagnostic, WallpaperProvider, which};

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
        let detail = crate::wallpaper::wayland::query_awww_or_swww_detailed();
        ProviderDiagnostic {
            provider_id: self.id(),
            display_name: self.display_name(),
            available: self.is_available(),
            raw_output: detail.raw_output,
            resolved_monitors: detail.monitors.map(|m| m.outputs),
            error: detail.error,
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
        let detail = crate::wallpaper::wayland::query_hyprpaper_detailed();
        ProviderDiagnostic {
            provider_id: self.id(),
            display_name: self.display_name(),
            available: self.is_available(),
            raw_output: detail.raw_output,
            resolved_monitors: detail.monitors.map(|m| m.outputs),
            error: detail.error,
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
        let detail = crate::wallpaper::wayland::query_wpaperd_detailed();
        ProviderDiagnostic {
            provider_id: self.id(),
            display_name: self.display_name(),
            available: self.is_available(),
            raw_output: detail.raw_output,
            resolved_monitors: detail.monitors.map(|m| m.outputs),
            error: detail.error,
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
