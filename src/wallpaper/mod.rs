//! Wallpaper detection and extraction providers across Wayland, Desktop Environments, and X11.

#[cfg(feature = "de")]
pub mod de;
pub mod monitor;
pub mod path;
pub mod provider;
#[cfg(feature = "wayland")]
pub mod wayland;

pub use monitor::MonitorWallpapers;
pub use path::{
    SUPPORTED_PLAYLIST_EXTENSIONS, SUPPORTED_RASTER_EXTENSIONS, SUPPORTED_VIDEO_EXTENSIONS,
    clean_wallpaper_path, is_playlist_extension, is_supported_wallpaper_extension, percent_decode,
    resolve_wallpaper_path_with_base, sanitize_wallpaper_path, sanitize_wallpaper_path_with_base,
    validate_wallpaper_path,
};
pub use provider::{WallpaperProvider, all_providers};

use crate::config::{AppPaths, WallpaperBackend};
use crate::error::{Result, TermonetError};
use std::path::PathBuf;

#[cfg(any(feature = "wayland", feature = "de", feature = "x11"))]
pub(crate) fn non_empty_env_path(var: &str) -> Option<PathBuf> {
    std::env::var_os(var)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[cfg(feature = "wayland")]
pub(crate) fn runtime_dir_or_fallback() -> PathBuf {
    non_empty_env_path("XDG_RUNTIME_DIR").unwrap_or_else(|| {
        use std::os::unix::fs::MetadataExt;
        let uid = std::fs::metadata("/proc/self")
            .map(|m| m.uid())
            .unwrap_or(1000);
        PathBuf::from(format!("/run/user/{uid}"))
    })
}

/// Resolves the current wallpaper path based on configured backend and multi-monitor policy.
pub fn get_current_wallpaper(
    backend: &WallpaperBackend,
    manual_path: Option<&str>,
    primary_monitor: Option<&str>,
) -> Result<PathBuf> {
    let monitors = get_wallpaper_monitors(backend, manual_path)?;
    monitors.resolve_primary(primary_monitor).ok_or_else(|| {
        let backend_name = match backend {
            WallpaperBackend::Manual => "manual path",
            WallpaperBackend::Auto => "automatic detection",
            WallpaperBackend::Awww | WallpaperBackend::Swww => "awww/swww",
            WallpaperBackend::Hyprpaper => "hyprpaper",
            WallpaperBackend::Swaybg => "swaybg",
            WallpaperBackend::Mpvpaper => "mpvpaper",
            WallpaperBackend::Wpaperd => "wpaperd",
            WallpaperBackend::Gnome => "GNOME",
            WallpaperBackend::Kde => "KDE Plasma",
            WallpaperBackend::Feh => "feh",
            WallpaperBackend::Nitrogen => "nitrogen",
        };
        TermonetError::WallpaperNotFound(format!("No active {} wallpaper detected", backend_name))
    })
}

#[cfg(not(all(feature = "wayland", feature = "de", feature = "x11")))]
fn disabled_backend_error(backend_name: &str, feature: &str) -> TermonetError {
    TermonetError::WallpaperNotFound(format!(
        "{backend_name} backend requires the '{feature}' feature to be enabled"
    ))
}

/// Discovers wallpaper paths mapped per monitor for the specified backend without resolving a primary monitor.
pub fn get_wallpaper_monitors(
    backend: &WallpaperBackend,
    manual_path: Option<&str>,
) -> Result<MonitorWallpapers> {
    match backend {
        WallpaperBackend::Manual => {
            let path = manual_path.ok_or_else(|| {
                TermonetError::WallpaperNotFound(
                    "Manual wallpaper path not specified in configuration".into(),
                )
            })?;
            let p = AppPaths::resolve_user_path(path);
            if p.exists() {
                Ok(MonitorWallpapers::single(p))
            } else {
                Err(TermonetError::WallpaperNotFound(format!(
                    "Manual wallpaper file not found: {}",
                    path
                )))
            }
        }
        WallpaperBackend::Auto => query_auto_monitors(),
        WallpaperBackend::Awww | WallpaperBackend::Swww => {
            #[cfg(feature = "wayland")]
            {
                wayland::query_awww_or_swww()
            }
            #[cfg(not(feature = "wayland"))]
            {
                Err(disabled_backend_error("awww/swww", "wayland"))
            }
        }
        WallpaperBackend::Hyprpaper => {
            #[cfg(feature = "wayland")]
            {
                wayland::query_hyprpaper()
            }
            #[cfg(not(feature = "wayland"))]
            {
                Err(disabled_backend_error("hyprpaper", "wayland"))
            }
        }
        WallpaperBackend::Swaybg => {
            #[cfg(feature = "wayland")]
            {
                wayland::query_swaybg()
            }
            #[cfg(not(feature = "wayland"))]
            {
                Err(disabled_backend_error("swaybg", "wayland"))
            }
        }
        WallpaperBackend::Mpvpaper => {
            #[cfg(feature = "wayland")]
            {
                wayland::query_mpvpaper()
            }
            #[cfg(not(feature = "wayland"))]
            {
                Err(disabled_backend_error("mpvpaper", "wayland"))
            }
        }
        WallpaperBackend::Wpaperd => {
            #[cfg(feature = "wayland")]
            {
                wayland::query_wpaperd()
            }
            #[cfg(not(feature = "wayland"))]
            {
                Err(disabled_backend_error("wpaperd", "wayland"))
            }
        }
        WallpaperBackend::Gnome => {
            #[cfg(feature = "de")]
            {
                de::query_gnome()
            }
            #[cfg(not(feature = "de"))]
            {
                Err(disabled_backend_error("GNOME", "de"))
            }
        }
        WallpaperBackend::Kde => {
            #[cfg(feature = "de")]
            {
                de::query_kde()
            }
            #[cfg(not(feature = "de"))]
            {
                Err(disabled_backend_error("KDE", "de"))
            }
        }
        WallpaperBackend::Feh => {
            #[cfg(feature = "x11")]
            {
                provider::FehProvider.query()
            }
            #[cfg(not(feature = "x11"))]
            {
                Err(disabled_backend_error("feh", "x11"))
            }
        }
        WallpaperBackend::Nitrogen => {
            #[cfg(feature = "x11")]
            {
                provider::NitrogenProvider.query()
            }
            #[cfg(not(feature = "x11"))]
            {
                Err(disabled_backend_error("nitrogen", "x11"))
            }
        }
    }
}

/// Automatically detects all active monitors and wallpapers by concurrently querying supported backends.
pub fn query_auto_monitors() -> Result<MonitorWallpapers> {
    #[cfg(not(any(feature = "wayland", feature = "de", feature = "x11")))]
    {
        Err(TermonetError::WallpaperNotFound(
            "Automatic wallpaper detection failed: no wallpaper backend features (wayland, x11, de) are enabled".into(),
        ))
    }

    #[cfg(any(feature = "wayland", feature = "de", feature = "x11"))]
    {
        #[cfg(any(feature = "wayland", feature = "de"))]
        {
            let desktop = std::env::var("XDG_CURRENT_DESKTOP")
                .unwrap_or_default()
                .to_uppercase();
            let is_gnome = desktop.contains("GNOME");
            let is_kde = desktop.contains("KDE");
            #[cfg(feature = "wayland")]
            let is_hyprland = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
                || desktop.contains("HYPRLAND");
            #[cfg(feature = "wayland")]
            let is_sway = std::env::var_os("SWAYSOCK").is_some() || desktop.contains("SWAY");
            #[cfg(feature = "wayland")]
            let wayland_session = non_empty_env_path("WAYLAND_DISPLAY").is_some()
                || std::env::var("XDG_SESSION_TYPE")
                    .is_ok_and(|s| s.eq_ignore_ascii_case("wayland"));

            #[cfg(feature = "wayland")]
            let unavailable_err = |name: &str| -> Result<MonitorWallpapers> {
                Err(TermonetError::WallpaperNotFound(format!(
                    "{name} inactive in current session"
                )))
            };

            // Pre-filter inactive/uninstalled Wayland/DE detectors before spawning threads.
            // Also probe runtime sockets/state dirs when WAYLAND_DISPLAY / XDG_SESSION_TYPE
            // are absent (e.g. systemd user timers or cron jobs).
            #[cfg(feature = "wayland")]
            let (can_awww, can_wpaperd, can_swaybg, can_mpvpaper) = {
                let runtime_dir = runtime_dir_or_fallback();
                let has_awww_runtime = runtime_dir.join("awww.sock").exists()
                    || runtime_dir.join("swww.sock").exists()
                    || runtime_dir.join("swww").is_dir()
                    || runtime_dir.join("awww").is_dir();
                let has_wpaperd_dir = non_empty_env_path("XDG_STATE_HOME")
                    .is_some_and(|d| d.join("wpaperd/wallpapers").is_dir())
                    || AppPaths::home_dir().is_some_and(|h| {
                        h.join(".local/state/wpaperd/wallpapers").is_dir()
                            || h.join(".cache/wpaperd").is_dir()
                    });
                let headless_wayland_fallback =
                    !is_gnome && !is_kde && non_empty_env_path("DISPLAY").is_none();
                let can_proc_wayland =
                    wayland_session || is_sway || is_hyprland || headless_wayland_fallback;
                (
                    has_awww_runtime
                        || (wayland_session
                            && (provider::which("awww") || provider::which("swww"))),
                    has_wpaperd_dir || (wayland_session && provider::which("wpaperctl")),
                    can_proc_wayland,
                    can_proc_wayland,
                )
            };

            let prioritized: Vec<Result<MonitorWallpapers>> = std::thread::scope(|s| {
                #[cfg(feature = "wayland")]
                let h_awww = if can_awww {
                    Some(s.spawn(wayland::query_awww_or_swww))
                } else {
                    None
                };
                #[cfg(feature = "wayland")]
                let h_hypr = if is_hyprland {
                    Some(s.spawn(wayland::query_hyprpaper))
                } else {
                    None
                };
                #[cfg(feature = "wayland")]
                let h_swaybg = if can_swaybg {
                    Some(s.spawn(wayland::query_swaybg))
                } else {
                    None
                };
                #[cfg(feature = "wayland")]
                let h_mpvpaper = if can_mpvpaper {
                    Some(s.spawn(wayland::query_mpvpaper))
                } else {
                    None
                };
                #[cfg(feature = "wayland")]
                let h_wpaperd = if can_wpaperd {
                    Some(s.spawn(wayland::query_wpaperd))
                } else {
                    None
                };
                #[cfg(feature = "de")]
                let h_gnome = if is_gnome {
                    Some(s.spawn(de::query_gnome))
                } else {
                    None
                };
                #[cfg(feature = "de")]
                let h_kde = if is_kde {
                    Some(s.spawn(de::query_kde))
                } else {
                    None
                };

                #[cfg(feature = "wayland")]
                let res_awww = h_awww
                    .map(|h| {
                        h.join().unwrap_or_else(|_| {
                            Err(TermonetError::WallpaperNotFound(
                                "awww thread panicked".into(),
                            ))
                        })
                    })
                    .unwrap_or_else(|| unavailable_err("awww/swww"));
                #[cfg(feature = "wayland")]
                let res_hypr = h_hypr
                    .map(|h| {
                        h.join().unwrap_or_else(|_| {
                            Err(TermonetError::WallpaperNotFound(
                                "hyprpaper thread panicked".into(),
                            ))
                        })
                    })
                    .unwrap_or_else(|| unavailable_err("hyprpaper"));
                #[cfg(feature = "wayland")]
                let res_swaybg = h_swaybg
                    .map(|h| {
                        h.join().unwrap_or_else(|_| {
                            Err(TermonetError::WallpaperNotFound(
                                "swaybg thread panicked".into(),
                            ))
                        })
                    })
                    .unwrap_or_else(|| unavailable_err("swaybg"));
                #[cfg(feature = "wayland")]
                let res_mpvpaper = h_mpvpaper
                    .map(|h| {
                        h.join().unwrap_or_else(|_| {
                            Err(TermonetError::WallpaperNotFound(
                                "mpvpaper thread panicked".into(),
                            ))
                        })
                    })
                    .unwrap_or_else(|| unavailable_err("mpvpaper"));
                #[cfg(feature = "wayland")]
                let res_wpaperd = h_wpaperd
                    .map(|h| {
                        h.join().unwrap_or_else(|_| {
                            Err(TermonetError::WallpaperNotFound(
                                "wpaperd thread panicked".into(),
                            ))
                        })
                    })
                    .unwrap_or_else(|| unavailable_err("wpaperd"));
                #[cfg(feature = "de")]
                let res_gnome = h_gnome
                    .map(|h| {
                        h.join().unwrap_or_else(|_| {
                            Err(TermonetError::WallpaperNotFound(
                                "gnome thread panicked".into(),
                            ))
                        })
                    })
                    .unwrap_or_else(|| {
                        Err(TermonetError::WallpaperNotFound(
                            "Not in GNOME session".into(),
                        ))
                    });
                #[cfg(feature = "de")]
                let res_kde = h_kde
                    .map(|h| {
                        h.join().unwrap_or_else(|_| {
                            Err(TermonetError::WallpaperNotFound(
                                "kde thread panicked".into(),
                            ))
                        })
                    })
                    .unwrap_or_else(|| {
                        Err(TermonetError::WallpaperNotFound(
                            "Not in KDE session".into(),
                        ))
                    });

                let mut order = Vec::new();
                if is_gnome {
                    #[cfg(feature = "de")]
                    order.push(res_gnome);
                    #[cfg(feature = "wayland")]
                    order.extend([res_awww, res_hypr, res_swaybg, res_wpaperd, res_mpvpaper]);
                    #[cfg(feature = "de")]
                    order.push(res_kde);
                } else if is_kde {
                    #[cfg(feature = "de")]
                    order.push(res_kde);
                    #[cfg(feature = "wayland")]
                    order.extend([res_awww, res_hypr, res_swaybg, res_wpaperd, res_mpvpaper]);
                    #[cfg(feature = "de")]
                    order.push(res_gnome);
                } else {
                    #[cfg(feature = "wayland")]
                    {
                        if is_hyprland {
                            order.extend([
                                res_awww,
                                res_hypr,
                                res_swaybg,
                                res_wpaperd,
                                res_mpvpaper,
                            ]);
                        } else if is_sway {
                            order.extend([
                                res_awww,
                                res_swaybg,
                                res_wpaperd,
                                res_hypr,
                                res_mpvpaper,
                            ]);
                        } else {
                            order.extend([
                                res_awww,
                                res_hypr,
                                res_swaybg,
                                res_wpaperd,
                                res_mpvpaper,
                            ]);
                            #[cfg(feature = "de")]
                            order.extend([res_gnome, res_kde]);
                        }
                    }
                    #[cfg(all(not(feature = "wayland"), feature = "de"))]
                    order.extend([res_gnome, res_kde]);
                }
                order
            });

            for mut monitors in prioritized.into_iter().flatten() {
                monitors
                    .outputs
                    .retain(|_, p| path::validate_wallpaper_path(p));
                if !monitors.outputs.is_empty() {
                    return Ok(monitors);
                }
            }
        }

        // Secondary fallbacks for X11 tools (feh, nitrogen)
        #[cfg(feature = "x11")]
        {
            if let Ok(mut monitors) = provider::FehProvider.query() {
                monitors
                    .outputs
                    .retain(|_, p| path::validate_wallpaper_path(p));
                if !monitors.outputs.is_empty() {
                    return Ok(monitors);
                }
            }
            if let Ok(mut monitors) = provider::NitrogenProvider.query() {
                monitors
                    .outputs
                    .retain(|_, p| path::validate_wallpaper_path(p));
                if !monitors.outputs.is_empty() {
                    return Ok(monitors);
                }
            }
        }

        Err(TermonetError::WallpaperNotFound(
            "Automatic wallpaper detection failed: no active wallpapers found from compiled backends"
                .into(),
        ))
    }
}

#[cfg(test)]
#[path = "mod_test.rs"]
mod tests;
