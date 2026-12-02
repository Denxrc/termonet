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
