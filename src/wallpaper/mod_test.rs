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
        WallpaperBackend::Mpvpaper,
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
                panic!("Daemon query must return WallpaperNotFound when offline, got: {other:?}");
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

                let manual_file = format!("/tmp/non_existent_manual_{}_{}.png", thread_idx, iter);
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

#[test]
fn test_wallpaper_errors_localize_in_ru_and_en() {
    crate::i18n::with_language(crate::config::Language::Ru, || {
        let err = get_wallpaper_monitors(&WallpaperBackend::Manual, None)
            .expect_err("Expected missing manual path error");
        assert!(
            err.to_string().contains("не указан в конфигурации"),
            "Expected Russian manual path error, got: {err}"
        );
    });

    crate::i18n::with_language(crate::config::Language::En, || {
        let err = get_wallpaper_monitors(&WallpaperBackend::Manual, None)
            .expect_err("Expected missing manual path error");
        assert!(
            err.to_string().contains("not specified in configuration"),
            "Expected English manual path error, got: {err}"
        );
    });
}
