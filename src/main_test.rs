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
                        && msg.contains("--preset <NAME>")
                        && msg.contains("--help")
                        && msg.contains("-w/--wallpaper <PATH>") == cfg!(feature = "images")
            ),
            "Expected TermonetError::Config with feature-accurate hints for {owned:?}, got: {err:?}"
        );
    }
}

#[test]
fn test_list_presets_works_under_all_features() {
    let args = vec!["termonet".to_string(), "--list-presets".to_string()];
    run_with_args(&args).expect("--list-presets should succeed under all feature flags");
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
    let cli_args = termonet::cli::CliArgs::default();
    init_tui_palette_state(&mut state, &cli_args, None, None).unwrap();

    assert!(state.palette.is_some());
    assert!(state.wallpaper_path.is_none());
    assert!(state.status_is_error);
    let msg = state.status_message.as_deref().unwrap();
    assert!(msg.contains("images"), "unexpected status: {msg}");

    let _ = std::fs::remove_file(&temp_file);
}

#[cfg(feature = "tui")]
#[test]
fn test_tui_startup_preset_failure_degrades_for_config_and_fails_for_cli() {
    let empty_presets_dir = std::env::temp_dir().join(format!(
        "termonet_main_empty_presets_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&empty_presets_dir);
    std::fs::create_dir_all(&empty_presets_dir).unwrap();

    // 1. Broken/missing config.preset must degrade gracefully to fallback palette with error status
    let cfg = AppConfig {
        preset: Some("missing-config-preset".to_string()),
        ..Default::default()
    };
    let mut state = AppState::new(cfg);
    let default_cli = termonet::cli::CliArgs::default();
    init_tui_palette_state(&mut state, &default_cli, None, Some(&empty_presets_dir))
        .expect("broken config.preset must not lock user out of TUI");
    assert!(state.palette.is_some());
    assert!(state.active_preset.is_none());
    assert!(state.active_preset_hash.is_none());
    assert!(state.status_is_error);
    assert!(
        state
            .status_message
            .as_deref()
            .unwrap_or("")
            .contains("missing-config-preset"),
        "expected status message to mention broken preset, got: {:?}",
        state.status_message
    );

    // 2. Explicit CLI --preset missing must fail fast before launching TUI
    let mut cli_state = AppState::new(AppConfig::default());
    let cli_with_missing = termonet::cli::CliArgs {
        preset: Some(termonet::cli::PresetArg::Named("missing".to_string())),
        ..Default::default()
    };
    let err = init_tui_palette_state(
        &mut cli_state,
        &cli_with_missing,
        None,
        Some(&empty_presets_dir),
    )
    .expect_err("explicit CLI --preset missing must fail fast");
    assert!(
        matches!(err, TermonetError::Config(ref msg) if msg.contains("missing")),
        "unexpected error: {err:?}"
    );

    let _ = std::fs::remove_dir_all(&empty_presets_dir);
}

#[cfg(feature = "tui")]
#[test]
fn test_tui_startup_session_overrides_do_not_mutate_config() {
    use termonet::core::{PaletteOptions, SchemeVariant};

    let cfg = AppConfig {
        scheme_variant: SchemeVariant::Content,
        contrast_level: 0.0,
        create_backups: true,
        ..Default::default()
    };
    let mut state = AppState::new(cfg);
    let cli_args = termonet::cli::CliArgs {
        color: Some("#385e72".to_string()),
        variant: Some(SchemeVariant::Vibrant),
        contrast: Some(0.5),
        no_backup: true,
        ..Default::default()
    };

    init_tui_palette_state(&mut state, &cli_args, None, None).unwrap();

    // Session fields reflect CLI overrides
    assert_eq!(state.session_scheme_variant, Some(SchemeVariant::Vibrant));
    assert_eq!(state.session_contrast_level, Some(0.5));
    assert_eq!(state.session_create_backups, Some(false));
    assert!(!state.effective_create_backups());
    let expected_opts = PaletteOptions {
        variant: SchemeVariant::Vibrant,
        contrast_level: 0.5,
    };
    assert_eq!(state.effective_palette_options(), expected_opts);

    // Underlying AppConfig remains untouched
    assert_eq!(state.config.scheme_variant, SchemeVariant::Content);
    assert_eq!(state.config.contrast_level, 0.0);
    assert!(state.config.create_backups);

    // Generated palette uses effective session options
    let expected_palette = GeneratedPalette::from_seed_color_with_options(
        material_colors::color::Rgb::new(0x38, 0x5e, 0x72),
        expected_opts,
    );
    assert_eq!(state.palette.as_ref(), Some(&expected_palette));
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

    let (pal, hash, candidates) = load_tui_palette_with_cache(
        &temp_file,
        Some(&cache),
        termonet::core::PaletteOptions::default(),
    )
    .expect("matching fingerprint should hit seed color cache without decoding");
    let seed_rgb = termonet::core::RgbColor::new(0x11, 0x22, 0x33);
    assert_eq!(pal.seed_color, seed_rgb);
    assert_eq!(hash.as_deref(), cache.last_wallpaper_hash.as_deref());
    assert_eq!(candidates, vec![seed_rgb]);

    // Cache hit with cached seed candidates must populate them without decoding and keep seed_rgb at index 0
    let mut cache_with_candidates = cache.clone();
    let alt_a = termonet::core::RgbColor::new(0xaa, 0xbb, 0xcc);
    let alt_b = termonet::core::RgbColor::new(0x44, 0x55, 0x66);
    cache_with_candidates.set_seed_candidates(&[alt_a, seed_rgb, alt_b]);
    let (pal2, hash2, candidates2) = load_tui_palette_with_cache(
        &temp_file,
        Some(&cache_with_candidates),
        termonet::core::PaletteOptions::default(),
    )
    .expect("cache hit with candidates should avoid decoding");
    assert_eq!(pal2.seed_color, seed_rgb);
    assert_eq!(hash2.as_deref(), cache.last_wallpaper_hash.as_deref());
    assert_eq!(candidates2, vec![seed_rgb, alt_a, alt_b]);

    // Stale hash must invalidate cache and fall back to image decoding (which rejects invalid PNG)
    let stale_cache = termonet::config::AppStateCache {
        last_wallpaper_hash: Some("0:0:0".to_string()),
        ..cache
    };
    assert!(
        load_tui_palette_with_cache(
            &temp_file,
            Some(&stale_cache),
            termonet::core::PaletteOptions::default(),
        )
        .is_err(),
        "stale cache hash must not bypass image decoding"
    );

    let _ = std::fs::remove_file(&temp_file);
}
