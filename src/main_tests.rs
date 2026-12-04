#[allow(unused_imports)]
use super::*;

#[test]
fn test_disabled_feature_cli_flags_return_clear_error() {
    #[cfg(not(feature = "registry"))]
    for argv in [
        vec!["termonet", "--install", "kitty"],
        vec!["termonet", "--list-rules"],
        vec!["termonet", "--sync-repos"],
        vec!["termonet", "--remove-rule", "kitty"],
        vec!["termonet", "--update-rules"],
        vec!["termonet", "--reset-rules"],
    ] {
        let owned: Vec<String> = argv.into_iter().map(str::to_string).collect();
        let err = run_with_args(&owned).unwrap_err();
        assert!(
            matches!(err, TermonetError::Config(ref msg) if msg.contains("registry")),
            "Expected TermonetError::Config mentioning 'registry' for {owned:?}, got: {err:?}"
        );
    }

    #[cfg(not(feature = "wallpaper"))]
    {
        let owned = vec!["termonet".to_string(), "--debug-wallpaper".to_string()];
        let err = run_with_args(&owned).unwrap_err();
        assert!(
            matches!(err, TermonetError::Config(ref msg) if msg.contains("wallpaper")),
            "Expected TermonetError::Config mentioning 'wallpaper', got: {err:?}"
        );
    }

    #[cfg(not(feature = "images"))]
    for argv in [
        vec!["termonet", "-w", "foo.png"],
        vec!["termonet", "-a", "-w", "foo.png"],
    ] {
        let owned: Vec<String> = argv.into_iter().map(str::to_string).collect();
        let err = run_with_args(&owned).unwrap_err();
        assert!(
            matches!(err, TermonetError::Config(ref msg) if msg.contains("images")),
            "Expected TermonetError::Config mentioning 'images' for {owned:?}, got: {err:?}"
        );
    }

    #[cfg(not(feature = "tui"))]
    for argv in [vec!["termonet"], vec!["termonet", "--wizard"]] {
        let owned: Vec<String> = argv.into_iter().map(str::to_string).collect();
        let err = run_with_args(&owned).unwrap_err();
        assert!(
            matches!(
                err,
                TermonetError::Config(ref msg)
                    if msg.contains("tui")
                        && msg.contains("-a/--apply")
                        && msg.contains("-c/--color <HEX>")
                        && msg.contains("--help")
                        && msg.contains("-w/--wallpaper <PATH>") == cfg!(feature = "images")
            ),
            "Expected TermonetError::Config with feature-accurate hints for {owned:?}, got: {err:?}"
        );
    }
}

#[cfg(all(feature = "tui", not(feature = "images")))]
#[test]
fn test_tui_launch_with_manual_wallpaper_sets_images_disabled_status() {
    let temp_file = std::env::temp_dir().join(format!(
        "termonet_main_no_images_{}.png",
        std::process::id()
    ));
    std::fs::write(&temp_file, b"fake").unwrap();

    let cfg = AppConfig {
        manual_wallpaper_path: Some(temp_file.display().to_string()),
        ..Default::default()
    };
    let mut state = AppState::new(cfg);
    init_tui_palette_state(&mut state, None, None).unwrap();

    assert!(state.palette.is_some());
    assert!(state.wallpaper_path.is_none());
    assert!(state.status_is_error);
    let msg = state.status_message.as_deref().unwrap();
    assert!(msg.contains("images"), "unexpected status: {msg}");

    let _ = std::fs::remove_file(&temp_file);
}

#[cfg(all(feature = "tui", feature = "images"))]
#[test]
fn test_load_tui_palette_with_cache_hit_and_stale_invalidation() {
    let temp_file = std::env::temp_dir().join(format!(
        "termonet_main_cache_hit_{}.png",
        std::process::id()
    ));
    // Non-image payload proves cache hit avoids invoking the image decoder
    std::fs::write(&temp_file, b"not-a-valid-png-payload").unwrap();

    let current_hash = termonet::config::AppStateCache::compute_hash(&temp_file).unwrap();
    let cache = termonet::config::AppStateCache {
        last_wallpaper_path: Some(temp_file.display().to_string()),
        last_wallpaper_hash: Some(current_hash),
        last_seed_color: Some("#112233".to_string()),
        ..Default::default()
    };

    let (pal, hash) = load_tui_palette_with_cache(&temp_file, Some(&cache))
        .expect("matching fingerprint should hit seed color cache without decoding");
    assert_eq!(
        pal.seed_color,
        termonet::core::RgbColor::new(0x11, 0x22, 0x33)
    );
    assert_eq!(hash.as_deref(), cache.last_wallpaper_hash.as_deref());

    // Stale hash must invalidate cache and fall back to image decoding (which rejects invalid PNG)
    let stale_cache = termonet::config::AppStateCache {
        last_wallpaper_hash: Some("0:0:0".to_string()),
        ..cache
    };
    assert!(
        load_tui_palette_with_cache(&temp_file, Some(&stale_cache)).is_err(),
        "stale cache hash must not bypass image decoding"
    );

    let _ = std::fs::remove_file(&temp_file);
}
