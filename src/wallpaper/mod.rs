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
    clean_wallpaper_path, percent_decode, sanitize_wallpaper_path, validate_wallpaper_path,
};
pub use provider::{WallpaperProvider, all_providers};

use crate::config::WallpaperBackend;
use crate::error::{Result, TermonetError};
use std::path::PathBuf;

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
            let p = crate::config::paths::AppPaths::expand_tilde(path);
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
            let wayland_session = std::env::var_os("WAYLAND_DISPLAY").is_some()
                || std::env::var("XDG_SESSION_TYPE")
                    .is_ok_and(|s| s.eq_ignore_ascii_case("wayland"));

            #[cfg(feature = "wayland")]
            let unavailable_err = |name: &str| -> Result<MonitorWallpapers> {
                Err(TermonetError::WallpaperNotFound(format!(
                    "{name} inactive in current session"
                )))
            };

            // Pre-filter inactive Wayland/DE detectors before spawning threads
            let prioritized: Vec<Result<MonitorWallpapers>> = std::thread::scope(|s| {
                #[cfg(feature = "wayland")]
                let h_awww = if wayland_session {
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
                let h_swaybg = if wayland_session {
                    Some(s.spawn(wayland::query_swaybg))
                } else {
                    None
                };
                #[cfg(feature = "wayland")]
                let h_wpaperd = if wayland_session {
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
                    order.extend([res_awww, res_hypr, res_swaybg, res_wpaperd]);
                    #[cfg(feature = "de")]
                    order.push(res_kde);
                } else if is_kde {
                    #[cfg(feature = "de")]
                    order.push(res_kde);
                    #[cfg(feature = "wayland")]
                    order.extend([res_awww, res_hypr, res_swaybg, res_wpaperd]);
                    #[cfg(feature = "de")]
                    order.push(res_gnome);
                } else {
                    #[cfg(feature = "wayland")]
                    {
                        if is_hyprland {
                            order.extend([res_awww, res_hypr, res_swaybg, res_wpaperd]);
                        } else if is_sway {
                            order.extend([res_awww, res_swaybg, res_wpaperd, res_hypr]);
                        } else {
                            order.extend([res_awww, res_hypr, res_swaybg, res_wpaperd]);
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
mod tests {
    use super::*;

    #[test]
    fn test_manual_wallpaper_resolution_success() {
        let temp_file = std::env::temp_dir().join("termonet_test_manual_wall.png");
        std::fs::write(&temp_file, b"fake").unwrap();

        let resolved = get_current_wallpaper(
            &WallpaperBackend::Manual,
            Some(temp_file.to_str().unwrap()),
            None,
        );
        assert!(resolved.is_ok());
        assert_eq!(resolved.unwrap(), temp_file);

        let _ = std::fs::remove_file(temp_file);
    }

    #[test]
    fn test_manual_wallpaper_resolution_missing() {
        let resolved = get_current_wallpaper(
            &WallpaperBackend::Manual,
            Some("/non/existent/wallpaper_file.png"),
            None,
        );
        assert!(resolved.is_err());
    }

    #[test]
    fn test_get_wallpaper_monitors_manual_success() {
        let temp_file = std::env::temp_dir().join("termonet_test_monitors_manual.png");
        std::fs::write(&temp_file, b"fake").unwrap();

        let resolved =
            get_wallpaper_monitors(&WallpaperBackend::Manual, Some(temp_file.to_str().unwrap()));
        assert!(resolved.is_ok());
        let monitors = resolved.unwrap();
        assert_eq!(monitors.outputs.get("default"), Some(&temp_file));
        assert!(!monitors.has_divergent_wallpapers());

        let _ = std::fs::remove_file(temp_file);
    }

    #[test]
    fn test_get_wallpaper_monitors_manual_none() {
        let resolved = get_wallpaper_monitors(&WallpaperBackend::Manual, None);
        assert!(resolved.is_err());
    }

    #[test]
    fn test_stress_daemon_offline_queries() {
        let offline_backends = [
            WallpaperBackend::Swww,
            WallpaperBackend::Hyprpaper,
            WallpaperBackend::Awww,
            WallpaperBackend::Wpaperd,
            WallpaperBackend::Swaybg,
            WallpaperBackend::Gnome,
            WallpaperBackend::Kde,
            WallpaperBackend::Feh,
            WallpaperBackend::Nitrogen,
        ];

        for backend in offline_backends {
            let res = get_wallpaper_monitors(&backend, None);
            match res {
                Ok(monitors) => {
                    assert!(
                        !monitors.outputs.is_empty(),
                        "Resolved monitors map must not be empty"
                    );
                }
                Err(TermonetError::WallpaperNotFound(msg)) => {
                    assert!(!msg.is_empty(), "Error message must not be empty");
                }
                Err(other) => {
                    panic!(
                        "Daemon query must return WallpaperNotFound when offline, got: {other:?}"
                    );
                }
            }

            let curr_res = get_current_wallpaper(&backend, None, None);
            match curr_res {
                Ok(path) => {
                    assert!(
                        !path.as_os_str().is_empty(),
                        "Resolved wallpaper path must not be empty"
                    );
                }
                Err(TermonetError::WallpaperNotFound(msg)) => {
                    assert!(!msg.is_empty(), "Error message must not be empty");
                }
                Err(other) => {
                    panic!(
                        "Current wallpaper query must return WallpaperNotFound when offline, got: {other:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn test_stress_concurrent_auto_query_and_sanitizer() {
        use std::thread;

        let mut handles = Vec::new();
        for thread_idx in 0..30 {
            let h = thread::spawn(move || {
                for iter in 0..50 {
                    let candidate = format!(
                        "   file:///home/user/wallpapers/image_{}_{}.png (fit: contain)   ",
                        thread_idx, iter
                    );
                    let sanitized = sanitize_wallpaper_path(&candidate);
                    assert!(sanitized.is_some_and(|p| {
                        p.to_string_lossy()
                            .starts_with("/home/user/wallpapers/image_")
                    }));

                    let manual_file =
                        format!("/tmp/non_existent_manual_{}_{}.png", thread_idx, iter);
                    let _ = get_wallpaper_monitors(&WallpaperBackend::Manual, Some(&manual_file));
                }
            });
            handles.push(h);
        }

        for h in handles {
            h.join().expect("Concurrent sanitization thread panicked!");
        }
    }

    #[test]
    fn test_disabled_backend_returns_clear_error() {
        #[cfg(not(feature = "wayland"))]
        {
            for backend in [
                WallpaperBackend::Swww,
                WallpaperBackend::Awww,
                WallpaperBackend::Hyprpaper,
                WallpaperBackend::Wpaperd,
                WallpaperBackend::Swaybg,
            ] {
                let err = get_wallpaper_monitors(&backend, None).unwrap_err();
                match err {
                    TermonetError::WallpaperNotFound(msg) => {
                        assert!(
                            msg.contains("'wayland'"),
                            "Expected 'wayland' in disabled backend error, got: {msg}"
                        );
                    }
                    other => panic!("Expected WallpaperNotFound, got: {other:?}"),
                }
            }
        }

        #[cfg(not(feature = "de"))]
        {
            for backend in [WallpaperBackend::Gnome, WallpaperBackend::Kde] {
                let err = get_wallpaper_monitors(&backend, None).unwrap_err();
                match err {
                    TermonetError::WallpaperNotFound(msg) => {
                        assert!(
                            msg.contains("'de'"),
                            "Expected 'de' in disabled backend error, got: {msg}"
                        );
                    }
                    other => panic!("Expected WallpaperNotFound, got: {other:?}"),
                }
            }
        }

        #[cfg(not(feature = "x11"))]
        {
            for backend in [WallpaperBackend::Feh, WallpaperBackend::Nitrogen] {
                let err = get_wallpaper_monitors(&backend, None).unwrap_err();
                match err {
                    TermonetError::WallpaperNotFound(msg) => {
                        assert!(
                            msg.contains("'x11'"),
                            "Expected 'x11' in disabled backend error, got: {msg}"
                        );
                    }
                    other => panic!("Expected WallpaperNotFound, got: {other:?}"),
                }
            }
        }

        #[cfg(all(not(feature = "wayland"), not(feature = "de"), not(feature = "x11")))]
        {
            let err = query_auto_monitors().unwrap_err();
            match err {
                TermonetError::WallpaperNotFound(msg) => {
                    assert!(
                        !msg.is_empty(),
                        "Expected non-empty error when no backends are compiled"
                    );
                }
                other => panic!("Expected WallpaperNotFound, got: {other:?}"),
            }
        }
    }
}
