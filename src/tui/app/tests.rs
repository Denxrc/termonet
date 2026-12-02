use crossterm::event::{KeyCode, KeyEvent};

#[cfg(all(not(feature = "wallpaper"), feature = "images"))]
use crate::config::WallpaperBackend;

use super::*;

#[test]
fn test_tui_submit_hex_in_wallpaper_modal_works_without_images() {
    let mut state = AppState::new(AppConfig::default());
    state.open_wallpaper_input();
    for ch in "#385e72".chars() {
        state.handle_key(KeyEvent::from(KeyCode::Char(ch)));
    }
    state.handle_key(KeyEvent::from(KeyCode::Enter));

    assert!(state.wallpaper_input.is_none());
    let expected = crate::core::RgbColor::new(0x38, 0x5e, 0x72);
    assert_eq!(state.custom_seed_color, Some(expected));
    assert_eq!(state.palette.as_ref().map(|p| p.seed_color), Some(expected));

    #[cfg(not(feature = "images"))]
    {
        state.open_wallpaper_input();
        if let Some(ref mut inp) = state.wallpaper_input {
            inp.input.clear();
            inp.cursor_pos = 0;
        }
        for ch in "/tmp/termonet-nonexistent.png".chars() {
            state.handle_key(KeyEvent::from(KeyCode::Char(ch)));
        }
        state.handle_key(KeyEvent::from(KeyCode::Enter));

        let err = state
            .wallpaper_input
            .as_ref()
            .and_then(|w| w.error_msg.as_deref())
            .expect("expected error message when images feature is disabled");
        assert!(
            err.contains("images"),
            "expected error mentioning 'images', got: {err}"
        );
    }
}

#[test]
fn test_tui_initial_programs_catalog_status_matches_registry_feature() {
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_tui_default_programs_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    std::fs::write(
        temp_dir.join("foot.toml"),
        "version = 2\nname = \"Foot\"\ntemplate = \"foot.tmpl\"\noutput_path = \"~/.config/foot/colors.ini\"\n",
    )
    .unwrap();

    let programs = AppState::create_default_programs_from(
        &["foot".to_string()],
        Some(&temp_dir),
        crate::config::Language::En,
    );
    assert_eq!(programs.len(), 1);
    assert_eq!(programs[0].id, "foot");
    #[cfg(not(feature = "registry"))]
    assert_eq!(programs[0].catalog_status, Some(CatalogStatus::LocalCustom));
    #[cfg(feature = "registry")]
    assert_eq!(programs[0].catalog_status, None);

    let state = AppState::new(AppConfig::default());
    for program in &state.programs {
        #[cfg(not(feature = "registry"))]
        assert_eq!(program.catalog_status, Some(CatalogStatus::LocalCustom));
        #[cfg(feature = "registry")]
        assert_eq!(program.catalog_status, None);
    }

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(not(feature = "images"))]
#[test]
fn test_tui_complete_wizard_save_without_images_sets_success_status() {
    let temp_cfg = std::env::temp_dir().join(format!(
        "termonet_wizard_save_no_images_{}.toml",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&temp_cfg);

    let mut state = AppState::new_wizard(AppConfig::default());
    state.custom_config_path = Some(temp_cfg.clone());
    state.complete_wizard_save(AppConfig::default()).unwrap();

    let t = get_translations(state.config.language);
    assert!(!state.is_wizard);
    assert!(!state.status_is_error);
    assert_eq!(
        state.status_message.as_deref(),
        Some(t.wizard_saved_success)
    );

    let _ = std::fs::remove_file(&temp_cfg);
}

#[cfg(not(feature = "registry"))]
#[test]
fn test_tui_refresh_catalog_uses_local_rules_without_registry() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_tui_local_rules_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    std::fs::write(
        temp_dir.join("foot.toml"),
        "version = 2\nname = \"Foot\"\ntemplate = \"foot.tmpl\"\noutput_path = \"~/.config/foot/colors.ini\"\n",
    )
    .unwrap();

    let mut state = AppState::new_wizard(AppConfig::default());
    state.custom_rules_dir = Some(temp_dir.clone());
    state.refresh_catalog();

    assert_eq!(state.programs.len(), 1);
    assert_eq!(state.programs[0].id, "foot");
    assert_eq!(
        state.programs[0].catalog_status,
        Some(CatalogStatus::LocalCustom)
    );
    let wizard = state.wizard_state.as_ref().unwrap();
    assert_eq!(wizard.catalog.len(), 1);
    assert_eq!(wizard.catalog[0].id, "foot");
    assert_eq!(wizard.catalog[0].status, CatalogStatus::LocalCustom);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(not(feature = "wallpaper"))]
#[test]
fn test_tui_reload_wallpaper_reports_missing_feature() {
    let mut state = AppState::new(AppConfig::default());
    let err = state.reload_wallpaper().unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("wallpaper"),
        "expected error mentioning 'wallpaper', got: {msg}"
    );
}

#[cfg(all(not(feature = "wallpaper"), feature = "images"))]
#[test]
fn test_tui_reload_wallpaper_manual_works_without_wallpaper_feature() {
    let temp_file = std::env::temp_dir().join(format!(
        "termonet_tui_manual_img_{}.png",
        std::process::id()
    ));
    let png_bytes = [
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x08, 0xd7, 0x63, 0xf8,
        0xcf, 0xc0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xdd, 0x8d, 0xb0, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    std::fs::write(&temp_file, png_bytes).unwrap();

    let cfg = AppConfig {
        wallpaper_backend: WallpaperBackend::Manual,
        manual_wallpaper_path: Some(temp_file.display().to_string()),
        ..Default::default()
    };
    let mut state = AppState::new(cfg);
    state.reload_wallpaper().unwrap();
    assert!(state.palette.is_some());
    assert_eq!(
        state.wallpaper_path.as_deref(),
        Some(temp_file.to_string_lossy().as_ref())
    );

    let _ = std::fs::remove_file(&temp_file);
}
