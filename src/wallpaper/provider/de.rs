//! Desktop environment `WallpaperProvider` implementations (`GNOME`, `KDE Plasma`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::error::Result;
use crate::process::run_command_with_timeout;
use crate::wallpaper::monitor::MonitorWallpapers;
use crate::wallpaper::path::clean_wallpaper_path;

use super::{PROVIDER_CMD_TIMEOUT, ProviderDiagnostic, WallpaperProvider, which};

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
        let mut raw = Vec::new();
        let mut resolved = None;
        let mut error = None;

        let run_gsettings = |args: [&str; 3]| -> Option<String> {
            let mut cmd = Command::new("gsettings");
            cmd.args(args);
            let out = run_command_with_timeout(&mut cmd, PROVIDER_CMD_TIMEOUT).ok()?;
            if out.status.success() {
                Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
            } else {
                None
            }
        };

        let pic_opts = run_gsettings(["get", "org.gnome.desktop.background", "picture-options"]);
        if let Some(ref v) = pic_opts {
            raw.push(format!("picture-options: {v}"));
        }

        let color_scheme = run_gsettings(["get", "org.gnome.desktop.interface", "color-scheme"]);
        if let Some(ref v) = color_scheme {
            raw.push(format!("color-scheme: {v}"));
        }

        let uri_dark = run_gsettings(["get", "org.gnome.desktop.background", "picture-uri-dark"]);
        if let Some(ref v) = uri_dark {
            raw.push(format!("picture-uri-dark: {v}"));
        }

        let uri_light = run_gsettings(["get", "org.gnome.desktop.background", "picture-uri"]);
        if let Some(ref v) = uri_light {
            raw.push(format!("picture-uri: {v}"));
        }

        let disabled = pic_opts
            .as_deref()
            .is_some_and(|v| v.trim_matches(|c| c == '\'' || c == '"') == "none");
        if disabled {
            error =
                Some("GNOME wallpaper rendering is disabled (picture-options is 'none')".into());
        } else {
            let is_dark = color_scheme
                .as_deref()
                .is_some_and(|v| v.contains("prefer-dark"));
            let candidates = if is_dark {
                [uri_dark.as_deref(), uri_light.as_deref()]
            } else {
                [uri_light.as_deref(), uri_dark.as_deref()]
            };

            let is_supported = |p: &Path| {
                p.extension().and_then(|e| e.to_str()).is_some_and(|ext| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "png" | "jpg" | "jpeg" | "webp" | "gif"
                    )
                })
            };

            for raw_uri in candidates.into_iter().flatten() {
                if let Some(path) = clean_wallpaper_path(raw_uri)
                    && is_supported(&path)
                {
                    let mut map = HashMap::new();
                    map.insert("default".to_string(), path);
                    resolved = Some(map);
                    break;
                }
            }

            if resolved.is_none() {
                error = Some(
                    "No active GNOME wallpaper found via gsettings or wallpaper file does not exist"
                        .into(),
                );
            }
        }

        ProviderDiagnostic {
            provider_id: self.id(),
            display_name: self.display_name(),
            available: self.is_available(),
            raw_output: if raw.is_empty() {
                None
            } else {
                Some(raw.join("\n"))
            },
            resolved_monitors: resolved,
            error,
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
        if let Some(config_dir) = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
            && config_dir
                .join("plasma-org.kde.plasma.desktop-appletsrc")
                .exists()
        {
            return true;
        }
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let path = home.map(|h| h.join(".config/plasma-org.kde.plasma.desktop-appletsrc"));
        path.is_some_and(|p| p.exists())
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
