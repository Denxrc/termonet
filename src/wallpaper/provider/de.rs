//! Desktop environment `WallpaperProvider` implementations (`GNOME`, `KDE Plasma`).

use crate::error::Result;
use crate::wallpaper::monitor::MonitorWallpapers;

use super::{ProviderDiagnostic, WallpaperProvider, which};

/// Provider for GNOME Desktop.
#[derive(Debug, Default, Clone, Copy)]
pub struct GnomeProvider;

impl WallpaperProvider for GnomeProvider {
    fn id(&self) -> &'static str {
        "gnome"
    }

    fn display_name(&self) -> &'static str {
        "GNOME Desktop"
    }

    fn is_available(&self) -> bool {
        std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .to_uppercase()
            .contains("GNOME")
            || which("gsettings")
    }

    fn query(&self) -> Result<MonitorWallpapers> {
        crate::wallpaper::de::query_gnome()
    }

    fn query_diagnostic(&self) -> ProviderDiagnostic {
        let detail = crate::wallpaper::de::query_gnome_detailed();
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

/// Provider for KDE Plasma Desktop.
#[derive(Debug, Default, Clone, Copy)]
pub struct KdeProvider;

impl WallpaperProvider for KdeProvider {
    fn id(&self) -> &'static str {
        "kde"
    }

    fn display_name(&self) -> &'static str {
        "KDE Plasma"
    }

    fn is_available(&self) -> bool {
        crate::wallpaper::de::kde_config_candidates()
            .iter()
            .any(|p| p.exists())
    }

    fn query(&self) -> Result<MonitorWallpapers> {
        crate::wallpaper::de::query_kde()
    }

    fn query_diagnostic(&self) -> ProviderDiagnostic {
        let mut raw = None;
        let mut resolved = None;
        let mut error = None;

        match crate::wallpaper::de::query_kde() {
            Ok(monitors) => {
                raw = Some(
                    "Parsed ~/.config/plasma-org.kde.plasma.desktop-appletsrc containments".into(),
                );
                resolved = Some(monitors.outputs);
            }
            Err(e) => {
                error = Some(e.to_string());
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
