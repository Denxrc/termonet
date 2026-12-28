use super::*;
use crate::config::{AppConfig, DisplayServer, WallpaperBackend};
use crate::core::{GeneratedPalette, RgbColor};
use crate::tui::app::{
    ActiveModal, AppState, EnvSubStep, PreviewRightPane, ThemeControlRow, WizardStep,
};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::style::Color;

#[test]
fn test_wizard_render_all_steps() {
    let backend = TestBackend::new(100, 30);
    let mut terminal = Terminal::new(backend).expect("failed to create test terminal");

    let config = AppConfig::default();
    let mut state = AppState::new_wizard(config);

    let wizard_steps = [
        WizardStep::Language,
        WizardStep::Appearance,
        WizardStep::Environment,
        WizardStep::Programs,
        WizardStep::Finish,
    ];

    for step in wizard_steps {
        if let Some(ref mut w) = state.wizard_state {
            w.step = step;
        }
        terminal
            .draw(|f| {
                views::render_wizard(f, f.area(), &state);
            })
            .expect("draw wizard step succeeded");
    }
}

#[test]
fn test_wizard_key_navigation_and_toggle() {
    let config = AppConfig::default();
    let mut state = AppState::new_wizard(config);

    assert!(state.is_wizard);
    assert_eq!(
        state.wizard_state.as_ref().unwrap().step,
        WizardStep::Language
    );

    // Right arrow to Step 2 (Appearance)
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Right,
    ));
    assert_eq!(
        state.wizard_state.as_ref().unwrap().step,
        WizardStep::Appearance
    );

    // Press '3' to jump to Step 3 (Environment)
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('3'),
    ));
    assert_eq!(
        state.wizard_state.as_ref().unwrap().step,
        WizardStep::Environment
    );

    // Left arrow back to Step 2
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Left,
    ));
    assert_eq!(
        state.wizard_state.as_ref().unwrap().step,
        WizardStep::Appearance
    );
}

#[test]
fn test_open_settings_from_main_and_cancel_esc() {
    let config = AppConfig::default();
    let mut state = AppState::new(config);

    assert!(!state.is_wizard);
    assert!(state.active_modal.is_none());

    // Press 's' to open compact System Settings modal (not full Wizard)
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('s'),
    ));
    assert!(!state.is_wizard);
    assert!(matches!(state.active_modal, Some(ActiveModal::Settings(_))));

    // Press 'Esc' to close Settings modal and stay in main interface
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Esc,
    ));
    assert!(state.active_modal.is_none());
    assert!(state.is_running);

    // Opening full Wizard from main sets opened_from_main and Esc returns to main
    state.open_wizard_from_main();
    assert!(state.is_wizard);
    assert!(state.wizard_state.as_ref().unwrap().opened_from_main);

    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Esc,
    ));
    assert!(!state.is_wizard);
    assert!(state.is_running);
}

#[test]
fn test_wizard_render_both_languages() {
    let backend = TestBackend::new(100, 30);
    let mut terminal = Terminal::new(backend).expect("failed to create test terminal");

    for lang in [crate::config::Language::Ru, crate::config::Language::En] {
        let t = get_translations(lang);
        let config = AppConfig {
            language: lang,
            ..Default::default()
        };
        let mut state = AppState::new_wizard(config);

        for (step, expected_title) in [
            (WizardStep::Language, t.wizard.lang_title),
            (WizardStep::Appearance, t.wizard.appearance_title),
            (WizardStep::Environment, t.wizard.env_title),
            (WizardStep::Programs, t.wizard.programs_title),
            (WizardStep::Finish, t.wizard.finish_title),
        ] {
            if let Some(ref mut w) = state.wizard_state {
                w.step = step;
            }
            terminal
                .draw(|f| {
                    views::render_wizard(f, f.area(), &state);
                })
                .expect("draw wizard step in language succeeded");
            let buf = terminal.backend().buffer();
            let text: String = buf.content.iter().map(|c| c.symbol()).collect();
            assert!(
                text.contains(expected_title.trim()),
                "Wizard {step:?} ({lang:?}) should contain title '{}'",
                expected_title.trim()
            );
        }
    }
}

#[test]
fn test_wallpaper_input_flow() {
    let config = AppConfig::default();
    let mut state = AppState::new(config);
    state.current_step = Step::Theme;

    assert!(state.wallpaper_input().is_none());

    // Press 'w' to open wallpaper input
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('w'),
    ));
    assert!(state.wallpaper_input().is_some());

    // Clear pre-filled input and type new path
    if let Some(ActiveModal::WallpaperInput(ref mut inp)) = state.active_modal {
        inp.input.clear();
        inp.cursor_pos = 0;
    }

    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('a'),
    ));
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('b'),
    ));
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('c'),
    ));

    assert_eq!(state.wallpaper_input().unwrap().input, "abc");

    // Backspace
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Backspace,
    ));
    assert_eq!(state.wallpaper_input().unwrap().input, "ab");

    // Esc cancels modal
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Esc,
    ));
    assert!(state.wallpaper_input().is_none());
}

#[test]
fn test_palette_enter_does_not_open_input_modal() {
    let temp_cfg = std::env::temp_dir().join(format!(
        "termonet_test_theme_enter_{}.toml",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&temp_cfg);

    let config = AppConfig::default();
    let mut state = AppState::new(config);
    state.custom_config_path = Some(temp_cfg.clone());
    state.current_step = Step::Theme;

    // Press Enter on row 0 (Mode) in Theme step -> cycles mode, does NOT open wallpaper input modal
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Enter,
    ));
    assert!(state.wallpaper_input().is_none());

    // Press 'w' in Theme step -> opens wallpaper input modal
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('w'),
    ));
    assert!(state.wallpaper_input().is_some());

    let _ = std::fs::remove_file(&temp_cfg);
}

#[test]
fn test_wizard_finish_step_space_saves() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_wizard_space_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    let cfg_path = temp_dir.join("config.toml");

    let config = AppConfig::default();
    let mut state = AppState::new_wizard(config);
    state.custom_config_path = Some(cfg_path.clone());

    // Jump to Step 5 (Finish)
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('5'),
    ));
    assert_eq!(
        state.wizard_state.as_ref().unwrap().step,
        WizardStep::Finish
    );

    // Space triggers finish_wizard
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char(' '),
    ));
    assert!(!state.is_wizard);
    assert!(cfg_path.exists());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_wizard_finish_step_backup_selection() {
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_wizard_backup_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    let cfg_path = temp_dir.join("config.toml");

    let config = AppConfig::default();
    let mut state = AppState::new_wizard(config);
    state.custom_config_path = Some(cfg_path.clone());

    // Jump to Step 5 (Finish)
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('5'),
    ));
    assert_eq!(
        state.wizard_state.as_ref().unwrap().step,
        WizardStep::Finish
    );
    assert_eq!(state.wizard_state.as_ref().unwrap().selected_idx, 2); // Default focused on Save button
    assert!(!state.wizard_state.as_ref().unwrap().config.create_backups);

    // Move Up to Safe Mode (index 1)
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Up,
    ));
    assert_eq!(state.wizard_state.as_ref().unwrap().selected_idx, 1);

    // Press Space to toggle
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char(' '),
    ));
    assert!(state.wizard_state.as_ref().unwrap().config.create_backups);

    // Move Up to Clean Mode (index 0)
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Up,
    ));
    assert_eq!(state.wizard_state.as_ref().unwrap().selected_idx, 0);

    // Press Enter on Clean Mode: selects Clean mode and auto-focuses Save button (index 2)
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Enter,
    ));
    assert!(!state.wizard_state.as_ref().unwrap().config.create_backups);
    assert_eq!(state.wizard_state.as_ref().unwrap().selected_idx, 2);

    // Press Enter on Save button: finishes wizard
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Enter,
    ));
    assert!(!state.is_wizard);
    assert!(!state.config.create_backups);
    assert!(cfg_path.exists());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_wizard_multi_monitor_flow() {
    use crate::tui::app::EnvSubStep;
    use std::path::PathBuf;

    let config = AppConfig::default();
    let mut state = AppState::new_wizard(config);

    // Step 1: Jump to Step 3 (Environment)
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('3'),
    ));
    let wizard = state.wizard_state.as_ref().unwrap();
    assert_eq!(wizard.step, WizardStep::Environment);
    assert_eq!(wizard.env_substep, EnvSubStep::ServerAndBackend);

    // Inject discovered divergent monitors into wizard state
    if let Some(ref mut w) = state.wizard_state {
        w.discovered_monitors = Some(vec![
            ("DP-1".into(), PathBuf::from("/wallpaper_dp.png")),
            ("HDMI-A-1".into(), PathBuf::from("/wallpaper_hdmi.png")),
        ]);
        w.env_substep = EnvSubStep::Monitors;
        w.selected_idx = 0;
        w.config.primary_monitor = Some("DP-1".into());
    }

    // Test cursor move down
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Down,
    ));
    assert_eq!(state.wizard_state.as_ref().unwrap().selected_idx, 1);

    // Test selection with Space
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char(' '),
    ));
    assert_eq!(
        state
            .wizard_state
            .as_ref()
            .unwrap()
            .config
            .primary_monitor
            .as_deref(),
        Some("HDMI-A-1")
    );

    // Advance Right -> should move to Programs
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Right,
    ));
    assert_eq!(
        state.wizard_state.as_ref().unwrap().step,
        WizardStep::Programs
    );

    // Move Left -> should return to Environment in EnvSubStep::Monitors
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Left,
    ));
    assert_eq!(
        state.wizard_state.as_ref().unwrap().step,
        WizardStep::Environment
    );
    assert_eq!(
        state.wizard_state.as_ref().unwrap().env_substep,
        EnvSubStep::Monitors
    );
    assert_eq!(state.wizard_state.as_ref().unwrap().selected_idx, 1);

    // Move Left again -> should return to ServerAndBackend
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Left,
    ));
    assert_eq!(
        state.wizard_state.as_ref().unwrap().step,
        WizardStep::Environment
    );
    assert_eq!(
        state.wizard_state.as_ref().unwrap().env_substep,
        EnvSubStep::ServerAndBackend
    );

    // Move Left again -> should return to Appearance
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Left,
    ));
    assert_eq!(
        state.wizard_state.as_ref().unwrap().step,
        WizardStep::Appearance
    );
}

#[test]
fn test_wizard_dynamic_backend_options() {
    let config = AppConfig::default(); // default display server is Wayland
    let mut wizard = WizardState::new(config);
    wizard.step = WizardStep::Environment;
    wizard.env_substep = EnvSubStep::ServerAndBackend;

    let expected_wayland = 2 + DisplayServer::Wayland.supported_backends().len();
    assert_eq!(wizard.max_options(), expected_wayland);
    #[cfg(all(feature = "wayland", feature = "x11", feature = "de"))]
    assert_eq!(wizard.max_options(), 12);

    // Switch to X11
    wizard.config.display_server = DisplayServer::X11;
    let expected_x11 = 2 + DisplayServer::X11.supported_backends().len();
    assert_eq!(wizard.max_options(), expected_x11);
    #[cfg(all(feature = "wayland", feature = "x11", feature = "de"))]
    assert_eq!(wizard.max_options(), 8);
}

#[test]
fn test_wizard_server_switch_clamps_index_and_resets_backend() {
    let mut state = AppState::new_wizard(AppConfig::default());
    if let Some(ref mut wizard) = state.wizard_state {
        wizard.step = WizardStep::Environment;
        wizard.env_substep = EnvSubStep::ServerAndBackend;
        wizard.config.display_server = DisplayServer::Wayland;
        wizard.config.wallpaper_backend = WallpaperBackend::Swww; // Wayland-only
        wizard.selected_idx = 10; // near bottom of Wayland list
    }

    // Switch to X11 (selected_idx 1)
    if let Some(ref mut wizard) = state.wizard_state {
        wizard.selected_idx = 1;
    }
    state.toggle_wizard_option();

    let wizard = state.wizard_state.as_ref().unwrap();
    assert_eq!(wizard.config.display_server, DisplayServer::X11);
    let expected_backend = DisplayServer::X11
        .supported_backends()
        .first()
        .copied()
        .unwrap_or(WallpaperBackend::Manual);
    assert_eq!(wizard.config.wallpaper_backend, expected_backend);
    assert!(wizard.selected_idx < wizard.max_options());
}

#[test]
fn test_tui_manual_hex_input_generates_palette() {
    let mut state = AppState::new(AppConfig::default());
    assert!(state.custom_seed_color.is_none());

    // User types "#e63946" in manual input modal
    let success = state.apply_manual_wallpaper("#e63946");
    assert!(success);
    assert_eq!(
        state.custom_seed_color,
        Some(RgbColor::new(0xe6, 0x39, 0x46))
    );
    assert_eq!(state.wallpaper_path, None);
    assert!(state.palette.is_some());
    assert_eq!(
        state.palette.as_ref().unwrap().seed_color,
        RgbColor::new(0xe6, 0x39, 0x46)
    );
}

#[cfg(feature = "images")]
#[test]
fn test_manual_relative_wallpaper_resolves_and_saves_absolute() {
    let cwd = std::env::current_dir().unwrap();
    let rel_dir = std::path::PathBuf::from("target/termonet_rel_wall_test");
    std::fs::create_dir_all(&rel_dir).unwrap();
    let img_rel = rel_dir.join(format!("wall_{}.png", std::process::id()));
    let img_abs = crate::config::paths::AppPaths::normalize_lexical(&cwd.join(&img_rel));
    let mut img = image::RgbImage::new(4, 4);
    for px in img.pixels_mut() {
        *px = image::Rgb([0x22, 0x88, 0xcc]);
    }
    img.save(&img_abs).unwrap();

    let mut state = AppState::new_wizard(AppConfig::default());
    let input = format!("./{}", img_rel.display());
    let ok = state.apply_manual_wallpaper(&input);
    let _ = std::fs::remove_file(&img_abs);
    let _ = std::fs::remove_dir(&rel_dir);

    assert!(ok, "Relative wallpaper path should resolve and decode");
    let expected = img_abs.display().to_string();
    assert_eq!(state.wallpaper_path.as_deref(), Some(expected.as_str()));
    assert_eq!(
        state
            .wizard_state
            .as_ref()
            .and_then(|w| w.config.manual_wallpaper_path.as_deref()),
        Some(expected.as_str())
    );
}

#[test]
fn test_render_wizard_monitors_substep() {
    let backend = TestBackend::new(100, 30);
    let mut terminal = Terminal::new(backend).expect("failed to create test terminal");

    let config = AppConfig::default();
    let mut state = AppState::new_wizard(config);
    if let Some(ref mut w) = state.wizard_state {
        w.step = WizardStep::Environment;
        w.env_substep = crate::tui::app::EnvSubStep::Monitors;
        w.discovered_monitors = Some(vec![
            ("DP-1".into(), std::path::PathBuf::from("/path/to/dp.png")),
            (
                "HDMI-A-1".into(),
                std::path::PathBuf::from("/path/to/hdmi.png"),
            ),
        ]);
        w.config.primary_monitor = Some("DP-1".into());
    }

    terminal
        .draw(|f| {
            views::render_wizard(f, f.area(), &state);
        })
        .expect("draw wizard monitors substep succeeded");
    let text: String = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(
        text.contains("DP-1") && text.contains("HDMI-A-1"),
        "Monitors substep must display discovered monitor names"
    );
}

#[cfg(feature = "images")]
#[test]
fn test_palette_tab_cycles_monitors() {
    let temp_dir = std::env::temp_dir();
    let pid = std::process::id();
    let file_dp = temp_dir.join(format!("termonet_test_tab_dp_{pid}.png"));
    let file_hdmi = temp_dir.join(format!("termonet_test_tab_hdmi_{pid}.png"));

    let png_bytes = [
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x08, 0xd7, 0x63, 0xf8,
        0xcf, 0xc0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xdd, 0x8d, 0xb0, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    std::fs::write(&file_dp, png_bytes).unwrap();
    std::fs::write(&file_hdmi, png_bytes).unwrap();

    let config = AppConfig::default();
    let mut state = AppState::new(config);
    state.current_step = Step::Theme;
    state.active_monitors = vec![
        ("DP-1".into(), file_dp.clone()),
        ("HDMI-A-1".into(), file_hdmi.clone()),
    ];
    state.current_monitor_idx = 0;
    state.wallpaper_path = Some(file_dp.display().to_string());

    // Press Tab to cycle to HDMI-A-1
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Tab,
    ));
    assert_eq!(state.current_monitor_idx, 1);
    assert_eq!(state.config.primary_monitor.as_deref(), Some("HDMI-A-1"));
    assert_eq!(
        state.wallpaper_path.as_deref(),
        Some(file_hdmi.to_str().unwrap())
    );

    // Press 'm' to cycle back to DP-1
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('m'),
    ));
    assert_eq!(state.current_monitor_idx, 0);
    assert_eq!(state.config.primary_monitor.as_deref(), Some("DP-1"));
    assert_eq!(
        state.wallpaper_path.as_deref(),
        Some(file_dp.to_str().unwrap())
    );

    let _ = std::fs::remove_file(file_dp);
    let _ = std::fs::remove_file(file_hdmi);
}

#[test]
fn test_render_palette_with_multi_monitors() {
    let backend = TestBackend::new(140, 30);
    let mut terminal = Terminal::new(backend).expect("failed to create test terminal");

    let config = AppConfig::default();
    let mut state = AppState::new(config);
    let seed = material_colors::color::Rgb::new(0x42, 0x85, 0xf4);
    state.palette = Some(crate::core::GeneratedPalette::from_seed_color_with_options(
        seed,
        crate::core::PaletteOptions::default(),
    ));
    state.active_monitors = vec![
        ("DP-1".into(), std::path::PathBuf::from("/path/to/dp.png")),
        (
            "HDMI-A-1".into(),
            std::path::PathBuf::from("/path/to/hdmi.png"),
        ),
    ];
    state.current_monitor_idx = 0;

    terminal
        .draw(|f| {
            views::render_theme(f, f.area(), &state);
        })
        .expect("draw theme with multi-monitors succeeded");

    let buffer = terminal.backend().buffer();
    let rendered: String = (0..30)
        .flat_map(|y| (0..140).map(move |x| buffer[(x, y)].symbol()))
        .collect();
    assert!(
        rendered.contains("DP-1") && rendered.contains("HDMI-A-1"),
        "Theme controls should render active monitor pills"
    );
}

#[test]
fn test_render_palette_with_input_modal() {
    let backend = TestBackend::new(100, 30);
    let mut terminal = Terminal::new(backend).expect("failed to create test terminal");

    let config = AppConfig::default();
    let mut state = AppState::new(config);
    let seed = material_colors::color::Rgb::new(0x42, 0x85, 0xf4);
    state.palette = Some(crate::core::GeneratedPalette::from_seed_color_with_options(
        seed,
        crate::core::PaletteOptions::default(),
    ));
    state.open_wallpaper_input();

    terminal
        .draw(|f| {
            views::render_theme(f, f.area(), &state);
            views::render_active_modal(f, f.area(), &state);
        })
        .expect("draw theme with wallpaper modal succeeded");
    let text: String = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(
        text.contains('╭') && text.contains("> "),
        "Wallpaper input modal must render rounded border and prompt cursor"
    );
}

#[test]
fn test_apply_theme_execution() {
    let temp_dir = std::env::temp_dir().join(format!("termonet_test_apply_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let kitty_conf = temp_dir.join("kitty.conf");
    std::fs::write(&kitty_conf, "font_size 11.0\n").unwrap();
    std::fs::write(
        temp_dir.join("kitty.tmpl"),
        "background {{ terminal.background.hex }}\n",
    )
    .unwrap();

    let custom_rule = crate::template::ProgramRule {
        id: String::new(),
        version: 2,
        name: "TestKitty".to_string(),
        template: "kitty.tmpl".to_string(),
        output_path: temp_dir.join("colors-termonet.conf"),
        target_config: Some(kitty_conf.clone()),
        import_line: Some("include colors-termonet.conf".to_string()),
        import_position: crate::template::ImportPosition::Bottom,
        reload_cmd: None,
        comment_style: Some(crate::template::CommentStyle::Hash),
        files: vec![],
        patches: vec![],
    };

    let config = AppConfig {
        language: crate::config::Language::En,
        ..Default::default()
    };
    let mut state = AppState::new(config);
    state.custom_config_path = Some(temp_dir.join("config.toml"));
    state.custom_state_path = Some(temp_dir.join("state.toml"));
    state.custom_templates_dir = Some(temp_dir.clone());
    let seed = material_colors::color::Rgb::new(0x42, 0x85, 0xf4);
    state.palette = Some(crate::core::GeneratedPalette::from_seed_color_with_options(
        seed,
        crate::core::PaletteOptions::default(),
    ));

    state.programs = vec![ProgramItem {
        id: "testkitty".to_string(),
        name: "TestKitty".to_string(),
        output_path: temp_dir.join("colors-termonet.conf").display().to_string(),
        extra_targets: Vec::new(),
        enabled: true,
        reload_cmd: None,
        reload_desc: None,
        hook_enabled: false,
        rule: Some(custom_rule),
        catalog_status: None,
    }];

    state.current_step = Step::Apply;
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Enter,
    ));

    assert!(
        state
            .status_message
            .as_ref()
            .unwrap()
            .contains("successfully")
    );
    assert!(!state.status_is_error);
    assert!(temp_dir.join("colors-termonet.conf").exists());

    // Verify Status line is actually visible inside unified global status bar
    let backend = TestBackend::new(100, 24);
    let mut terminal = Terminal::new(backend).expect("failed to create test terminal");
    terminal
        .draw(|f| {
            let chunks = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Length(1), Constraint::Min(8)])
                .split(f.area());
            render_status_bar(f, chunks[0], &state);
            views::render_apply(f, chunks[1], &state);
        })
        .unwrap();
    let buffer = terminal.backend().buffer();
    let mut rendered_text = String::new();
    for y in 0..6 {
        for x in 0..100 {
            rendered_text.push_str(buffer[(x, y)].symbol());
        }
        rendered_text.push('\n');
    }
    assert!(
        rendered_text.contains("Theme applied"),
        "Status line must be visible in unified status bar, got:\n{rendered_text}"
    );

    let target_content = std::fs::read_to_string(&kitty_conf).unwrap();
    assert!(target_content.contains("# >>> termonet colors >>>"));
    assert!(target_content.contains("include colors-termonet.conf"));
    assert!(target_content.contains("# <<< termonet colors <<<"));

    // Clean up
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_footer_hints_per_step() {
    use crate::config::TuiStyle;

    let backend = TestBackend::new(120, 30);
    let mut terminal = Terminal::new(backend).expect("failed to create test terminal");

    for style in [TuiStyle::Expressive, TuiStyle::Classic] {
        let config = AppConfig {
            tui_style: style,
            ..Default::default()
        };
        let mut state = AppState::new(config);

        for step in [Step::Theme, Step::Preview, Step::Apps, Step::Apply] {
            state.current_step = step;
            terminal
                .draw(|f| {
                    render_footer(f, f.area(), &state);
                })
                .expect("draw footer succeeded");

            let buffer = terminal.backend().buffer();
            let footer_row: String = (0..120).map(|x| buffer[(x, 0)].symbol()).collect();

            match style {
                TuiStyle::Expressive => {
                    assert!(
                        footer_row.contains(" · "),
                        "Expressive footer should use · separators"
                    );
                    assert!(
                        footer_row.contains("· s ") && footer_row.contains("· F1/? "),
                        "Expressive footer should contain s and F1/?"
                    );
                    assert!(
                        footer_row.contains("· q "),
                        "Expressive footer should contain q"
                    );
                    assert!(
                        !footer_row.contains("[s]") && !footer_row.contains("[q]"),
                        "Expressive footer must not contain Classic brackets: '{footer_row}'"
                    );
                    match step {
                        Step::Theme => {
                            assert!(footer_row.contains("· Enter "));
                            assert_eq!(footer_row.contains("· r "), cfg!(feature = "wallpaper"));
                        }
                        Step::Preview => {
                            assert!(footer_row.contains("· Tab "));
                        }
                        Step::Apps => {
                            assert!(footer_row.contains("· Space "));
                            assert!(footer_row.contains("· x "));
                            assert_eq!(footer_row.contains("· u "), cfg!(feature = "registry"));
                            assert_eq!(footer_row.contains("· d "), cfg!(feature = "registry"));
                        }
                        Step::Apply => {
                            assert!(footer_row.contains("· Enter "));
                        }
                    }
                }
                TuiStyle::Classic => {
                    assert!(footer_row.contains("[s]"), "Footer should contain [s]");
                    assert!(
                        footer_row.contains("[F1/?]"),
                        "Footer should contain [F1/?]"
                    );
                    assert!(footer_row.contains("[q]"), "Footer should contain [q]");

                    match step {
                        Step::Theme => {
                            assert!(
                                footer_row.contains("[Enter]"),
                                "Theme footer should contain [Enter]"
                            );
                            assert_eq!(
                                footer_row.contains("[r]"),
                                cfg!(feature = "wallpaper"),
                                "Theme footer [r] hint should match wallpaper feature"
                            );
                        }
                        Step::Preview => {
                            assert!(
                                footer_row.contains("[Tab]"),
                                "Preview footer should contain [Tab]"
                            );
                        }
                        Step::Apps => {
                            assert!(
                                footer_row.contains("[Space]"),
                                "Apps footer should contain [Space]"
                            );
                            assert!(footer_row.contains("[x]"), "Apps footer should contain [x]");
                            assert_eq!(footer_row.contains("[u]"), cfg!(feature = "registry"));
                            assert_eq!(footer_row.contains("[d]"), cfg!(feature = "registry"));
                        }
                        Step::Apply => {
                            assert!(
                                footer_row.contains("[Enter]"),
                                "Apply footer should contain [Enter]"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn test_ui_colors_respect_tui_theme() {
    let seed = material_colors::color::Rgb::new(0x21, 0x96, 0xf3);
    let palette = GeneratedPalette::from_seed_color_with_options(
        seed,
        crate::core::PaletteOptions::default(),
    );

    let dark_config = AppConfig {
        tui_theme: crate::config::TuiTheme::Dark,
        ..Default::default()
    };
    let mut dark_state = AppState::new(dark_config);
    dark_state.palette = Some(palette.clone());

    assert!(dark_state.is_dark_mode());
    let (dark_prim, dark_sec) = dark_state.ui_colors();
    assert_eq!(dark_prim, Color::from(palette.dark.primary));
    assert_eq!(dark_sec, Color::from(palette.dark.secondary));

    let light_config = AppConfig {
        tui_theme: crate::config::TuiTheme::Light,
        ..Default::default()
    };
    let mut light_state = AppState::new(light_config);
    light_state.palette = Some(palette.clone());

    assert!(!light_state.is_dark_mode());
    let (light_prim, light_sec) = light_state.ui_colors();
    assert_eq!(light_prim, Color::from(palette.light.primary));
    assert_eq!(light_sec, Color::from(palette.light.secondary));
    assert_ne!(dark_prim, light_prim);
}

#[test]
fn test_stress_wizard_state_index_overflow_protection() {
    use crate::tui::app::{EnvSubStep, WizardState, WizardStep};

    let mut wizard = WizardState::new(AppConfig::default());
    wizard.step = WizardStep::Environment;
    wizard.env_substep = EnvSubStep::Monitors;
    wizard.discovered_monitors = None;
    assert_eq!(wizard.max_options(), 0);

    wizard.discovered_monitors = Some(Vec::new());
    assert_eq!(wizard.max_options(), 0);

    wizard.selected_idx = usize::MAX;
    let mut state = AppState::new_wizard(AppConfig::default());
    state.wizard_state = Some(wizard);

    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char(' '),
    ));
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Enter,
    ));
    assert!(state.wizard_state.is_some());
}

#[test]
fn test_stress_app_state_cycling_with_empty_or_single_monitors() {
    let mut state = AppState::new(AppConfig::default());
    state.current_step = Step::Theme;

    // 1. Zero monitors: cycle must be a safe no-op
    state.active_monitors.clear();
    state.current_monitor_idx = 999;
    state.cycle_monitor_wallpaper();
    assert_eq!(state.current_monitor_idx, 999);

    // 2. Single monitor: cycle must also be a safe no-op
    state.active_monitors = vec![("DP-1".into(), std::path::PathBuf::from("/fake.png"))];
    state.current_monitor_idx = 0;
    state.cycle_monitor_wallpaper();
    assert_eq!(state.current_monitor_idx, 0);

    // 3. Overflow index wrap-around: current_monitor_idx starting beyond active_monitors.len()
    state.active_monitors = vec![
        ("DP-1".into(), std::path::PathBuf::from("/a.png")),
        ("HDMI-1".into(), std::path::PathBuf::from("/b.png")),
    ];
    state.current_monitor_idx = 100;
    state.cycle_monitor_wallpaper(); // (100 + 1) % 2 == 1
    assert_eq!(state.current_monitor_idx, 1);
}

#[test]
fn test_stress_wallpaper_input_modal_typing_and_backspacing() {
    let mut state = AppState::new(AppConfig::default());
    state.open_wallpaper_input();
    assert!(state.wallpaper_input().is_some());

    // Type 10,000 characters
    for i in 0..10_000 {
        let ch = (b'a' + (i % 26) as u8) as char;
        state.handle_key(crossterm::event::KeyEvent::from(
            crossterm::event::KeyCode::Char(ch),
        ));
    }
    assert_eq!(state.wallpaper_input().unwrap().input.len(), 10_000);

    // Navigate Left 5,000 times
    for _ in 0..5_000 {
        state.handle_key(crossterm::event::KeyEvent::from(
            crossterm::event::KeyCode::Left,
        ));
    }
    assert_eq!(state.wallpaper_input().unwrap().cursor_pos, 5_000);

    // Hit Home
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Home,
    ));
    assert_eq!(state.wallpaper_input().unwrap().cursor_pos, 0);

    // Delete at index 0 1,000 times
    for _ in 0..1_000 {
        state.handle_key(crossterm::event::KeyEvent::from(
            crossterm::event::KeyCode::Delete,
        ));
    }
    assert_eq!(state.wallpaper_input().unwrap().input.len(), 9_000);

    // Hit End
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::End,
    ));
    assert_eq!(state.wallpaper_input().unwrap().cursor_pos, 9_000);

    // Backspace 15,000 times (more than length) -> cursor must stay at 0, no panic
    for _ in 0..15_000 {
        state.handle_key(crossterm::event::KeyEvent::from(
            crossterm::event::KeyCode::Backspace,
        ));
    }
    assert_eq!(state.wallpaper_input().unwrap().cursor_pos, 0);
    assert!(state.wallpaper_input().unwrap().input.is_empty());
}

#[test]
fn test_cyrillic_and_emoji_modal_input_utf8_boundaries() {
    let mut state = AppState::new(AppConfig::default());
    state.open_wallpaper_input();

    // Type Russian word "обои"
    for c in "обои".chars() {
        state.handle_key(crossterm::event::KeyEvent::from(
            crossterm::event::KeyCode::Char(c),
        ));
    }
    let input_state = state.wallpaper_input().unwrap();
    assert_eq!(input_state.input, "обои");
    assert_eq!(input_state.cursor_pos, "обои".len());

    // Navigate Left twice
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Left,
    ));
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Left,
    ));
    let cur = state.wallpaper_input().unwrap().cursor_pos;
    assert!(state.wallpaper_input().unwrap().input.is_char_boundary(cur));

    // Backspace removes one char safely
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Backspace,
    ));
    let input_state2 = state.wallpaper_input().unwrap();
    assert_eq!(input_state2.input, "оои");
    assert!(input_state2.input.is_char_boundary(input_state2.cursor_pos));
}

#[test]
fn test_stress_fuzzing_tui_key_router() {
    let mut state = AppState::new(AppConfig::default());

    let strange_keys = [
        crossterm::event::KeyCode::F(1),
        crossterm::event::KeyCode::F(12),
        crossterm::event::KeyCode::Null,
        crossterm::event::KeyCode::PageUp,
        crossterm::event::KeyCode::PageDown,
        crossterm::event::KeyCode::Insert,
        crossterm::event::KeyCode::BackTab,
        crossterm::event::KeyCode::Char('\0'),
        crossterm::event::KeyCode::Char('я'),
        crossterm::event::KeyCode::Char('🚀'),
    ];

    for i in 0..5_000 {
        let key = strange_keys[i % strange_keys.len()];
        state.handle_key(crossterm::event::KeyEvent::from(key));
    }
    assert!(state.is_running);
}

#[test]
fn test_settings_esc_rolls_back_changes_and_respects_empty_programs() {
    let initial_config = AppConfig {
        language: crate::config::Language::Ru,
        tui_theme: crate::config::TuiTheme::Dark,
        enabled_programs: Vec::new(),
        ..Default::default()
    };
    let mut state = AppState::new(initial_config);
    // Empty enabled_programs must keep all programs disabled in TUI
    assert!(state.programs.iter().all(|p| !p.enabled));

    // Open full wizard from main TUI
    state.open_wizard_from_main();
    assert!(state.is_wizard);

    // Select English (index 1) on Language step
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Down,
    ));
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char(' '),
    ));
    assert_eq!(state.config.language, crate::config::Language::En);

    // Move to Appearance and select Light theme (index 1)
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Right,
    ));
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Down,
    ));
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char(' '),
    ));
    assert_eq!(state.config.tui_theme, crate::config::TuiTheme::Light);
    assert!(!state.is_dark_mode());

    // Press Esc -> must cancel and roll back language & theme
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Esc,
    ));
    assert!(!state.is_wizard);
    assert_eq!(state.config.language, crate::config::Language::Ru);
    assert_eq!(state.config.tui_theme, crate::config::TuiTheme::Dark);
    assert!(state.is_dark_mode());
}

#[test]
fn test_render_palette_narrow_and_scrolling_modal_input() {
    let backend = TestBackend::new(80, 24);
    let mut terminal = Terminal::new(backend).expect("failed to create test terminal");

    let config = AppConfig {
        language: crate::config::Language::Ru,
        ..Default::default()
    };
    let mut state = AppState::new(config);
    let seed = material_colors::color::Rgb::new(0x42, 0x85, 0xf4);
    state.palette = Some(GeneratedPalette::from_seed_color_with_options(
        seed,
        crate::core::PaletteOptions::default(),
    ));
    state.wallpaper_path = Some("/home/user/very/long/path/to/wallpapers/nature.png".into());
    state.open_wallpaper_input();
    if let Some(ActiveModal::WallpaperInput(ref mut inp)) = state.active_modal {
        inp.input =
            "/home/user/extremely/long/nested/directory/structure/wallpaper_final_v2.png".into();
        inp.cursor_pos = inp.input.len();
    }

    terminal
        .draw(|f| {
            views::render_theme(f, f.area(), &state);
            views::render_active_modal(f, f.area(), &state);
        })
        .unwrap();

    let buffer = terminal.backend().buffer();
    let full_text: String = (0..24)
        .flat_map(|y| (0..80).map(move |x| buffer[(x, y)].symbol()))
        .collect();
    assert!(
        full_text.contains("█"),
        "Horizontally scrolled modal must keep cursor visible"
    );
    assert!(
        full_text.contains("wallpaper_final_v2.png"),
        "Tail of long path around cursor must be visible"
    );
}

#[cfg(feature = "registry")]
fn make_mock_registry_service(
    suffix: &str,
    responses: std::collections::HashMap<String, std::result::Result<String, String>>,
) -> (
    std::sync::Arc<dyn crate::registry::RegistryOps>,
    std::path::PathBuf,
) {
    let base = std::env::temp_dir().join(format!(
        "termonet_tui_reg_{}_{}",
        suffix,
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&base);
    let paths = crate::registry::RegistryPaths {
        repos_dir: base.join("repos"),
        rules_dir: base.join("rules"),
        templates_dir: base.join("templates"),
        cache_dir: base.join("cache"),
        installed_file: base.join("installed.toml"),
        state_file: base.join("state.toml"),
    };

    struct MapTransport(std::collections::HashMap<String, std::result::Result<String, String>>);
    impl crate::registry::RegistryTransport for MapTransport {
        fn fetch_text(&self, url: &str, _max_bytes: usize) -> Result<String> {
            match self.0.get(url) {
                Some(Ok(body)) => Ok(body.clone()),
                Some(Err(msg)) => Err(crate::error::TermonetError::Registry(msg.clone())),
                None => Err(crate::error::TermonetError::Registry(format!(
                    "mock 404: {url}"
                ))),
            }
        }
    }

    let svc = crate::registry::RegistryService::with_paths_and_transport(
        paths,
        MapTransport(responses),
        "1.6.0".into(),
    );
    svc.ensure_default_repo_config().unwrap();
    (std::sync::Arc::new(svc), base)
}

#[cfg(feature = "registry")]
#[test]
fn test_wizard_programs_shows_catalog_and_offline_notice_when_empty() {
    let (svc, base) = make_mock_registry_service(
        "wiz_offline",
        [(
            format!("{}/registry.toml", crate::registry::OFFICIAL_REPO_URL),
            Err("network unreachable".to_string()),
        )]
        .into_iter()
        .collect(),
    );

    let config = AppConfig {
        language: crate::config::Language::En,
        ..Default::default()
    };
    let mut state = AppState::new_wizard(config);
    state.set_registry(svc);
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('4'),
    ));

    assert!(state.registry_notice.is_some());

    let backend = TestBackend::new(100, 30);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|f| views::render_wizard(f, f.area(), &state))
        .unwrap();

    let buf = terminal.backend().buffer();
    let text: String = (0..30)
        .flat_map(|y| (0..100).map(move |x| buf[(x, y)].symbol()))
        .collect();
    assert!(
        text.contains("network") || text.contains("offline") || text.contains("unavailable"),
        "Expected offline notice on WizardStep::Programs, got:\n{text}"
    );
    let _ = std::fs::remove_dir_all(&base);
}

#[cfg(feature = "registry")]
#[test]
fn test_wizard_finish_stays_open_and_preserves_config_on_download_failure() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_tui_wiz_fail_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let cfg_path = temp_dir.join("config.toml");

    let rule_txt = "version = 1\nname = \"Foot\"\ntemplate = \"foot.tmpl\"\noutput_path = \"~/.config/foot/colors.ini\"\n";
    let manifest = format!(
        "schema_version = 1\n\n[[programs]]\nid = \"foot\"\nname = \"Foot\"\ncategory = \"terminal\"\ndescription = \"Foot\"\nrule = \"rules/foot.toml\"\ntemplate = \"templates/foot.tmpl\"\nrule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.6.0\"\nrule_sha256 = \"{}\"\ntemplate_sha256 = \"{}\"\n",
        crate::registry::sha256_hex(rule_txt.as_bytes()),
        crate::registry::sha256_hex(b"# termonet-version: 1\n")
    );
    // Rule/template URLs intentionally missing -> simulated download failure
    let (svc, base) = make_mock_registry_service(
        "wiz_fail",
        [(
            format!("{}/registry.toml", crate::registry::OFFICIAL_REPO_URL),
            Ok(manifest),
        )]
        .into_iter()
        .collect(),
    );

    let config = AppConfig {
        language: crate::config::Language::En,
        ..Default::default()
    };
    let mut state = AppState::new_wizard(config);
    state.custom_config_path = Some(cfg_path.clone());
    state.set_registry(svc);
    state.enter_wizard_programs_step();

    // Toggle Foot in wizard
    if let Some(ref mut w) = state.wizard_state {
        w.step = WizardStep::Programs;
        w.selected_idx = 0;
    }
    state.toggle_wizard_option();

    // Attempt Finish -> download fails -> wizard MUST stay open and config MUST NOT be saved
    let res = state.finish_wizard();
    assert!(res.is_err());
    assert!(state.is_wizard);
    assert!(state.status_is_error);
    assert!(!cfg_path.exists());

    let _ = std::fs::remove_dir_all(&base);
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(feature = "registry")]
#[test]
fn test_wizard_uncheck_installed_only_updates_enabled_programs() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_tui_wiz_uncheck_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let cfg_path = temp_dir.join("config.toml");

    let rule_txt = "version = 1\nname = \"Foot\"\ntemplate = \"foot.tmpl\"\noutput_path = \"~/.config/foot/colors.ini\"\n";
    let tmpl_txt = "# termonet-version: 1\nfg = {{ active.primary.hex }}\n";
    let manifest = format!(
        "schema_version = 1\n\n[[programs]]\nid = \"foot\"\nname = \"Foot\"\ncategory = \"terminal\"\ndescription = \"Foot\"\nrule = \"rules/foot.toml\"\ntemplate = \"templates/foot.tmpl\"\nrule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.6.0\"\nrule_sha256 = \"{}\"\ntemplate_sha256 = \"{}\"\n",
        crate::registry::sha256_hex(rule_txt.as_bytes()),
        crate::registry::sha256_hex(tmpl_txt.as_bytes()),
    );
    let (svc, base) = make_mock_registry_service(
        "wiz_uncheck",
        [
            (
                format!("{}/registry.toml", crate::registry::OFFICIAL_REPO_URL),
                Ok(manifest),
            ),
            (
                format!("{}/rules/foot.toml", crate::registry::OFFICIAL_REPO_URL),
                Ok(rule_txt.to_string()),
            ),
            (
                format!("{}/templates/foot.tmpl", crate::registry::OFFICIAL_REPO_URL),
                Ok(tmpl_txt.to_string()),
            ),
        ]
        .into_iter()
        .collect(),
    );
    svc.sync_indexes().unwrap();
    let prep = svc.prepare_install(&["foot".into()], false).unwrap();
    svc.commit_install(&prep, false, false).unwrap();

    let config = AppConfig {
        language: crate::config::Language::En,
        enabled_programs: vec!["foot".into()],
        ..Default::default()
    };
    let mut state = AppState::new(config);
    state.custom_config_path = Some(cfg_path.clone());
    state.set_registry(svc.clone());
    state.open_wizard_from_main();
    state.enter_wizard_programs_step();

    // Uncheck installed program in wizard
    if let Some(ref mut w) = state.wizard_state {
        w.step = WizardStep::Programs;
        w.selected_idx = 0;
    }
    state.toggle_wizard_option();
    state.finish_wizard().unwrap();

    assert!(!state.is_wizard);
    assert!(state.config.enabled_programs.is_empty());
    assert!(
        base.join("rules").join("foot.toml").exists(),
        "Unchecking in wizard must NOT delete downloaded files"
    );

    let _ = std::fs::remove_dir_all(&base);
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(feature = "registry")]
#[test]
fn test_step_programs_renders_installed_available_update_and_local_badges() {
    let mut state = AppState::new(AppConfig {
        language: crate::config::Language::En,
        ..Default::default()
    });
    state.programs = vec![
        ProgramItem {
            id: "kitty".into(),
            name: "Kitty".into(),
            output_path: "~/.config/kitty/colors.conf".into(),
            extra_targets: Vec::new(),
            enabled: true,
            reload_cmd: None,
            reload_desc: None,
            hook_enabled: false,
            rule: None,
            catalog_status: Some(crate::registry::CatalogStatus::Installed {
                repo: "official".into(),
                update_available: Some((3, 5)),
                locally_modified: false,
            }),
        },
        ProgramItem {
            id: "foot".into(),
            name: "Foot".into(),
            output_path: "[official]".into(),
            extra_targets: Vec::new(),
            enabled: false,
            reload_cmd: None,
            reload_desc: None,
            hook_enabled: false,
            rule: None,
            catalog_status: Some(crate::registry::CatalogStatus::Available {
                repo: "official".into(),
                compatible: true,
            }),
        },
        ProgramItem {
            id: "mycustom".into(),
            name: "MyCustom".into(),
            output_path: "~/.config/custom.conf".into(),
            extra_targets: Vec::new(),
            enabled: false,
            reload_cmd: None,
            reload_desc: None,
            hook_enabled: false,
            rule: None,
            catalog_status: Some(crate::registry::CatalogStatus::LocalCustom),
        },
    ];

    let backend = TestBackend::new(110, 20);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|f| views::render_apps(f, f.area(), &state))
        .unwrap();

    let buf = terminal.backend().buffer();
    let text: String = (0..20)
        .flat_map(|y| (0..110).map(move |x| buf[(x, y)].symbol()))
        .collect();
    assert!(text.contains("━●"));
    assert!(text.contains(" ↓ "));
    assert!(text.contains("v3"));
    assert!(text.contains("[local]"));
}

#[cfg(feature = "registry")]
#[test]
fn test_step_programs_install_modal_shows_reload_cmd_warning_and_aborts_on_esc() {
    let rule_txt = "version = 1\nname = \"Foot\"\ntemplate = \"foot.tmpl\"\noutput_path = \"~/.config/foot/colors.ini\"\ntarget_config = \"~/.config/foot/foot.ini\"\nreload_cmd = \"killall -SIGUSR1 foot\"\n";
    let tmpl_txt = "# termonet-version: 1\nfg = {{ active.primary.hex }}\n";
    let manifest = format!(
        "schema_version = 1\n\n[[programs]]\nid = \"foot\"\nname = \"Foot\"\ncategory = \"terminal\"\ndescription = \"Foot\"\nrule = \"rules/foot.toml\"\ntemplate = \"templates/foot.tmpl\"\nrule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.6.0\"\nrule_sha256 = \"{}\"\ntemplate_sha256 = \"{}\"\n",
        crate::registry::sha256_hex(rule_txt.as_bytes()),
        crate::registry::sha256_hex(tmpl_txt.as_bytes()),
    );
    let (svc, base) = make_mock_registry_service(
        "step_modal",
        [
            (
                format!("{}/registry.toml", crate::registry::OFFICIAL_REPO_URL),
                Ok(manifest),
            ),
            (
                format!("{}/rules/foot.toml", crate::registry::OFFICIAL_REPO_URL),
                Ok(rule_txt.to_string()),
            ),
            (
                format!("{}/templates/foot.tmpl", crate::registry::OFFICIAL_REPO_URL),
                Ok(tmpl_txt.to_string()),
            ),
        ]
        .into_iter()
        .collect(),
    );
    svc.sync_indexes().unwrap();

    let mut state = AppState::new(AppConfig {
        language: crate::config::Language::En,
        ..Default::default()
    });
    state.set_registry(svc);
    state.refresh_catalog();
    state.current_step = Step::Apps;
    state.selected_program_idx = 0;

    // Space on uninstalled [↓] opens confirmation warning modal
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char(' '),
    ));
    assert!(state.confirm_modal().is_some());

    let backend = TestBackend::new(100, 30);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|f| {
            views::render_apps(f, f.area(), &state);
            views::render_active_modal(f, f.area(), &state);
        })
        .unwrap();
    let buf = terminal.backend().buffer();
    let text: String = (0..30)
        .flat_map(|y| (0..100).map(move |x| buf[(x, y)].symbol()))
        .collect();
    assert!(text.contains("killall -SIGUSR1 foot"));

    // Esc aborts install without writing files
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Esc,
    ));
    assert!(state.confirm_modal().is_none());
    assert!(!base.join("rules").join("foot.toml").exists());

    let _ = std::fs::remove_dir_all(&base);
}

#[cfg(feature = "registry")]
#[test]
fn test_wizard_finish_opens_install_warning_modal_and_commits_on_confirm() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_tui_wiz_modal_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let cfg_path = temp_dir.join("config.toml");

    let rule_txt = "version = 1\nname = \"Foot\"\ntemplate = \"foot.tmpl\"\noutput_path = \"~/.config/foot/colors.ini\"\nreload_cmd = \"killall -SIGUSR1 foot\"\n";
    let tmpl_txt = "# termonet-version: 1\nfg = {{ active.primary.hex }}\n";
    let manifest = format!(
        "schema_version = 1\n\n[[programs]]\nid = \"foot\"\nname = \"Foot\"\ncategory = \"terminal\"\ndescription = \"Foot\"\nrule = \"rules/foot.toml\"\ntemplate = \"templates/foot.tmpl\"\nrule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.6.0\"\nrule_sha256 = \"{}\"\ntemplate_sha256 = \"{}\"\n",
        crate::registry::sha256_hex(rule_txt.as_bytes()),
        crate::registry::sha256_hex(tmpl_txt.as_bytes()),
    );
    let (svc, base) = make_mock_registry_service(
        "wiz_modal",
        [
            (
                format!("{}/registry.toml", crate::registry::OFFICIAL_REPO_URL),
                Ok(manifest),
            ),
            (
                format!("{}/rules/foot.toml", crate::registry::OFFICIAL_REPO_URL),
                Ok(rule_txt.to_string()),
            ),
            (
                format!("{}/templates/foot.tmpl", crate::registry::OFFICIAL_REPO_URL),
                Ok(tmpl_txt.to_string()),
            ),
        ]
        .into_iter()
        .collect(),
    );
    svc.sync_indexes().unwrap();

    let mut state = AppState::new_wizard(AppConfig {
        language: crate::config::Language::En,
        ..Default::default()
    });
    state.custom_config_path = Some(cfg_path.clone());
    state.set_registry(svc);
    state.enter_wizard_programs_step();
    if let Some(ref mut w) = state.wizard_state {
        w.step = WizardStep::Programs;
        w.selected_idx = 0;
    }
    state.toggle_wizard_option();

    // Wizard Step::Programs renders clean [x] checkbox and [↓ install · official] badge (never [↓x])
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    terminal
        .draw(|f| views::render_wizard(f, f.area(), &state))
        .unwrap();
    let wiz_buf = terminal.backend().buffer();
    let wiz_text: String = (0..30)
        .flat_map(|y| (0..100).map(move |x| wiz_buf[(x, y)].symbol()))
        .collect();
    assert!(wiz_text.contains("━●"));
    assert!(wiz_text.contains("[↓ install · official]"));
    assert!(!wiz_text.contains("[↓x]"));

    // Finish opens modal first, writing nothing until confirmed
    state.finish_wizard().unwrap();
    assert!(state.confirm_modal().is_some());
    assert!(state.is_wizard);
    assert!(!base.join("rules").join("foot.toml").exists());
    assert!(!cfg_path.exists());

    // Global modal renderer overlays structured confirm modal on top of Wizard
    terminal
        .draw(|f| {
            views::render_wizard(f, f.area(), &state);
            views::render_active_modal(f, f.area(), &state);
        })
        .unwrap();
    let buf = terminal.backend().buffer();
    let rendered: String = (0..30)
        .flat_map(|y| (0..100).map(move |x| buf[(x, y)].symbol()))
        .collect();
    assert!(rendered.contains("● Foot"));
    assert!(rendered.contains("Output:"));
    assert!(rendered.contains("Hook:"));
    assert!(rendered.contains("killall -SIGUSR1 foot"));
    assert!(!rendered.contains("output_path:"));
    assert!(!rendered.contains("WARNING reload_cmd:"));

    // Scrolling inside confirm modal works without closing it
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Down,
    ));
    assert_eq!(state.confirm_modal().map(|m| m.scroll), Some(1));
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Up,
    ));
    assert_eq!(state.confirm_modal().map(|m| m.scroll), Some(0));

    // Esc aborts back to wizard without writing
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Esc,
    ));
    assert!(state.confirm_modal().is_none());
    assert!(state.is_wizard);
    assert!(!base.join("rules").join("foot.toml").exists());

    // Re-open and confirm with 'y' -> commits install, saves config, and exits wizard
    state.finish_wizard().unwrap();
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('y'),
    ));
    assert!(state.confirm_modal().is_none());
    assert!(!state.is_wizard);
    assert!(base.join("rules").join("foot.toml").exists());
    assert!(cfg_path.exists());

    let _ = std::fs::remove_dir_all(&base);
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_stress_tui_narrow_terminal_and_modals_no_panic() {
    let mut state = AppState::new(AppConfig::default());
    state.current_step = Step::Apps;
    #[cfg(feature = "registry")]
    {
        state.active_modal = Some(ActiveModal::Confirm(crate::tui::app::ConfirmModalState {
            title: "Confirm Install".into(),
            warning_lines: vec![
                "Line 1: VERY LONG WARNING LINE THAT EXCEEDS TERMINAL WIDTH SIGNIFICANTLY 1234567890"
                    .into(),
                "WARNING reload_cmd: killall -SIGUSR1 foot".into(),
            ],
            action: crate::tui::app::ConfirmAction::RemoveProgram { id: "foot".into() },
            scroll: 0,
            default_cancel: false,
            show_yellow_hook_warning: false,
            focus_cancel: false,
        }));

        let mut term_ok = Terminal::new(TestBackend::new(100, 30)).unwrap();
        term_ok
            .draw(|f| {
                views::render_apps(f, f.area(), &state);
                views::render_active_modal(f, f.area(), &state);
            })
            .unwrap();

        for (w, h) in [(0, 0), (1, 1), (10, 5), (30, 10)] {
            let mut term_narrow = Terminal::new(TestBackend::new(w, h)).unwrap();
            let narrow_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let _ = term_narrow.draw(|f| {
                    views::render_apps(f, f.area(), &state);
                    views::render_active_modal(f, f.area(), &state);
                });
            }));
            assert!(
                narrow_res.is_ok(),
                "render_active_modal(Confirm) on {w}x{h} terminal must not panic"
            );
        }
    }

    let mut empty_state = AppState::new(AppConfig::default());
    empty_state.programs.clear();
    empty_state.current_step = Step::Apps;
    for code in [
        crossterm::event::KeyCode::Up,
        crossterm::event::KeyCode::Down,
        crossterm::event::KeyCode::Char(' '),
        crossterm::event::KeyCode::Char('x'),
        crossterm::event::KeyCode::Char('u'),
        crossterm::event::KeyCode::Char('d'),
        crossterm::event::KeyCode::Delete,
        crossterm::event::KeyCode::Enter,
    ] {
        empty_state.handle_key(crossterm::event::KeyEvent::from(code));
    }

    let wiz_state = AppState::new_wizard(AppConfig::default());
    for (w, h) in [(0, 0), (1, 1), (10, 5), (20, 6)] {
        let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
        t.draw(|f| views::render_wizard(f, f.area(), &wiz_state))
            .unwrap();
        t.draw(|f| views::render_theme(f, f.area(), &state))
            .unwrap();
        t.draw(|f| views::render_preview(f, f.area(), &state))
            .unwrap();
        t.draw(|f| views::render_apps(f, f.area(), &state)).unwrap();
        t.draw(|f| views::render_apply(f, f.area(), &state))
            .unwrap();
        t.draw(|f| views::render_header(f, f.area(), &state))
            .unwrap();
        t.draw(|f| views::render_active_modal(f, f.area(), &state))
            .unwrap();
    }
}

#[cfg(feature = "registry")]
#[test]
fn test_stress_tui_wizard_finish_partial_write_failure_and_deleted_rule_visibility() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_tui_partial_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let r1 = "version = 1\nname = \"Foot\"\ntemplate = \"foot.tmpl\"\noutput_path = \"~/.config/app/colors.conf\"\n";
    let t1 = "# termonet-version: 1\nfg = {{ active.primary.hex }}\n";
    let manifest = format!(
        "schema_version = 1\n\n[[programs]]\nid = \"foot\"\nname = \"Foot\"\ncategory = \"terminal\"\ndescription = \"Foot\"\ndescription_ru = \"Foot\"\nrule = \"rules/foot.toml\"\ntemplate = \"templates/foot.tmpl\"\nrule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.6.0\"\nrule_sha256 = \"{}\"\ntemplate_sha256 = \"{}\"\n",
        crate::registry::sha256_hex(r1.as_bytes()),
        crate::registry::sha256_hex(t1.as_bytes()),
    );
    let (svc, base) = make_mock_registry_service(
        "tui_partial",
        [
            (
                format!("{}/registry.toml", crate::registry::OFFICIAL_REPO_URL),
                Ok(manifest),
            ),
            (
                format!("{}/rules/foot.toml", crate::registry::OFFICIAL_REPO_URL),
                Ok(r1.to_string()),
            ),
            (
                format!("{}/templates/foot.tmpl", crate::registry::OFFICIAL_REPO_URL),
                Ok(t1.to_string()),
            ),
        ]
        .into_iter()
        .collect(),
    );
    svc.sync_indexes().unwrap();

    let cfg_dir_blocker = temp_dir.join("config_is_dir.toml");
    std::fs::create_dir_all(&cfg_dir_blocker).unwrap();

    let mut state = AppState::new_wizard(AppConfig {
        language: crate::config::Language::En,
        ..Default::default()
    });
    state.custom_config_path = Some(cfg_dir_blocker);
    state.set_registry(svc);
    state.enter_wizard_programs_step();

    if let Some(ref mut w) = state.wizard_state {
        w.step = WizardStep::Programs;
        w.selected_idx = 0;
    }
    state.toggle_wizard_option();

    state.finish_wizard().unwrap();
    assert!(state.confirm_modal().is_some());
    assert!(state.is_wizard);
    assert!(!base.join("rules").join("foot.toml").exists());

    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('y'),
    ));
    assert!(state.confirm_modal().is_none());
    assert!(state.is_wizard);
    assert!(state.status_is_error);
    assert!(base.join("installed.toml").exists());
    assert!(base.join("rules").join("foot.toml").exists());

    // Manual deletion of rules/foot.toml reconciles installed.toml cleanly back to Available
    std::fs::remove_file(base.join("rules").join("foot.toml")).unwrap();
    state.refresh_catalog();
    assert!(state.programs.iter().any(|p| {
        p.id == "foot"
            && matches!(
                p.catalog_status,
                Some(crate::registry::CatalogStatus::Available { .. })
            )
    }));
    assert!(state.wizard_state.as_ref().is_some_and(|w| {
        w.catalog.iter().any(|c| {
            c.id == "foot" && matches!(c.status, crate::registry::CatalogStatus::Available { .. })
        })
    }));

    let _ = std::fs::remove_dir_all(&base);
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(feature = "registry")]
#[test]
fn test_stress_tui_force_update_modal_with_errors_status_flag() {
    let base = std::env::temp_dir().join(format!("termonet_tui_force_err_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let paths = crate::registry::RegistryPaths {
        repos_dir: base.join("repos"),
        rules_dir: base.join("rules"),
        templates_dir: base.join("templates"),
        cache_dir: base.join("cache"),
        installed_file: base.join("installed.toml"),
        state_file: base.join("state.toml"),
    };

    let r1 = "version = 1\nname = \"Foot\"\ntemplate = \"foot.tmpl\"\noutput_path = \"~/.config/app/colors.conf\"\n";
    let t1 = "# termonet-version: 1\nfg = {{ active.primary.hex }}\n";
    let m1 = format!(
        "schema_version = 1\n\n[[programs]]\nid = \"foot\"\nname = \"Foot\"\ncategory = \"terminal\"\ndescription = \"Foot\"\ndescription_ru = \"Foot\"\nrule = \"rules/foot.toml\"\ntemplate = \"templates/foot.tmpl\"\nrule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.6.0\"\nrule_sha256 = \"{}\"\ntemplate_sha256 = \"{}\"\n",
        crate::registry::sha256_hex(r1.as_bytes()),
        crate::registry::sha256_hex(t1.as_bytes()),
    );

    #[derive(Clone)]
    struct SharedMock(
        std::sync::Arc<
            std::sync::Mutex<
                std::collections::HashMap<String, std::result::Result<String, String>>,
            >,
        >,
    );
    impl crate::registry::RegistryTransport for SharedMock {
        fn fetch_text(&self, url: &str, _max_bytes: usize) -> Result<String> {
            let g = self.0.lock().unwrap();
            match g.get(url) {
                Some(Ok(body)) => Ok(body.clone()),
                Some(Err(msg)) => Err(crate::error::TermonetError::Registry(msg.clone())),
                None => Err(crate::error::TermonetError::Registry(format!("404: {url}"))),
            }
        }
    }

    let mut map = std::collections::HashMap::new();
    map.insert(
        format!("{}/registry.toml", crate::registry::OFFICIAL_REPO_URL),
        Ok(m1),
    );
    map.insert(
        format!("{}/rules/foot.toml", crate::registry::OFFICIAL_REPO_URL),
        Ok(r1.to_string()),
    );
    map.insert(
        format!("{}/templates/foot.tmpl", crate::registry::OFFICIAL_REPO_URL),
        Ok(t1.to_string()),
    );
    let shared = std::sync::Arc::new(std::sync::Mutex::new(map));
    let svc = std::sync::Arc::new(crate::registry::RegistryService::with_paths_and_transport(
        paths.clone(),
        SharedMock(std::sync::Arc::clone(&shared)),
        "1.6.0".into(),
    ));
    svc.ensure_default_repo_config().unwrap();
    svc.sync_indexes().unwrap();
    svc.install_programs(&["foot".into()], false, false)
        .unwrap();

    let r2 = "version = 2\nname = \"Foot\"\ntemplate = \"foot.tmpl\"\noutput_path = \"~/.config/app/colors.conf\"\n";
    let m2 = format!(
        "schema_version = 1\n\n[[programs]]\nid = \"foot\"\nname = \"Foot\"\ncategory = \"terminal\"\ndescription = \"Foot\"\ndescription_ru = \"Foot\"\nrule = \"rules/foot.toml\"\ntemplate = \"templates/foot.tmpl\"\nrule_version = 2\ntemplate_version = 1\nmin_termonet_version = \"1.6.0\"\nrule_sha256 = \"{}\"\ntemplate_sha256 = \"{}\"\n",
        crate::registry::sha256_hex(r2.as_bytes()),
        crate::registry::sha256_hex(t1.as_bytes()),
    );
    {
        let mut g = shared.lock().unwrap();
        g.insert(
            format!("{}/registry.toml", crate::registry::OFFICIAL_REPO_URL),
            Ok(m2),
        );
        g.insert(
            format!("{}/rules/foot.toml", crate::registry::OFFICIAL_REPO_URL),
            Err("500 internal server error".into()),
        );
    }
    std::fs::write(paths.templates_dir.join("foot.tmpl"), "modified\n").unwrap();

    let mut state = AppState::new(AppConfig {
        language: crate::config::Language::En,
        ..Default::default()
    });
    state.set_registry(svc);
    state.refresh_catalog();
    state.current_step = Step::Apps;

    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('u'),
    ));
    assert!(state.confirm_modal().is_some());

    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('y'),
    ));
    assert!(state.confirm_modal().is_none());
    assert!(state.status_is_error);

    let _ = std::fs::remove_dir_all(&base);
}

#[cfg(not(feature = "images"))]
#[test]
fn test_wizard_environment_shows_no_backends_notice_without_images() {
    let backend = TestBackend::new(110, 30);
    let mut terminal = Terminal::new(backend).unwrap();

    let mut state = AppState::new_wizard(AppConfig {
        language: crate::config::Language::En,
        ..Default::default()
    });
    if let Some(ref mut w) = state.wizard_state {
        w.step = WizardStep::Environment;
        w.env_substep = EnvSubStep::ServerAndBackend;
    }

    terminal
        .draw(|f| views::render_wizard(f, f.area(), &state))
        .unwrap();
    let buf = terminal.backend().buffer();
    let text: String = (0..30)
        .flat_map(|y| (0..110).map(move |x| buf[(x, y)].symbol()))
        .collect();
    let t = crate::i18n::get_translations(crate::config::Language::En);
    assert!(
        text.contains(t.wizard.no_backends_notice),
        "Expected empty backend notice in wizard without images, got:\n{text}"
    );
}

#[test]
fn test_key_event_kind_filter_ignores_release() {
    use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyEventState, KeyModifiers};

    let mut state = AppState::new(AppConfig::default());
    state.programs = vec![
        ProgramItem {
            id: "a".into(),
            name: "A".into(),
            output_path: "p1".into(),
            extra_targets: Vec::new(),
            enabled: false,
            reload_cmd: None,
            reload_desc: None,
            hook_enabled: false,
            rule: None,
            catalog_status: None,
        },
        ProgramItem {
            id: "b".into(),
            name: "B".into(),
            output_path: "p2".into(),
            extra_targets: Vec::new(),
            enabled: false,
            reload_cmd: None,
            reload_desc: None,
            hook_enabled: false,
            rule: None,
            catalog_status: None,
        },
    ];

    // Release on Right must not advance step
    state.handle_key(KeyEvent {
        code: KeyCode::Right,
        modifiers: KeyModifiers::NONE,
        kind: KeyEventKind::Release,
        state: KeyEventState::NONE,
    });
    assert_eq!(state.current_step, Step::Theme);

    // Repeat on Down is allowed for list navigation
    state.current_step = Step::Apps;
    state.handle_key(KeyEvent {
        code: KeyCode::Down,
        modifiers: KeyModifiers::NONE,
        kind: KeyEventKind::Repeat,
        state: KeyEventState::NONE,
    });
    assert_eq!(state.selected_program_idx, 1);

    // Repeat on Space must NOT toggle program selection
    state.handle_key(KeyEvent {
        code: KeyCode::Char(' '),
        modifiers: KeyModifiers::NONE,
        kind: KeyEventKind::Repeat,
        state: KeyEventState::NONE,
    });
    assert!(!state.programs[1].enabled);

    // Release on Space must NOT toggle program selection
    state.handle_key(KeyEvent {
        code: KeyCode::Char(' '),
        modifiers: KeyModifiers::NONE,
        kind: KeyEventKind::Release,
        state: KeyEventState::NONE,
    });
    assert!(!state.programs[1].enabled);

    // Press on Space toggles program selection
    state.handle_key(KeyEvent {
        code: KeyCode::Char(' '),
        modifiers: KeyModifiers::NONE,
        kind: KeyEventKind::Press,
        state: KeyEventState::NONE,
    });
    assert!(state.programs[1].enabled);
}

#[test]
fn test_wallpaper_modal_renders_when_palette_is_none() {
    let mut state = AppState::new(AppConfig {
        language: crate::config::Language::En,
        ..Default::default()
    });
    state.palette = None;
    state.open_wallpaper_input();

    let backend = TestBackend::new(90, 24);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|f| {
            views::render_theme(f, f.area(), &state);
            views::render_active_modal(f, f.area(), &state);
        })
        .unwrap();
    let buf = terminal.backend().buffer();
    let text: String = (0..24)
        .flat_map(|y| (0..90).map(move |x| buf[(x, y)].symbol()))
        .collect();
    let t = get_translations(crate::config::Language::En);
    assert!(
        text.contains(t.tui.wallpaper_input_title.trim()),
        "Modal title must render even when palette is None, got:\n{text}"
    );
}

#[test]
fn test_apply_theme_collects_errors_honors_custom_config_and_skips_state_on_partial_failure() {
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_partial_apply_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let cfg_path = temp_dir.join("config.toml");
    let state_path = temp_dir.join("state.toml");
    std::fs::write(
        temp_dir.join("good.tmpl"),
        "fg = {{ active.primary.hex }}\n",
    )
    .unwrap();

    let good_rule = crate::template::ProgramRule {
        id: "good".into(),
        version: 1,
        name: "Good".into(),
        template: "good.tmpl".into(),
        output_path: temp_dir.join("good-colors.conf"),
        target_config: None,
        import_line: None,
        import_position: crate::template::ImportPosition::Bottom,
        reload_cmd: None,
        comment_style: None,
        files: vec![],
        patches: vec![],
    };
    let bad_rule = crate::template::ProgramRule {
        id: "bad".into(),
        version: 1,
        name: "Bad".into(),
        template: "missing.tmpl".into(),
        output_path: temp_dir.join("bad-colors.conf"),
        target_config: None,
        import_line: None,
        import_position: crate::template::ImportPosition::Bottom,
        reload_cmd: None,
        comment_style: None,
        files: vec![],
        patches: vec![],
    };

    let mut state = AppState::new(AppConfig {
        language: crate::config::Language::En,
        ..Default::default()
    });
    state.custom_config_path = Some(cfg_path.clone());
    state.custom_state_path = Some(state_path.clone());
    state.custom_templates_dir = Some(temp_dir.clone());
    state.wallpaper_path = Some(temp_dir.join("wall.png").display().to_string());
    let seed = material_colors::color::Rgb::new(0x11, 0x44, 0x88);
    state.palette = Some(crate::core::GeneratedPalette::from_seed_color_with_options(
        seed,
        crate::core::PaletteOptions::default(),
    ));
    state.programs = vec![
        ProgramItem {
            id: "bad".into(),
            name: "Bad".into(),
            output_path: temp_dir.join("bad-colors.conf").display().to_string(),
            extra_targets: Vec::new(),
            enabled: true,
            reload_cmd: None,
            reload_desc: None,
            hook_enabled: false,
            rule: Some(bad_rule),
            catalog_status: None,
        },
        ProgramItem {
            id: "good".into(),
            name: "Good".into(),
            output_path: temp_dir.join("good-colors.conf").display().to_string(),
            extra_targets: Vec::new(),
            enabled: true,
            reload_cmd: None,
            reload_desc: None,
            hook_enabled: false,
            rule: Some(good_rule),
            catalog_status: None,
        },
    ];

    let res = state.apply_theme();
    assert!(res.is_err(), "Partial rule failure must return Err");
    assert!(
        temp_dir.join("good-colors.conf").exists(),
        "Valid rule after failing rule must still be applied"
    );
    assert!(cfg_path.exists(), "custom_config_path must be saved");
    assert!(
        !state_path.exists(),
        "state.toml must NOT be updated on partial rule failure"
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(feature = "registry")]
#[test]
fn test_confirm_modal_defaults_cancel_for_yellow_hooks_and_shows_actual_template() {
    let rule_txt = "version = 1\nname = \"CustomApp\"\ntemplate = \"custom-app.tmpl\"\noutput_path = \"~/.config/app/colors.conf\"\nreload_cmd = \"systemctl --user restart customapp\"\n";
    let tmpl_txt = "# termonet-version: 1\nfg = {{ active.primary.hex }}\n";
    let manifest = format!(
        "schema_version = 1\n\n[[programs]]\nid = \"customapp\"\nname = \"CustomApp\"\ncategory = \"terminal\"\ndescription = \"Custom\"\ndescription_ru = \"Custom\"\nrule = \"rules/customapp.toml\"\ntemplate = \"templates/custom-app.tmpl\"\nrule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.6.0\"\nrule_sha256 = \"{}\"\ntemplate_sha256 = \"{}\"\n",
        crate::registry::sha256_hex(rule_txt.as_bytes()),
        crate::registry::sha256_hex(tmpl_txt.as_bytes()),
    );
    let (svc, base) = make_mock_registry_service(
        "yellow_modal",
        [
            (
                format!("{}/registry.toml", crate::registry::OFFICIAL_REPO_URL),
                Ok(manifest),
            ),
            (
                format!(
                    "{}/rules/customapp.toml",
                    crate::registry::OFFICIAL_REPO_URL
                ),
                Ok(rule_txt.to_string()),
            ),
            (
                format!(
                    "{}/templates/custom-app.tmpl",
                    crate::registry::OFFICIAL_REPO_URL
                ),
                Ok(tmpl_txt.to_string()),
            ),
        ]
        .into_iter()
        .collect(),
    );
    svc.sync_indexes().unwrap();

    let mut state = AppState::new(AppConfig {
        language: crate::config::Language::En,
        ..Default::default()
    });
    let cfg_dir = base.join("cfg");
    std::fs::create_dir_all(&cfg_dir).unwrap();
    state.custom_config_path = Some(cfg_dir.join("config.toml"));
    state.set_registry(svc);
    state.refresh_catalog();
    state.current_step = Step::Apps;
    state.selected_program_idx = 0;

    // Opening install modal for Yellow hook defaults focus to Cancel
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char(' '),
    ));
    let modal = state.confirm_modal().expect("confirm modal opened");
    assert!(modal.default_cancel);
    assert!(modal.focus_cancel);

    // Enter while focused on Cancel must cancel without installing
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Enter,
    ));
    assert!(state.confirm_modal().is_none());
    assert!(!base.join("installed.toml").exists());

    // Reopen, toggle focus to Confirm with Left, and press Enter to install
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char(' '),
    ));
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Left,
    ));
    assert!(!state.confirm_modal().unwrap().focus_cancel);
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Enter,
    ));
    assert!(base.join("installed.toml").exists());

    // Trigger remove modal and check actual rule.template filename is shown (note normalize sets template to <id>.tmpl unless local custom, test both or check rule.template)
    std::fs::write(
        base.join("rules").join("customapp.toml"),
        "version = 1\nname = \"CustomApp\"\ntemplate = \"custom-real.tmpl\"\noutput_path = \"~/.config/app/colors.conf\"\n",
    )
    .unwrap();
    state.refresh_catalog();
    state.trigger_remove_program();
    let rm_modal = state.confirm_modal().unwrap();
    assert!(
        rm_modal
            .warning_lines
            .iter()
            .any(|l| l.contains("templates/custom-real.tmpl")),
        "Remove modal must show actual template filename: {:?}",
        rm_modal.warning_lines
    );

    let _ = std::fs::remove_dir_all(&base);
}

#[cfg(feature = "registry")]
#[test]
fn test_wizard_scroll_offset_accounts_for_registry_notice_and_saturates() {
    let mut state = AppState::new_wizard(AppConfig {
        language: crate::config::Language::En,
        ..Default::default()
    });
    state.registry_notice = Some("Offline notice".into());
    if let Some(ref mut w) = state.wizard_state {
        w.step = WizardStep::Programs;
        w.catalog = (0..12)
            .map(|i| crate::registry::CatalogEntry {
                id: format!("app{i:02}"),
                name: format!("App{i:02}"),
                category: "terminal".into(),
                description: String::new(),
                description_ru: String::new(),
                status: crate::registry::CatalogStatus::LocalCustom,
                output_path: Some("~/.config/app/c".into()),
                target_config: None,
                reload_cmd: None,
                min_termonet_version: None,
            })
            .collect();
        w.selected_idx = 0;
    }

    // First item at idx 0 on a 10-row terminal with notice must remain visible
    let backend = TestBackend::new(80, 10);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|f| views::render_wizard(f, f.area(), &state))
        .unwrap();
    let buf = terminal.backend().buffer();
    let text_top: String = (0..10)
        .flat_map(|y| (0..80).map(move |x| buf[(x, y)].symbol()))
        .collect();
    assert!(
        text_top.contains("App00"),
        "Top item must be visible when notice is present:\n{text_top}"
    );

    // Moving cursor near bottom on narrow 9-row height must scroll last item into view cleanly
    if let Some(ref mut w) = state.wizard_state {
        w.selected_idx = 11;
    }
    let backend2 = TestBackend::new(80, 9);
    let mut terminal2 = Terminal::new(backend2).unwrap();
    terminal2
        .draw(|f| views::render_wizard(f, f.area(), &state))
        .unwrap();
    let buf2 = terminal2.backend().buffer();
    let text_bottom: String = (0..9)
        .flat_map(|y| (0..80).map(move |x| buf2[(x, y)].symbol()))
        .collect();
    assert!(
        text_bottom.contains("App11"),
        "Selected last item must be scrolled into view cleanly:\n{text_bottom}"
    );
}

#[cfg(feature = "registry")]
#[test]
fn test_async_registry_worker_polls_without_blocking() {
    let (svc, base) = make_mock_registry_service("async_poll", std::collections::HashMap::new());
    let mut state = AppState::new_wizard(AppConfig {
        language: crate::config::Language::En,
        ..Default::default()
    });
    state.async_registry = true;
    state.set_registry(svc);
    state.enter_wizard_programs_step();
    assert!(state.has_active_background_task());

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while state.has_active_background_task() && std::time::Instant::now() < deadline {
        if state.poll_background_tasks() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!state.has_active_background_task());
    assert!(state.registry_notice.is_some());

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn test_render_programs_shows_extra_targets_badge_and_pure_patch_cleanly() {
    let multi_rule = crate::template::ProgramRule::from_toml(concat!(
        "version = 2\n",
        "name = \"MultiApp\"\n",
        "template = \"multi.tmpl\"\n",
        "output_path = \"~/.config/multi/colors.conf\"\n",
        "[[files]]\n",
        "template = \"multi-extra.tmpl\"\n",
        "output_path = \"~/.config/multi/extra.css\"\n",
        "when = \"dark\"\n",
        "[[patches]]\n",
        "format = \"json\"\n",
        "path = \"~/.config/multi/settings.json\"\n",
        "[patches.set]\n",
        "theme = \"Termonet\"\n",
    ))
    .unwrap();
    let pure_patch_rule = crate::template::ProgramRule::from_toml(concat!(
        "version = 2\n",
        "name = \"PatchOnly\"\n",
        "[[patches]]\n",
        "format = \"ini\"\n",
        "path = \"~/.config/pure/settings.ini\"\n",
        "section = \"Theme\"\n",
        "[patches.set]\n",
        "color = \"blue\"\n",
    ))
    .unwrap();
    let files_only_rule = crate::template::ProgramRule::from_toml(concat!(
        "version = 2\n",
        "name = \"FilesOnly\"\n",
        "[[files]]\n",
        "content = \"dark=1\"\n",
        "output_path = \"~/.config/filesonly/dark.conf\"\n",
        "when = \"dark\"\n",
        "[[files]]\n",
        "content = \"light=1\"\n",
        "output_path = \"~/.config/filesonly/light.conf\"\n",
        "write_mode = \"create_if_missing\"\n",
        "when = \"light\"\n",
    ))
    .unwrap();

    let mut state = AppState::new(AppConfig {
        language: crate::config::Language::En,
        ..Default::default()
    });
    state.programs = vec![
        AppState::build_program_item_from_rule(
            multi_rule,
            &[],
            Some(crate::registry::CatalogStatus::LocalCustom),
            crate::config::Language::En,
        ),
        AppState::build_program_item_from_rule(
            pure_patch_rule,
            &[],
            Some(crate::registry::CatalogStatus::LocalCustom),
            crate::config::Language::En,
        ),
        AppState::build_program_item_from_rule(
            files_only_rule,
            &[],
            Some(crate::registry::CatalogStatus::LocalCustom),
            crate::config::Language::En,
        ),
    ];

    assert_eq!(state.programs[0].extra_targets.len(), 2);
    assert!(state.programs[1].extra_targets.is_empty());
    assert_eq!(state.programs[1].output_path, "~/.config/pure/settings.ini");
    assert_eq!(
        state.programs[2].output_path,
        "~/.config/filesonly/dark.conf"
    );
    assert_eq!(
        state.programs[2].extra_targets,
        vec!["~/.config/filesonly/light.conf [create_if_missing] [light]".to_string()]
    );

    let backend = TestBackend::new(120, 20);
    let mut terminal = Terminal::new(backend).unwrap();

    // Index 0 (MultiApp): details card shows output path and both extra targets
    state.selected_program_idx = 0;
    terminal
        .draw(|f| views::render_apps(f, f.area(), &state))
        .unwrap();
    let buf0 = terminal.backend().buffer();
    let text0: String = (0..20)
        .flat_map(|y| (0..120).map(move |x| buf0[(x, y)].symbol()))
        .collect();
    assert!(
        text0.contains("~/.config/multi/colors.conf"),
        "Expected MultiApp output_path in Details, got:\n{text0}"
    );
    assert!(
        text0.contains("~/.config/multi/extra.css"),
        "Expected MultiApp extra file in Details, got:\n{text0}"
    );
    assert!(
        text0.contains("~/.config/multi/settings.json"),
        "Expected MultiApp patch target in Details, got:\n{text0}"
    );

    // Index 1 (PatchOnly): pure patch target rendered cleanly with no (+0) badge
    state.selected_program_idx = 1;
    terminal
        .draw(|f| views::render_apps(f, f.area(), &state))
        .unwrap();
    let buf1 = terminal.backend().buffer();
    let text1: String = (0..20)
        .flat_map(|y| (0..120).map(move |x| buf1[(x, y)].symbol()))
        .collect();
    assert!(
        text1.contains("~/.config/pure/settings.ini"),
        "Expected pure patch target path rendered cleanly, got:\n{text1}"
    );
    assert!(
        !text1.contains("(+0)"),
        "Pure single-patch rule must not render (+0), got:\n{text1}"
    );

    // Index 2 (FilesOnly): primary-less multi-[[files]] shows primary and extra file
    state.selected_program_idx = 2;
    terminal
        .draw(|f| views::render_apps(f, f.area(), &state))
        .unwrap();
    let buf2 = terminal.backend().buffer();
    let text2: String = (0..20)
        .flat_map(|y| (0..120).map(move |x| buf2[(x, y)].symbol()))
        .collect();
    assert!(
        text2.contains("~/.config/filesonly/dark.conf"),
        "Expected FilesOnly primary output in Details, got:\n{text2}"
    );
    assert!(
        text2.contains("~/.config/filesonly/light.conf"),
        "Expected FilesOnly extra file in Details, got:\n{text2}"
    );
}

#[cfg(feature = "registry")]
#[test]
fn test_render_confirm_modal_displays_v2_extra_files_and_patches_en_and_ru() {
    use crate::registry::{InstallPreview, PreparedInstall, PreviewFileTarget, PreviewPatchTarget};
    use crate::template::{PatchFormat, ProgramRule, ThemeCondition, WriteMode};
    use crate::tui::app::{ConfirmAction, ConfirmModalState};

    let parsed_rule = ProgramRule::from_toml(concat!(
        "version = 2\n",
        "name = \"V2Modal\"\n",
        "template = \"v2.tmpl\"\n",
        "output_path = \"~/.config/v2/colors.conf\"\n",
        "[[patches]]\n",
        "format = \"ini\"\n",
        "path = \"~/.config/v2/app.ini\"\n",
        "section = \"Theme\"\n",
        "[patches.set]\n",
        "mode = \"dark\"\n",
    ))
    .unwrap();
    let prepared = vec![PreparedInstall {
        preview: InstallPreview {
            id: "v2modal".into(),
            repo: "official".into(),
            name: "V2Modal".into(),
            output_path: Some("~/.config/v2/colors.conf".into()),
            target_config: Some("~/.config/v2/app.conf".into()),
            extra_files: vec![PreviewFileTarget {
                output_path: "~/.config/v2/extra.css".into(),
                target_config: Some("~/.config/v2/style.css".into()),
                write_mode: WriteMode::CreateIfMissing,
                when: ThemeCondition::Dark,
            }],
            patches: vec![
                PreviewPatchTarget {
                    path: "~/.config/v2/app.ini".into(),
                    format: PatchFormat::Ini,
                    create_if_missing: true,
                    when: ThemeCondition::Always,
                },
                PreviewPatchTarget {
                    path: "~/.config/v2/settings.json".into(),
                    format: PatchFormat::Json,
                    create_if_missing: false,
                    when: ThemeCondition::Light,
                },
                PreviewPatchTarget {
                    path: "~/.config/v2/hypr.conf".into(),
                    format: PatchFormat::MarkerBlock,
                    create_if_missing: true,
                    when: ThemeCondition::Always,
                },
            ],
            reload_cmd: None,
            reload_trust: crate::template::HookTrustLevel::Green,
            has_local_conflict: false,
            rule_version: 2,
            template_version: 1,
        },
        rule_bytes: Vec::new(),
        template_bytes: None,
        extra_templates: Vec::new(),
        parsed_rule,
    }];

    for lang in [crate::config::Language::En, crate::config::Language::Ru] {
        let mut state = AppState::new(AppConfig {
            language: lang,
            ..Default::default()
        });
        let t = get_translations(lang);
        state.active_modal = Some(ActiveModal::Confirm(ConfirmModalState {
            title: t.tui.registry_confirm_install_title.to_string(),
            warning_lines: Vec::new(),
            action: ConfirmAction::InstallProgram {
                id: "v2modal".into(),
                prepared: prepared.clone(),
            },
            scroll: 0,
            default_cancel: false,
            show_yellow_hook_warning: false,
            focus_cancel: false,
        }));

        let backend = TestBackend::new(110, 36);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal
            .draw(|f| {
                views::render_apps(f, f.area(), &state);
                views::render_active_modal(f, f.area(), &state);
            })
            .unwrap();

        let buf = terminal.backend().buffer();
        let text: String = (0..36)
            .flat_map(|y| (0..110).map(move |x| buf[(x, y)].symbol()))
            .collect();

        for expected in [
            t.tui.registry_modal_field_extra_file.trim(),
            t.tui.registry_modal_field_patch.trim(),
            "~/.config/v2/extra.css",
            "~/.config/v2/style.css",
            "[create_if_missing]",
            "[dark]",
            "~/.config/v2/app.ini",
            "[patch:ini]",
            "~/.config/v2/settings.json",
            "[patch:json]",
            "[create_if_missing=false]",
            "[light]",
            "~/.config/v2/hypr.conf",
            "[patch:marker]",
        ] {
            assert!(
                text.contains(expected),
                "Expected modal ({lang:?}) to contain '{expected}', got:\n{text}"
            );
        }
    }
}

#[test]
fn test_render_apply_lists_extra_targets_indented_under_enabled_program() {
    let mut state = AppState::new(AppConfig {
        language: crate::config::Language::En,
        ..Default::default()
    });
    state.programs = vec![ProgramItem {
        id: "v2app".into(),
        name: "V2App".into(),
        output_path: "~/.config/v2app/colors.conf".into(),
        extra_targets: vec![
            "~/.config/v2app/extra.css [dark]".into(),
            "~/.config/v2app/settings.json [patch:json]".into(),
        ],
        enabled: true,
        reload_cmd: None,
        reload_desc: None,
        hook_enabled: false,
        rule: None,
        catalog_status: None,
    }];

    let backend = TestBackend::new(100, 24);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal
        .draw(|f| views::render_apply(f, f.area(), &state))
        .unwrap();

    let buf = terminal.backend().buffer();
    let rows: Vec<String> = (0..24)
        .map(|y| (0..100).map(|x| buf[(x, y)].symbol()).collect::<String>())
        .collect();
    let full = rows.join("\n");

    let main_row = rows
        .iter()
        .position(|r| r.contains("~/.config/v2app/colors.conf"))
        .expect("main output_path row must be rendered");
    let extra_row_1 = rows
        .iter()
        .position(|r| r.contains("~/.config/v2app/extra.css [dark]"))
        .expect("first extra_target must be rendered");
    let extra_row_2 = rows
        .iter()
        .position(|r| r.contains("~/.config/v2app/settings.json [patch:json]"))
        .expect("second extra_target must be rendered");

    assert!(extra_row_1 > main_row && extra_row_2 > extra_row_1);
    assert!(
        rows[extra_row_1].starts_with("│     "),
        "extra_target row must be indented under enabled program, got: '{}'",
        rows[extra_row_1]
    );
    assert!(full.contains("~/.config/v2app/settings.json [patch:json]"));
}

#[cfg(feature = "registry")]
#[test]
fn test_trigger_remove_program_lists_rule_primary_and_deduped_extra_templates() {
    let full_rule = crate::template::ProgramRule::from_toml(concat!(
        "version = 2\n",
        "name = \"FullV2\"\n",
        "template = \"full.tmpl\"\n",
        "output_path = \"~/.config/full/colors.conf\"\n",
        "[[files]]\n",
        "template = \"full-extra.tmpl\"\n",
        "output_path = \"~/.config/full/extra.conf\"\n",
        "[[files]]\n",
        "content = \"static = 1\"\n",
        "output_path = \"~/.config/full/static.conf\"\n",
        "[[patches]]\n",
        "format = \"marker_block\"\n",
        "path = \"~/.config/full/rc.conf\"\n",
        "template = \"full-marker.tmpl\"\n",
        "[[patches]]\n",
        "format = \"marker_block\"\n",
        "path = \"~/.config/full/rc2.conf\"\n",
        "template = \"full-extra.tmpl\"\n",
    ))
    .unwrap();

    let patch_only_rule = crate::template::ProgramRule::from_toml(concat!(
        "version = 2\n",
        "name = \"PatchOnly\"\n",
        "[[patches]]\n",
        "format = \"ini\"\n",
        "path = \"~/.config/patchonly/app.ini\"\n",
        "section = \"Theme\"\n",
        "[patches.set]\n",
        "theme = \"dark\"\n",
    ))
    .unwrap();

    let mut state = AppState::new(AppConfig {
        language: crate::config::Language::En,
        ..Default::default()
    });
    state.programs = vec![
        AppState::build_program_item_from_rule(
            full_rule,
            &[],
            Some(crate::registry::CatalogStatus::Installed {
                repo: "official".into(),
                update_available: None,
                locally_modified: false,
            }),
            crate::config::Language::En,
        ),
        AppState::build_program_item_from_rule(
            patch_only_rule,
            &[],
            Some(crate::registry::CatalogStatus::Installed {
                repo: "official".into(),
                update_available: None,
                locally_modified: false,
            }),
            crate::config::Language::En,
        ),
    ];

    state.selected_program_idx = 0;
    state.trigger_remove_program();
    let modal0 = state.confirm_modal().unwrap();
    assert!(
        modal0
            .warning_lines
            .contains(&"• rules/fullv2.toml".to_string())
    );
    assert!(
        modal0
            .warning_lines
            .contains(&"• templates/full.tmpl".to_string())
    );
    assert!(
        modal0
            .warning_lines
            .contains(&"• templates/full-extra.tmpl".to_string())
    );
    assert!(
        modal0
            .warning_lines
            .contains(&"• templates/full-marker.tmpl".to_string())
    );
    assert_eq!(
        modal0
            .warning_lines
            .iter()
            .filter(|l| l.as_str() == "• templates/full-extra.tmpl")
            .count(),
        1,
        "Extra templates must be deduplicated"
    );

    state.selected_program_idx = 1;
    state.trigger_remove_program();
    let modal1 = state.confirm_modal().unwrap();
    assert!(
        modal1
            .warning_lines
            .contains(&"• rules/patchonly.toml".to_string())
    );
    assert!(
        !modal1
            .warning_lines
            .iter()
            .any(|l| l.contains("templates/")),
        "Pure INI patch rule without templates must not list empty template entries: {:?}",
        modal1.warning_lines
    );
}

#[test]
fn test_step1_renders_preset_source_in_en_and_ru() {
    let resolved = crate::core::presets::resolve_preset_from("catppuccin", None)
        .expect("built-in catppuccin preset should resolve");

    for (lang, expected_label) in [
        (crate::config::Language::En, "Preset:"),
        (crate::config::Language::Ru, "Пресет:"),
    ] {
        let backend = TestBackend::new(120, 30);
        let mut terminal = Terminal::new(backend).expect("failed to create test terminal");

        let config = AppConfig {
            language: lang,
            ..Default::default()
        };
        let mut state = AppState::new(config);
        state.palette = Some(resolved.palette.clone());
        state.active_preset = Some(resolved.info.id.clone());
        state.active_preset_hash = Some(resolved.fingerprint.clone());

        terminal
            .draw(|f| {
                views::render_theme(f, f.area(), &state);
            })
            .expect("draw theme with preset succeeded");

        let buffer = terminal.backend().buffer();
        let mut rendered = String::new();
        for y in 0..8 {
            for x in 0..120 {
                rendered.push_str(buffer[(x, y)].symbol());
            }
            rendered.push('\n');
        }
        assert!(
            rendered.contains(expected_label),
            "Expected '{expected_label}' in Step 1 header for {lang:?}, got:\n{rendered}"
        );
        assert!(
            rendered.contains("catppuccin"),
            "Expected 'catppuccin' in Step 1 header for {lang:?}, got:\n{rendered}"
        );
    }
}

#[test]
fn test_wizard_save_preserves_active_preset_when_wallpaper_unchanged() {
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_wizard_preset_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let cfg_path = temp_dir.join("config.toml");

    let resolved = crate::core::presets::resolve_preset_from("nord", None)
        .expect("built-in nord preset should resolve");

    let config = AppConfig {
        language: crate::config::Language::En,
        tui_theme: crate::config::TuiTheme::Dark,
        preset: Some(resolved.info.id.clone()),
        ..Default::default()
    };
    let mut state = AppState::new(config);
    state.custom_config_path = Some(cfg_path.clone());
    state.palette = Some(resolved.palette.clone());
    state.active_preset = Some(resolved.info.id.clone());
    state.active_preset_hash = Some(resolved.fingerprint.clone());

    // 1. Open wizard from main and change only language/theme -> active preset and palette must stay intact
    state.open_wizard_from_main();
    if let Some(ref mut wizard) = state.wizard_state {
        wizard.config.language = crate::config::Language::Ru;
        wizard.config.tui_theme = crate::config::TuiTheme::Light;
    }
    state.finish_wizard().unwrap();

    assert_eq!(state.active_preset.as_deref(), Some("nord"));
    assert_eq!(
        state.active_preset_hash.as_deref(),
        Some(resolved.fingerprint.as_str())
    );
    assert_eq!(state.palette.as_ref(), Some(&resolved.palette));
    assert_eq!(state.config.preset.as_deref(), Some("nord"));

    // 2. Open wizard from main and change manual wallpaper -> config.preset must be cleared (and active_preset cleared when reloaded)
    let wall_png = temp_dir.join("wall.png");
    let png_bytes = [
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x08, 0xd7, 0x63, 0xf8,
        0xcf, 0xc0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xdd, 0x8d, 0xb0, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    std::fs::write(&wall_png, png_bytes).unwrap();

    state.open_wizard_from_main();
    if let Some(ref mut wizard) = state.wizard_state {
        wizard.config.wallpaper_backend = WallpaperBackend::Manual;
        wizard.config.manual_wallpaper_path = Some(wall_png.display().to_string());
    }
    state.finish_wizard().unwrap();

    assert!(state.config.preset.is_none());
    let persisted = AppConfig::load_from_path(&cfg_path).unwrap();
    assert!(persisted.preset.is_none());
    #[cfg(feature = "images")]
    {
        assert!(state.active_preset.is_none());
        assert!(state.active_preset_hash.is_none());
    }

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_tui_apply_preset_writes_preset_state_cache() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_apply_preset_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let kitty_conf = temp_dir.join("kitty.conf");
    std::fs::write(&kitty_conf, "font_size 11.0\n").unwrap();
    std::fs::write(
        temp_dir.join("kitty.tmpl"),
        "background {{ terminal.background.hex }}\n",
    )
    .unwrap();

    let custom_rule = crate::template::ProgramRule {
        id: String::new(),
        version: 2,
        name: "TestKitty".to_string(),
        template: "kitty.tmpl".to_string(),
        output_path: temp_dir.join("colors-termonet.conf"),
        target_config: Some(kitty_conf.clone()),
        import_line: Some("include colors-termonet.conf".to_string()),
        import_position: crate::template::ImportPosition::Bottom,
        reload_cmd: None,
        comment_style: Some(crate::template::CommentStyle::Hash),
        files: vec![],
        patches: vec![],
    };

    let resolved = crate::core::presets::resolve_preset_from("nord", None)
        .expect("built-in nord preset should resolve");

    let cfg_path = temp_dir.join("config.toml");
    let state_path = temp_dir.join("state.toml");
    let config = AppConfig {
        language: crate::config::Language::En,
        create_backups: true,
        ..Default::default()
    };
    let mut state = AppState::new(config);
    state.custom_config_path = Some(cfg_path.clone());
    state.custom_state_path = Some(state_path.clone());
    state.custom_templates_dir = Some(temp_dir.clone());
    state.palette = Some(resolved.palette.clone());
    state.active_preset = Some(resolved.info.id.clone());
    state.active_preset_hash = Some(resolved.fingerprint.clone());
    // Session override disables backups for this run without mutating config.toml
    state.session_create_backups = Some(false);

    state.programs = vec![ProgramItem {
        id: "testkitty".to_string(),
        name: "TestKitty".to_string(),
        output_path: temp_dir.join("colors-termonet.conf").display().to_string(),
        extra_targets: Vec::new(),
        enabled: true,
        reload_cmd: None,
        reload_desc: None,
        hook_enabled: false,
        rule: Some(custom_rule),
        catalog_status: None,
    }];

    state.apply_theme().unwrap();

    // State cache records preset name and fingerprint
    let cache = crate::config::AppStateCache::load_from_path(&state_path).unwrap();
    assert_eq!(cache.last_preset.as_deref(), Some("nord"));
    assert_eq!(
        cache.last_preset_fingerprint.as_deref(),
        Some(resolved.fingerprint.as_str())
    );
    assert!(cache.last_wallpaper_path.is_none());
    assert!(cache.last_scheme_variant.is_none());

    // Ordinary TUI auto-save persists enabled_programs while keeping config.create_backups intact
    let saved_cfg = AppConfig::load_from_path(&cfg_path).unwrap();
    assert!(
        saved_cfg
            .enabled_programs
            .contains(&"testkitty".to_string())
    );
    assert!(
        saved_cfg.create_backups,
        "session_create_backups override must not leak into config.toml"
    );
    assert!(
        !temp_dir.join("kitty.conf.bak").exists(),
        "effective_create_backups() == false must suppress .bak creation"
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_tui_v2_source_picker_live_preview_rollback_and_confirm() {
    use crate::core::{PaletteOptions, SchemeVariant};
    use crate::tui::app::SourcePickerItem;

    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_v2_source_picker_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let cfg_path = temp_dir.join("config.toml");
    let empty_presets_dir = temp_dir.join("presets");
    std::fs::create_dir_all(&empty_presets_dir).unwrap();

    let seed_a = RgbColor::new(0x38, 0x5e, 0x72);
    let seed_b = RgbColor::new(0xaa, 0x44, 0x22);
    let initial_opts = PaletteOptions {
        variant: SchemeVariant::Vibrant,
        contrast_level: 0.25,
    };
    let initial_palette =
        GeneratedPalette::from_seed_color_with_options(seed_b.into(), initial_opts);

    let mut state = AppState::new(AppConfig {
        language: crate::config::Language::En,
        ..Default::default()
    });
    state.custom_config_path = Some(cfg_path.clone());
    state.custom_presets_dir = Some(empty_presets_dir);
    state.current_step = Step::Theme;
    state.palette = Some(initial_palette.clone());
    state.wallpaper_path = Some("/tmp/original-wall.png".to_string());
    state.seed_candidates = vec![seed_a, seed_b];
    state.selected_seed_idx = 1;
    state.session_scheme_variant = Some(SchemeVariant::Vibrant);
    state.session_contrast_level = Some(0.25);

    // Open SourcePicker with 'p'
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('p'),
    ));
    let preset_idx = match state.active_modal.as_ref() {
        Some(ActiveModal::SourcePicker(sp)) => sp
            .items
            .iter()
            .position(|item| matches!(item, SourcePickerItem::Preset { .. }))
            .expect("built-in presets should be listed"),
        other => panic!("expected SourcePicker modal, got {other:?}"),
    };

    // Move Down to the first built-in preset and verify live preview updates palette
    for _ in 0..preset_idx {
        state.handle_key(crossterm::event::KeyEvent::from(
            crossterm::event::KeyCode::Down,
        ));
    }
    let previewed_id = state
        .active_preset
        .clone()
        .expect("hovering over preset must live-preview it");
    assert_ne!(state.palette.as_ref(), Some(&initial_palette));

    // Press Esc -> lossless rollback of entire snapshot with ZERO config.toml write
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Esc,
    ));
    assert!(state.active_modal.is_none());
    assert_eq!(state.palette.as_ref(), Some(&initial_palette));
    assert!(state.active_preset.is_none());
    assert!(state.active_preset_hash.is_none());
    assert_eq!(
        state.wallpaper_path.as_deref(),
        Some("/tmp/original-wall.png")
    );
    assert!(state.custom_seed_color.is_none());
    assert_eq!(state.seed_candidates, vec![seed_a, seed_b]);
    assert_eq!(state.selected_seed_idx, 1);
    assert_eq!(state.session_scheme_variant, Some(SchemeVariant::Vibrant));
    assert_eq!(state.session_contrast_level, Some(0.25));
    assert!(
        !cfg_path.exists(),
        "Esc rollback in SourcePicker must not write config.toml"
    );

    // Reopen, navigate to preset, and press Enter -> persists config.preset & hides engine rows
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('p'),
    ));
    for _ in 0..preset_idx {
        state.handle_key(crossterm::event::KeyEvent::from(
            crossterm::event::KeyCode::Down,
        ));
    }
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Enter,
    ));

    assert!(state.active_modal.is_none());
    assert_eq!(state.active_preset.as_deref(), Some(previewed_id.as_str()));
    assert_eq!(state.config.preset.as_deref(), Some(previewed_id.as_str()));
    assert!(cfg_path.exists());
    let saved = AppConfig::load_from_path(&cfg_path).unwrap();
    assert_eq!(saved.preset.as_deref(), Some(previewed_id.as_str()));

    let rows = state.visible_theme_rows();
    assert_eq!(rows, vec![ThemeControlRow::Mode, ThemeControlRow::Source]);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_tui_v2_variant_picker_live_preview_rollback_and_confirm() {
    use crate::core::{PaletteOptions, SchemeVariant};

    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_v2_variant_picker_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let cfg_path = temp_dir.join("config.toml");

    let seed = RgbColor::new(0x38, 0x5e, 0x72);
    let content_pal = GeneratedPalette::from_seed_color_with_options(
        seed.into(),
        PaletteOptions {
            variant: SchemeVariant::Content,
            contrast_level: 0.0,
        },
    );
    let vibrant_pal = GeneratedPalette::from_seed_color_with_options(
        seed.into(),
        PaletteOptions {
            variant: SchemeVariant::Vibrant,
            contrast_level: 0.0,
        },
    );

    let mut state = AppState::new(AppConfig {
        scheme_variant: SchemeVariant::Content,
        contrast_level: 0.0,
        ..Default::default()
    });
    state.custom_config_path = Some(cfg_path.clone());
    state.current_step = Step::Theme;
    state.palette = Some(content_pal.clone());
    state.custom_seed_color = Some(seed);
    state.session_scheme_variant = Some(SchemeVariant::Content);

    let start_idx = SchemeVariant::ALL
        .iter()
        .position(|&v| v == SchemeVariant::Content)
        .unwrap();
    let target_idx = SchemeVariant::ALL
        .iter()
        .position(|&v| v == SchemeVariant::Vibrant)
        .unwrap();

    // Open VariantPicker with 'v' and move to Vibrant
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('v'),
    ));
    assert!(matches!(
        state.active_modal,
        Some(ActiveModal::VariantPicker(_))
    ));
    for _ in start_idx..target_idx {
        state.handle_key(crossterm::event::KeyEvent::from(
            crossterm::event::KeyCode::Down,
        ));
    }
    assert_eq!(state.palette.as_ref(), Some(&vibrant_pal));

    // Esc restores Content palette & session override without touching config.toml
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Esc,
    ));
    assert!(state.active_modal.is_none());
    assert_eq!(state.palette.as_ref(), Some(&content_pal));
    assert_eq!(state.config.scheme_variant, SchemeVariant::Content);
    assert_eq!(state.session_scheme_variant, Some(SchemeVariant::Content));
    assert!(
        !cfg_path.exists(),
        "Esc rollback in VariantPicker must not write config.toml"
    );

    // Reopen, navigate to Vibrant, and press Enter -> saves config.toml & clears session override
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('v'),
    ));
    for _ in start_idx..target_idx {
        state.handle_key(crossterm::event::KeyEvent::from(
            crossterm::event::KeyCode::Down,
        ));
    }
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Enter,
    ));

    assert!(state.active_modal.is_none());
    assert_eq!(state.config.scheme_variant, SchemeVariant::Vibrant);
    assert!(state.session_scheme_variant.is_none());
    assert_eq!(state.palette.as_ref(), Some(&vibrant_pal));
    let saved = AppConfig::load_from_path(&cfg_path).unwrap();
    assert_eq!(saved.scheme_variant, SchemeVariant::Vibrant);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_tui_v2_settings_modal_saves_all_system_fields_and_launches_wizard() {
    use crate::config::{FontMode, Language};

    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_v2_settings_modal_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let cfg_path = temp_dir.join("config.toml");

    let mut state = AppState::new(AppConfig {
        language: Language::En,
        font_mode: FontMode::Pixel,
        display_server: DisplayServer::Wayland,
        create_backups: false,
        auto_update_rules: false,
        ..Default::default()
    });
    state.custom_config_path = Some(cfg_path.clone());
    state.session_create_backups = Some(true);

    // 's' opens compact Settings modal (NOT Wizard)
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('s'),
    ));
    assert!(!state.is_wizard);
    assert!(matches!(state.active_modal, Some(ActiveModal::Settings(_))));

    // Row 0: Language En -> Ru
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Enter,
    ));
    assert_eq!(state.config.language, Language::Ru);

    // Row 1: TuiStyle Expressive -> Classic
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Down,
    ));
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Enter,
    ));
    assert_eq!(state.config.tui_style, crate::config::TuiStyle::Classic);

    // Row 2: FontMode Pixel -> Standard
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Down,
    ));
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char(' '),
    ));
    assert_eq!(state.config.font_mode, FontMode::Standard);

    // Row 3: HolidayEffects Auto -> Forced(NewYear) -> Off -> Auto
    assert_eq!(state.config.holiday_mode, crate::core::HolidayMode::Auto);
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Down,
    ));
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Right,
    ));
    assert_eq!(
        state.config.holiday_mode,
        crate::core::HolidayMode::Forced(crate::core::HolidayId::NewYear)
    );

    // Row 4: DisplayServer Wayland -> X11
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Down,
    ));
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Right,
    ));
    assert_eq!(state.config.display_server, DisplayServer::X11);

    // Row 5: WallpaperBackend cycles within supported X11 backends
    let x11_backends = DisplayServer::X11.supported_backends();
    let backend_before = state.config.wallpaper_backend;
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Down,
    ));
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Right,
    ));
    if x11_backends.len() > 1 {
        assert_ne!(state.config.wallpaper_backend, backend_before);
    } else {
        assert_eq!(state.config.wallpaper_backend, backend_before);
    }

    // Row 6: CreateBackups starts with config=false + session=Some(true) (displayed as On).
    // First toggle flips visible On -> Off (config=false, session=None);
    // second toggle flips Off -> On (config=true, persisted on disk).
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Down,
    ));
    assert!(state.effective_create_backups());
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Enter,
    ));
    assert!(!state.config.create_backups);
    assert!(state.session_create_backups.is_none());
    assert!(!state.effective_create_backups());
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Enter,
    ));
    assert!(state.config.create_backups);
    assert!(state.session_create_backups.is_none());
    assert!(state.effective_create_backups());

    // Row 7: AutoUpdateRules false -> true
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Down,
    ));
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Enter,
    ));
    assert!(state.config.auto_update_rules);

    let saved = AppConfig::load_from_path(&cfg_path).unwrap();
    assert_eq!(saved.language, Language::Ru);
    assert_eq!(saved.tui_style, crate::config::TuiStyle::Classic);
    assert_eq!(saved.font_mode, FontMode::Standard);
    assert_eq!(
        saved.holiday_mode,
        crate::core::HolidayMode::Forced(crate::core::HolidayId::NewYear)
    );
    assert_eq!(saved.display_server, DisplayServer::X11);
    assert_eq!(saved.wallpaper_backend, state.config.wallpaper_backend);
    assert!(saved.create_backups);
    assert!(saved.auto_update_rules);

    // Row 8: Run Initial Setup Wizard…
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Down,
    ));
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Enter,
    ));
    assert!(state.active_modal.is_none());
    assert!(state.is_wizard);
    assert!(state.wizard_state.as_ref().unwrap().opened_from_main);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_tui_v2_preview_renders_code_wcag_and_toggles_ansi_table() {
    let mut state = AppState::new(AppConfig {
        language: crate::config::Language::En,
        ..Default::default()
    });
    let seed = material_colors::color::Rgb::new(0x38, 0x5e, 0x72);
    state.palette = Some(GeneratedPalette::from_seed_color_with_options(
        seed,
        crate::core::PaletteOptions::default(),
    ));
    state.current_step = Step::Preview;
    assert_eq!(state.preview_right_pane, PreviewRightPane::Contrast);

    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    terminal
        .draw(|f| views::render_preview(f, f.area(), &state))
        .unwrap();
    let buf = terminal.backend().buffer();
    let wcag_text: String = (0..30)
        .flat_map(|y| (0..120).map(move |x| buf[(x, y)].symbol()))
        .collect();
    assert!(wcag_text.contains("Terminal & UI Preview"));
    assert!(wcag_text.contains("WCAG 2.1 Contrast"));
    assert!(wcag_text.contains(":1"));
    assert!(
        wcag_text.contains("AAA") || wcag_text.contains("AA") || wcag_text.contains("LOW"),
        "WCAG pane must display compliance badges, got:\n{wcag_text}"
    );

    // Tab switches right pane to 16 Terminal ANSI Colors table
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Tab,
    ));
    assert_eq!(state.preview_right_pane, PreviewRightPane::AnsiTable);

    terminal
        .draw(|f| views::render_preview(f, f.area(), &state))
        .unwrap();
    let buf2 = terminal.backend().buffer();
    let ansi_text: String = (0..30)
        .flat_map(|y| (0..120).map(move |x| buf2[(x, y)].symbol()))
        .collect();
    assert!(ansi_text.contains("16 Terminal ANSI Colors"));
    assert!(ansi_text.contains("00 Black"));
    assert!(ansi_text.contains("15 Bright White"));
    assert!(ansi_text.contains("Aa"));
    assert!(ansi_text.contains('■'));
    assert!(ansi_text.contains('#'));
    assert!(ansi_text.contains(":1"));
    assert!(
        ansi_text.contains("[BG]") || ansi_text.contains("[AAA]"),
        "ANSI table must show [BG]/[AAA] badges, got:\n{ansi_text}"
    );
    assert!(
        !ansi_text.contains(", "),
        "ANSI table should no longer print raw (R, G, B) tuples"
    );

    // Compact 80x24 width must render cleanly with compact labels and no truncation of #hex / :1
    let mut narrow = Terminal::new(TestBackend::new(80, 24)).unwrap();
    narrow
        .draw(|f| views::render_preview(f, f.area(), &state))
        .unwrap();
    let nbuf = narrow.backend().buffer();
    let narrow_text: String = (0..24)
        .flat_map(|y| (0..80).map(move |x| nbuf[(x, y)].symbol()))
        .collect();
    assert!(narrow_text.contains("00 Black"));
    assert!(narrow_text.contains("15 B.Wht"));
    assert!(narrow_text.contains(":1"));
}

#[test]
fn test_tui_v2_contrast_modal_manual_input_live_preview_rollback_and_save() {
    use crate::core::{PaletteOptions, SchemeVariant};
    use crossterm::event::{KeyCode, KeyEvent};

    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_v2_contrast_modal_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let cfg_path = temp_dir.join("config.toml");

    let seed = RgbColor::new(0x38, 0x5e, 0x72);
    let initial_palette = GeneratedPalette::from_seed_color_with_options(
        seed.into(),
        PaletteOptions {
            variant: SchemeVariant::Content,
            contrast_level: 0.0,
        },
    );

    let mut state = AppState::new(AppConfig {
        language: crate::config::Language::En,
        contrast_level: 0.0,
        ..Default::default()
    });
    state.custom_config_path = Some(cfg_path.clone());
    state.current_step = Step::Theme;
    state.palette = Some(initial_palette.clone());
    state.custom_seed_color = Some(seed);
    state.session_contrast_level = None;

    // Move focus to Contrast row and press Enter -> opens ContrastInput modal
    let contrast_idx = state
        .visible_theme_rows()
        .iter()
        .position(|&r| r == ThemeControlRow::Contrast)
        .expect("Contrast row must be visible without preset");
    state.selected_theme_row = contrast_idx;
    state.handle_key(KeyEvent::from(KeyCode::Enter));
    assert!(matches!(
        state.active_modal,
        Some(ActiveModal::ContrastInput(_))
    ));

    // Clear initial "0.00" and type "0,35" (comma decimal separator)
    for _ in 0..4 {
        state.handle_key(KeyEvent::from(KeyCode::Backspace));
    }
    for ch in ['0', ',', '3', '5'] {
        state.handle_key(KeyEvent::from(KeyCode::Char(ch)));
    }
    assert_eq!(state.session_contrast_level, Some(0.35));
    assert_ne!(state.palette.as_ref(), Some(&initial_palette));
    assert!(
        !cfg_path.exists(),
        "Live preview must not write config.toml before Enter"
    );

    // Render modal cleanly on both normal and compact terminals
    let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
    term.draw(|f| views::render_active_modal(f, f.area(), &state))
        .unwrap();
    let rendered: String = (0..30)
        .flat_map(|y| {
            let b = term.backend().buffer();
            (0..100).map(move |x| b[(x, y)].symbol().to_string())
        })
        .collect();
    assert!(rendered.contains("Contrast Level"));
    assert!(rendered.contains("Presets:"));
    assert!(rendered.contains("Aa"));
    assert!(rendered.contains("0,35"));

    let mut tiny = Terminal::new(TestBackend::new(60, 16)).unwrap();
    tiny.draw(|f| views::render_active_modal(f, f.area(), &state))
        .unwrap();

    // Out-of-range value "1.5" sets error_msg and blocks Enter save
    for _ in 0..4 {
        state.handle_key(KeyEvent::from(KeyCode::Backspace));
    }
    for ch in ['1', '.', '5'] {
        state.handle_key(KeyEvent::from(KeyCode::Char(ch)));
    }
    state.handle_key(KeyEvent::from(KeyCode::Enter));
    match state.active_modal.as_ref() {
        Some(ActiveModal::ContrastInput(cs)) => assert!(cs.error_msg.is_some()),
        other => panic!("Expected ContrastInput modal to stay open on error, got {other:?}"),
    }
    assert!(!cfg_path.exists());

    // Esc rolls back snapshot losslessly with zero disk write
    state.handle_key(KeyEvent::from(KeyCode::Esc));
    assert!(state.active_modal.is_none());
    assert_eq!(state.palette.as_ref(), Some(&initial_palette));
    assert_eq!(state.session_contrast_level, None);
    assert!(!cfg_path.exists());

    // Reopen, cycle preset up (0.00 -> +0.50) and down (+0.50 -> 0.00 -> -0.50), then enter 0.42 and save
    state.handle_key(KeyEvent::from(KeyCode::Enter));
    state.handle_key(KeyEvent::from(KeyCode::Up));
    match state.active_modal.as_ref() {
        Some(ActiveModal::ContrastInput(cs)) => assert_eq!(cs.input, "+0.50"),
        other => panic!("Expected ContrastInput modal, got {other:?}"),
    }
    state.handle_key(KeyEvent::from(KeyCode::Down));
    match state.active_modal.as_ref() {
        Some(ActiveModal::ContrastInput(cs)) => assert_eq!(cs.input, "0.00"),
        other => panic!("Expected ContrastInput modal, got {other:?}"),
    }
    state.handle_key(KeyEvent::from(KeyCode::Down));
    match state.active_modal.as_ref() {
        Some(ActiveModal::ContrastInput(cs)) => assert_eq!(cs.input, "-0.50"),
        other => panic!("Expected ContrastInput modal, got {other:?}"),
    }
    for _ in 0..5 {
        state.handle_key(KeyEvent::from(KeyCode::Backspace));
    }
    for ch in ['0', '.', '4', '2'] {
        state.handle_key(KeyEvent::from(KeyCode::Char(ch)));
    }
    state.handle_key(KeyEvent::from(KeyCode::Enter));
    assert!(state.active_modal.is_none());
    assert_eq!(state.session_contrast_level, None);
    assert!((state.config.contrast_level - 0.42).abs() < 1e-6);
    let saved = AppConfig::load_from_path(&cfg_path).unwrap();
    assert!((saved.contrast_level - 0.42).abs() < 1e-6);

    // Direct '-' / '+' keys step by exact 0.05 without snapping to 0.25
    state.handle_key(KeyEvent::from(KeyCode::Char('-')));
    assert!((state.config.contrast_level - 0.37).abs() < 1e-6);
    state.handle_key(KeyEvent::from(KeyCode::Char('+')));
    assert!((state.config.contrast_level - 0.42).abs() < 1e-6);
    state.handle_key(KeyEvent::from(KeyCode::Char('+')));
    assert!((state.config.contrast_level - 0.47).abs() < 1e-6);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_tui_v2_apps_details_shows_extra_targets_and_toggles_hook_with_x() {
    let mut state = AppState::new(AppConfig {
        language: crate::config::Language::En,
        ..Default::default()
    });
    state.current_step = Step::Apps;
    state.programs = vec![ProgramItem {
        id: "foot".into(),
        name: "Foot".into(),
        output_path: "~/.config/foot/colors.ini".into(),
        extra_targets: vec![
            "~/.config/foot/extra.ini [dark]".into(),
            "~/.config/foot/patch.json [patch:json]".into(),
        ],
        enabled: true,
        reload_cmd: Some("killall -SIGUSR1 foot".into()),
        reload_desc: Some("Reload service".into()),
        hook_enabled: true,
        rule: None,
        catalog_status: Some(crate::registry::CatalogStatus::LocalCustom),
    }];
    state.selected_program_idx = 0;

    let mut terminal = Terminal::new(TestBackend::new(120, 24)).unwrap();
    terminal
        .draw(|f| views::render_apps(f, f.area(), &state))
        .unwrap();
    let buf = terminal.backend().buffer();
    let text: String = (0..24)
        .flat_map(|y| (0..120).map(move |x| buf[(x, y)].symbol()))
        .collect();
    assert!(text.contains("~/.config/foot/extra.ini [dark]"));
    assert!(text.contains("~/.config/foot/patch.json [patch:json]"));
    assert!(text.contains("killall -SIGUSR1 foot"));

    // Press 'x' to toggle reload hook off and back on
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('x'),
    ));
    assert!(!state.programs[0].hook_enabled);

    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Char('x'),
    ));
    assert!(state.programs[0].hook_enabled);
}

#[test]
fn test_tui_v2_help_modal_and_narrow_terminal_stress_no_panic() {
    use crate::config::Language;

    for lang in [Language::En, Language::Ru] {
        let mut state = AppState::new(AppConfig {
            language: lang,
            ..Default::default()
        });
        let seed = material_colors::color::Rgb::new(0x42, 0x85, 0xf4);
        state.palette = Some(GeneratedPalette::from_seed_color_with_options(
            seed,
            crate::core::PaletteOptions::default(),
        ));
        state.wallpaper_path = Some("/tmp/wallpapers/sunset.png".into());
        state.seed_candidates = vec![
            RgbColor::new(0x42, 0x85, 0xf4),
            RgbColor::new(0xe6, 0x39, 0x46),
        ];
        state.status_message = Some("Status message".into());

        // '?' opens Help modal and Esc closes it
        state.handle_key(crossterm::event::KeyEvent::from(
            crossterm::event::KeyCode::Char('?'),
        ));
        assert!(matches!(state.active_modal, Some(ActiveModal::Help)));
        state.handle_key(crossterm::event::KeyEvent::from(
            crossterm::event::KeyCode::Esc,
        ));
        assert!(state.active_modal.is_none());

        for (w, h) in [(40, 12), (60, 18), (120, 35)] {
            let mut terminal = Terminal::new(TestBackend::new(w, h)).unwrap();

            // Render all 4 tabs via production render_main_frame
            for step in [Step::Theme, Step::Preview, Step::Apps, Step::Apply] {
                state.current_step = step;
                state.active_modal = None;
                terminal
                    .draw(|f| crate::tui::render_main_frame(f, &state))
                    .unwrap_or_else(|e| panic!("tab {step:?} failed at {w}x{h} ({lang:?}): {e}"));
            }

            // Render all ActiveModal variants
            state.current_step = Step::Theme;
            state.open_source_picker();
            terminal
                .draw(|f| views::render_active_modal(f, f.area(), &state))
                .unwrap();

            state.open_variant_picker();
            terminal
                .draw(|f| views::render_active_modal(f, f.area(), &state))
                .unwrap();

            state.open_contrast_input();
            terminal
                .draw(|f| views::render_active_modal(f, f.area(), &state))
                .unwrap();

            state.open_settings();
            terminal
                .draw(|f| views::render_active_modal(f, f.area(), &state))
                .unwrap();

            state.open_wallpaper_input();
            terminal
                .draw(|f| views::render_active_modal(f, f.area(), &state))
                .unwrap();

            state.open_help_modal();
            terminal
                .draw(|f| views::render_active_modal(f, f.area(), &state))
                .unwrap();

            #[cfg(feature = "registry")]
            {
                state.active_modal =
                    Some(ActiveModal::Confirm(crate::tui::app::ConfirmModalState {
                        title: "Confirm".into(),
                        warning_lines: vec!["Line 1".into(), "Line 2".into()],
                        action: crate::tui::app::ConfirmAction::RemoveProgram { id: "foot".into() },
                        scroll: 0,
                        default_cancel: true,
                        show_yellow_hook_warning: false,
                        focus_cancel: true,
                    }));
                terminal
                    .draw(|f| views::render_active_modal(f, f.area(), &state))
                    .unwrap();
            }
        }
    }
}

#[cfg(feature = "images")]
#[test]
fn test_tui_v2_lazy_seed_candidate_extraction_on_old_cache() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_v2_lazy_seed_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let wall_png = temp_dir.join("multi_color.png");

    // Generate a real 64x64 PNG with 4 distinct high-chroma color quadrants
    let mut img = image::RgbImage::new(64, 64);
    for (x, y, pixel) in img.enumerate_pixels_mut() {
        *pixel = match (x < 32, y < 32) {
            (true, true) => image::Rgb([0xe6, 0x39, 0x46]),
            (false, true) => image::Rgb([0x2a, 0x9d, 0x8f]),
            (true, false) => image::Rgb([0x1d, 0x4e, 0xd8]),
            (false, false) => image::Rgb([0xf4, 0xa2, 0x61]),
        };
    }
    img.save(&wall_png).expect("failed to write test PNG");

    let initial_seed = RgbColor::new(0x11, 0x22, 0x33);
    let mut state = AppState::new(AppConfig::default());
    state.current_step = Step::Theme;
    state.wallpaper_path = Some(wall_png.display().to_string());
    state.palette = Some(GeneratedPalette::from_seed_color_with_options(
        initial_seed.into(),
        crate::core::PaletteOptions::default(),
    ));
    state.seed_candidates = vec![initial_seed];
    state.selected_seed_idx = 0;

    // Cycling seed lazily decodes PNG, preserves index 0, and advances to index 1
    state.cycle_seed_candidate(true);

    assert!(
        state.seed_candidates.len() >= 2,
        "Expected lazy extraction to populate >= 2 candidates, got {:?}",
        state.seed_candidates
    );
    assert_eq!(state.seed_candidates[0], initial_seed);
    assert_eq!(state.selected_seed_idx, 1);
    assert_eq!(
        state.palette.as_ref().map(|p| p.seed_color),
        Some(state.seed_candidates[1])
    );
    assert_ne!(state.seed_candidates[1], initial_seed);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_tui_v2_language_switch_refreshes_program_descriptions_and_clears_status() {
    use crate::config::Language;
    use crate::i18n::get_translations;

    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_v2_lang_switch_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let cfg_path = temp_dir.join("config.toml");

    let mut state = AppState::new(AppConfig {
        language: Language::En,
        ..Default::default()
    });
    state.custom_config_path = Some(cfg_path.clone());
    state.programs = vec![
        ProgramItem {
            id: "kitty".into(),
            name: "Kitty".into(),
            output_path: "~/.config/kitty/colors.conf".into(),
            extra_targets: Vec::new(),
            enabled: true,
            reload_cmd: Some("killall -SIGUSR1 kitty".into()),
            reload_desc: Some(get_translations(Language::En).tui.hook_desc_kitty.into()),
            hook_enabled: true,
            rule: None,
            catalog_status: None,
        },
        ProgramItem {
            id: "custom".into(),
            name: "CustomApp".into(),
            output_path: "~/.config/custom/colors.conf".into(),
            extra_targets: Vec::new(),
            enabled: true,
            reload_cmd: Some("custom --reload".into()),
            reload_desc: Some(get_translations(Language::En).tui.hook_desc_generic.into()),
            hook_enabled: true,
            rule: None,
            catalog_status: None,
        },
    ];
    state.status_message = Some("Stale English status".into());
    state.status_is_error = false;
    state.status_expires_at = Some(std::time::Instant::now() + std::time::Duration::from_secs(4));

    // Open Settings modal and toggle row 0 (Language En -> Ru)
    state.open_settings();
    state.handle_key(crossterm::event::KeyEvent::from(
        crossterm::event::KeyCode::Enter,
    ));

    assert_eq!(state.config.language, Language::Ru);
    assert!(
        state.status_message.is_none(),
        "Language switch must clear stale status_message"
    );
    assert!(state.status_expires_at.is_none());
    assert!(!state.status_is_error);
    let ru = get_translations(Language::Ru);
    assert_eq!(
        state.programs[0].reload_desc.as_deref(),
        Some(ru.tui.hook_desc_kitty)
    );
    assert_eq!(
        state.programs[1].reload_desc.as_deref(),
        Some(ru.tui.hook_desc_generic)
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_tui_v2_status_expiry_clears_info_but_preserves_errors() {
    let mut state = AppState::new(AppConfig::default());

    // Non-error status gets an expiry deadline and clears once expired
    state.status_message = Some("Theme applied".into());
    state.status_is_error = false;
    state.status_expires_at = Some(std::time::Instant::now() - std::time::Duration::from_secs(1));

    assert!(state.tick_status_expiry());
    assert!(state.status_message.is_none());
    assert!(state.status_expires_at.is_none());
    assert!(!state.status_is_error);

    // Calling again when empty returns false
    assert!(!state.tick_status_expiry());

    // Error status has no expiry and must stay visible
    state.status_message = Some("Fatal error".into());
    state.status_is_error = true;
    state.status_expires_at = None;

    assert!(!state.tick_status_expiry());
    assert_eq!(state.status_message.as_deref(), Some("Fatal error"));
    assert!(state.status_is_error);
}

#[test]
fn test_tui_v2_f1_toggles_help_modal_and_footer_fits_80_cols() {
    use crate::config::Language;

    for lang in [Language::En, Language::Ru] {
        let mut state = AppState::new(AppConfig {
            language: lang,
            ..Default::default()
        });
        let seed = material_colors::color::Rgb::new(0x42, 0x85, 0xf4);
        state.palette = Some(GeneratedPalette::from_seed_color_with_options(
            seed,
            crate::core::PaletteOptions::default(),
        ));

        // F1 opens Help modal and F1 closes it
        state.handle_key(crossterm::event::KeyEvent::from(
            crossterm::event::KeyCode::F(1),
        ));
        assert!(matches!(state.active_modal, Some(ActiveModal::Help)));

        let mut modal_term = Terminal::new(TestBackend::new(80, 26)).unwrap();
        modal_term
            .draw(|f| views::render_active_modal(f, f.area(), &state))
            .unwrap();
        let modal_buf = modal_term.backend().buffer();
        let modal_text: String = (0..26)
            .flat_map(|y| (0..80).map(move |x| modal_buf[(x, y)].symbol()))
            .collect();
        assert!(modal_text.contains("F1 / ?"));
        assert!(modal_text.contains("w / o"));

        state.handle_key(crossterm::event::KeyEvent::from(
            crossterm::event::KeyCode::F(1),
        ));
        assert!(state.active_modal.is_none());

        // Verify all 4 tabs fit strictly within 80 columns in both EN and RU for both styles
        for style in [
            crate::config::TuiStyle::Expressive,
            crate::config::TuiStyle::Classic,
        ] {
            state.config.tui_style = style;
            for step in [Step::Theme, Step::Preview, Step::Apps, Step::Apply] {
                state.current_step = step;
                let mut footer_term = Terminal::new(TestBackend::new(80, 1)).unwrap();
                footer_term
                    .draw(|f| render_footer(f, f.area(), &state))
                    .unwrap();
                let buf = footer_term.backend().buffer();
                let row: String = (0..80).map(|x| buf[(x, 0)].symbol()).collect();
                let ok = match style {
                    crate::config::TuiStyle::Expressive => {
                        row.contains("F1/?") && row.contains("q ")
                    }
                    crate::config::TuiStyle::Classic => {
                        row.contains("[F1/?]") && row.contains("[q]")
                    }
                };
                assert!(
                    ok,
                    "Footer for {step:?} ({lang:?}, {style:?}) clipped at 80 cols: '{row}'"
                );
            }
        }
    }
}

#[test]
fn test_tui_v2_source_picker_swatches_truncation_and_theme_surface_preview() {
    use crate::tui::app::SourcePickerItem;

    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_v2_source_swatches_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    let presets_dir = temp_dir.join("presets");
    std::fs::create_dir_all(&presets_dir).unwrap();

    // Create a local custom preset with a very long description to verify safe truncation
    let long_desc = "A".repeat(160);
    std::fs::write(
        presets_dir.join("my-long-custom.toml"),
        format!(
            "version = 1\nname = \"Long Custom\"\ndescription = \"{long_desc}\"\nseed = \"#385e72\"\n"
        ),
    )
    .unwrap();

    let mut state = AppState::new(AppConfig {
        language: crate::config::Language::Ru,
        ..Default::default()
    });
    state.custom_presets_dir = Some(presets_dir);
    let seed = material_colors::color::Rgb::new(0x42, 0x85, 0xf4);
    state.palette = Some(GeneratedPalette::from_seed_color_with_options(
        seed,
        crate::core::PaletteOptions::default(),
    ));
    state.current_step = Step::Theme;

    // Tall terminal (>= 24 height, >= 76 width) renders Live Surface Preview card
    let mut tall_term = Terminal::new(TestBackend::new(100, 28)).unwrap();
    tall_term
        .draw(|f| views::render_theme(f, f.area(), &state))
        .unwrap();
    let tall_buf = tall_term.backend().buffer();
    let tall_text: String = (0..28)
        .flat_map(|y| (0..100).map(move |x| tall_buf[(x, y)].symbol()))
        .collect();
    assert!(tall_text.contains("Превью поверхности"));
    assert!(tall_text.contains("Aa"));
    assert!(!tall_text.contains("Основной (Primary)"));

    // Open SourcePicker and verify pre-computed swatches on every preset item
    state.open_source_picker();
    let preset_count = match state.active_modal.as_ref() {
        Some(ActiveModal::SourcePicker(sp)) => sp
            .items
            .iter()
            .filter(|item| match item {
                SourcePickerItem::Preset { swatches, .. } => {
                    swatches.iter().any(|c| *c != RgbColor::new(0, 0, 0))
                }
                _ => false,
            })
            .count(),
        other => panic!("expected SourcePicker modal, got {other:?}"),
    };
    assert!(
        preset_count >= 11,
        "Expected 10 built-in + 1 local preset with populated swatches, got {preset_count}"
    );

    // Render SourcePicker at 80x24 and verify ellipsis truncation without border corruption
    let mut picker_term = Terminal::new(TestBackend::new(80, 24)).unwrap();
    picker_term
        .draw(|f| views::render_active_modal(f, f.area(), &state))
        .unwrap();
    let picker_buf = picker_term.backend().buffer();
    let picker_text: String = (0..24)
        .flat_map(|y| (0..80).map(move |x| picker_buf[(x, y)].symbol()))
        .collect();
    assert!(picker_text.contains("[встроенный]"));
    assert!(picker_text.contains("[локальный]"));
    assert!(picker_text.contains('…'));

    // Narrow 40x12 stress check on SourcePicker and Theme view
    let mut narrow_term = Terminal::new(TestBackend::new(40, 12)).unwrap();
    narrow_term
        .draw(|f| {
            views::render_theme(f, f.area(), &state);
            views::render_active_modal(f, f.area(), &state);
        })
        .unwrap();

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_apps_details_and_apply_summary_deduplicate_repeated_patch_targets() {
    use crate::template::ProgramRule;

    let mut rule_toml = String::from(
        "version = 2\nname = \"KDE Colors\"\ntemplate = \"kde.tmpl\"\noutput_path = \"~/.local/share/color-schemes/Termonet.colors\"\n",
    );
    for idx in 1..=9 {
        rule_toml.push_str(&format!(
            "\n[[patches]]\nformat = \"ini\"\npath = \"~/.config/kdeglobals\"\nsection = \"Color{idx}\"\n[patches.set]\nBackgroundNormal = \"1,2,3\"\n"
        ));
    }
    let rule = ProgramRule::from_toml(&rule_toml).unwrap();

    let mut state = AppState::new_deferred(
        AppConfig {
            language: crate::config::Language::En,
            enabled_programs: vec!["kde-colors".to_string()],
            ..Default::default()
        },
        false,
    );
    state.programs = vec![ProgramItem {
        id: "kde-colors".to_string(),
        name: "KDE Colors".to_string(),
        output_path: rule.primary_display_path(),
        extra_targets: rule.extra_display_targets(),
        enabled: true,
        reload_cmd: None,
        reload_desc: None,
        hook_enabled: false,
        rule: Some(rule),
        catalog_status: Some(crate::registry::CatalogStatus::LocalCustom),
    }];

    // 1. 3. Apps Details card shows [patch:ini x9] once
    let mut term = Terminal::new(TestBackend::new(110, 22)).unwrap();
    term.draw(|f| views::render_apps(f, f.area(), &state))
        .unwrap();
    let apps_buf = term.backend().buffer();
    let apps_text: String = (0..22)
        .flat_map(|y| (0..110).map(move |x| apps_buf[(x, y)].symbol()))
        .collect();
    assert_eq!(apps_text.matches("~/.config/kdeglobals").count(), 1);
    assert!(apps_text.contains("[patch:ini x9]"));

    // 2. 4. Apply execution plan shows [patch:ini x9] once
    term.draw(|f| views::render_apply(f, f.area(), &state))
        .unwrap();
    let apply_buf = term.backend().buffer();
    let apply_text: String = (0..22)
        .flat_map(|y| (0..110).map(move |x| apply_buf[(x, y)].symbol()))
        .collect();
    assert_eq!(apply_text.matches("~/.config/kdeglobals").count(), 1);
    assert!(apply_text.contains("[patch:ini x9]"));
}

#[cfg(feature = "registry")]
#[test]
fn test_force_update_modal_does_not_show_yellow_hook_warning_and_refresh_preserves_toggles() {
    use crate::template::ProgramRule;

    // 1. ForceUpdatePrograms keeps focus_cancel = true without rendering yellow hook banner
    let mut state = AppState::new_deferred(
        AppConfig {
            language: crate::config::Language::En,
            ..Default::default()
        },
        false,
    );
    let t = get_translations(crate::config::Language::En);
    state.active_modal = Some(ActiveModal::Confirm(crate::tui::app::ConfirmModalState {
        title: t.tui.registry_confirm_update_title.to_string(),
        warning_lines: vec!["Modified rules: kitty".to_string()],
        action: crate::tui::app::ConfirmAction::ForceUpdatePrograms {
            ids: vec!["kitty".to_string()],
        },
        scroll: 0,
        default_cancel: true,
        show_yellow_hook_warning: false,
        focus_cancel: true,
    }));

    let mut term = Terminal::new(TestBackend::new(100, 24)).unwrap();
    term.draw(|f| views::render_active_modal(f, f.area(), &state))
        .unwrap();
    let modal_buf = term.backend().buffer();
    let modal_text: String = (0..24)
        .flat_map(|y| (0..100).map(move |x| modal_buf[(x, y)].symbol()))
        .collect();
    assert!(!modal_text.contains(t.tui.registry_hook_yellow_warning));

    // 2. Unsaved enabled & hook_enabled toggles survive refresh_catalog()
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_tui_refresh_preserve_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let rule = ProgramRule::from_toml(
        "version = 1\nname = \"Kitty\"\ntemplate = \"kitty.tmpl\"\noutput_path = \"~/.config/kitty/colors.conf\"\nreload_cmd = \"killall -SIGUSR1 kitty\"\n",
    )
    .unwrap();
    std::fs::write(
        temp_dir.join("kitty.toml"),
        toml::to_string_pretty(&rule).unwrap(),
    )
    .unwrap();

    let mut local_state = AppState::new_deferred(AppConfig::default(), false);
    local_state.custom_rules_dir = Some(temp_dir.clone());
    local_state.refresh_catalog();
    assert!(!local_state.programs[0].enabled);
    assert!(local_state.programs[0].hook_enabled);

    local_state.programs[0].enabled = true;
    local_state.programs[0].hook_enabled = false;
    local_state.refresh_catalog();
    assert!(
        local_state.programs[0].enabled,
        "Unsaved enabled toggle must survive refresh_catalog"
    );
    assert!(
        !local_state.programs[0].hook_enabled,
        "Unsaved hook_enabled toggle must survive refresh_catalog"
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_phase3_tui_polish_input_guards_source_picker_available_details_and_help_scroll() {
    use crate::tui::app::{SourcePickerItem, WallpaperInputState};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    // 1. Ctrl+a and Alt+x must not insert characters into WallpaperInput
    let mut state = AppState::new_deferred(
        AppConfig {
            language: crate::config::Language::En,
            wallpaper_backend: crate::config::WallpaperBackend::Manual,
            ..Default::default()
        },
        false,
    );
    state.active_modal = Some(ActiveModal::WallpaperInput(WallpaperInputState::new(Some(
        "wall.png",
    ))));
    state.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
    state.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::ALT));
    assert_eq!(state.wallpaper_input().unwrap().input, "wall.png");
    state.active_modal = None;

    // 2. SourcePicker selects ManualWallpaperOrHex & marks it (active) under Manual backend + wallpaper
    state.wallpaper_path = Some("/tmp/wall.png".to_string());
    state.open_source_picker();
    let picker = match state.active_modal.as_ref() {
        Some(ActiveModal::SourcePicker(sp)) => sp,
        other => panic!("Expected SourcePicker, got {other:?}"),
    };
    assert!(matches!(
        picker.items.get(picker.selected_idx),
        Some(SourcePickerItem::ManualWallpaperOrHex)
    ));
    assert!(picker.items.iter().any(|item| matches!(
        item,
        SourcePickerItem::Preset {
            resolved: Some(_),
            ..
        }
    )));

    let mut term = Terminal::new(TestBackend::new(100, 24)).unwrap();
    term.draw(|f| views::render_active_modal(f, f.area(), &state))
        .unwrap();
    let picker_text: String = term
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect();
    let t = get_translations(crate::config::Language::En);
    assert!(picker_text.contains(t.tui.modal_source_active_tag));
    assert_eq!(
        picker_text.matches(t.tui.modal_source_active_tag).count(),
        1
    );
    state.active_modal = None;

    // 3. 3. Apps Details omits Output: [official] for Available apps
    state.programs = vec![ProgramItem {
        id: "waybar".to_string(),
        name: "Waybar".to_string(),
        output_path: "[official]".to_string(),
        extra_targets: Vec::new(),
        enabled: false,
        reload_cmd: None,
        reload_desc: None,
        hook_enabled: false,
        rule: None,
        catalog_status: Some(crate::registry::CatalogStatus::Available {
            repo: "official".to_string(),
            compatible: true,
        }),
    }];
    term.draw(|f| views::render_apps(f, f.area(), &state))
        .unwrap();
    let apps_text: String = term
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(!apps_text.contains("Output: [official]"));

    // 4. Help modal scrolls and shows Tab / m on Step::Theme
    state.current_step = Step::Theme;
    state.open_help_modal();
    assert_eq!(state.help_scroll, 0);
    state.handle_key(KeyEvent::from(KeyCode::Down));
    assert_eq!(state.help_scroll, 1);
    state.handle_key(KeyEvent::from(KeyCode::Up));
    assert_eq!(state.help_scroll, 0);

    term.draw(|f| views::render_active_modal(f, f.area(), &state))
        .unwrap();
    let help_text: String = term
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(help_text.contains("Tab / m"));
    assert!(help_text.contains(t.tui.help_theme_quick_monitor));
}

#[test]
fn test_settings_modal_cycles_holiday_mode_updates_active_holiday_and_persists() {
    use crate::config::Language;
    use crate::core::{HolidayId, HolidayMode};
    use crossterm::event::{KeyCode, KeyEvent};

    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_tui_holiday_settings_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let cfg_path = temp_dir.join("config.toml");

    let mut state = AppState::new(AppConfig {
        language: Language::En,
        holiday_mode: HolidayMode::Auto,
        ..Default::default()
    });
    state.custom_config_path = Some(cfg_path.clone());
    state.active_holiday = None;

    state.open_settings();
    state.handle_key(KeyEvent::from(KeyCode::Down));
    state.handle_key(KeyEvent::from(KeyCode::Down));
    state.handle_key(KeyEvent::from(KeyCode::Down));

    // Render settings modal before cycling
    let mut term = Terminal::new(TestBackend::new(80, 24)).unwrap();
    term.draw(|f| views::render_active_modal(f, f.area(), &state))
        .unwrap();
    let rendered: String = term
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(rendered.contains("Holiday Effects"));

    // Forward: Auto -> Forced(NewYear)
    let env_unset = std::env::var_os("TERMONET_HOLIDAY").is_none();
    state.handle_key(KeyEvent::from(KeyCode::Enter));
    assert_eq!(
        state.config.holiday_mode,
        HolidayMode::Forced(HolidayId::NewYear)
    );
    if env_unset {
        assert_eq!(state.active_holiday, Some(HolidayId::NewYear));
        assert!(state.is_atmosphere_active());
    }
    assert_eq!(
        AppConfig::load_from_path(&cfg_path).unwrap().holiday_mode,
        HolidayMode::Forced(HolidayId::NewYear)
    );

    // Forward: Forced(NewYear) -> Off
    state.handle_key(KeyEvent::from(KeyCode::Right));
    assert_eq!(state.config.holiday_mode, HolidayMode::Off);
    if env_unset {
        assert_eq!(state.active_holiday, None);
        assert!(!state.is_atmosphere_active());
    }
    assert_eq!(
        AppConfig::load_from_path(&cfg_path).unwrap().holiday_mode,
        HolidayMode::Off
    );

    // Reverse: Off -> Forced(NewYear) -> Auto
    state.handle_key(KeyEvent::from(KeyCode::Left));
    assert_eq!(
        state.config.holiday_mode,
        HolidayMode::Forced(HolidayId::NewYear)
    );
    if env_unset {
        assert_eq!(state.active_holiday, Some(HolidayId::NewYear));
    }
    state.handle_key(KeyEvent::from(KeyCode::Left));
    assert_eq!(state.config.holiday_mode, HolidayMode::Auto);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_source_picker_seasonal_grouping_badge_rollback_and_local_override() {
    use crate::config::Language;
    use crate::core::HolidayId;
    use crate::tui::app::SourcePickerItem;
    use crossterm::event::{KeyCode, KeyEvent};

    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_tui_seasonal_picker_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    let presets_dir = temp_dir.join("presets");
    std::fs::create_dir_all(&presets_dir).unwrap();

    let mut state = AppState::new(AppConfig {
        language: Language::Ru,
        ..Default::default()
    });
    state.custom_config_path = Some(temp_dir.join("config.toml"));
    state.custom_presets_dir = Some(presets_dir.clone());
    state.palette = Some(GeneratedPalette::from_seed_color_with_options(
        material_colors::color::Rgb::new(0x42, 0x85, 0xf4),
        crate::core::PaletteOptions::default(),
    ));
    state.active_holiday = Some(HolidayId::NewYear);

    // 1. Seasonal grouping places New Year presets first alphabetically
    state.open_source_picker();
    let preset_ids: Vec<String> = match state.active_modal {
        Some(ActiveModal::SourcePicker(ref sp)) => sp
            .items
            .iter()
            .filter_map(|item| match item {
                SourcePickerItem::Preset { info, .. } => Some(info.id.clone()),
                _ => None,
            })
            .collect(),
        other => panic!("expected SourcePicker, got {other:?}"),
    };
    assert_eq!(preset_ids.len(), 13);
    assert_eq!(
        &preset_ids[0..3],
        &["midnight-spark", "spruce-gold", "winter-frost"]
    );

    // Render at 80x24 and narrow 40x12 without panics or border corruption
    for (w, h) in [(80u16, 24u16), (40, 12)] {
        let mut term = Terminal::new(TestBackend::new(w, h)).unwrap();
        term.draw(|f| views::render_active_modal(f, f.area(), &state))
            .unwrap();
        let text: String = term
            .backend()
            .buffer()
            .content
            .iter()
            .map(|c| c.symbol())
            .collect();
        if w >= 80 {
            assert!(text.contains("Праздничные: Новый год"));
            assert!(text.contains("[*]"));
        }
    }

    // Move to first seasonal preset (triggers live preview), then Esc rollback
    let orig_palette = state.palette.clone();
    while !matches!(
        state.active_modal.as_ref().and_then(|m| match m {
            ActiveModal::SourcePicker(sp) => sp.items.get(sp.selected_idx),
            _ => None,
        }),
        Some(SourcePickerItem::Preset { .. })
    ) {
        state.handle_key(KeyEvent::from(KeyCode::Down));
    }
    assert_eq!(state.active_preset.as_deref(), Some("midnight-spark"));
    state.handle_key(KeyEvent::from(KeyCode::Esc));
    assert!(state.active_modal.is_none());
    assert_eq!(state.active_preset, None);
    assert_eq!(state.palette, orig_palette);
    assert!(!temp_dir.join("config.toml").exists());

    // 2. Local override shadows built-in winter-frost -> moves out of seasonal section with no duplicate
    std::fs::write(
        presets_dir.join("winter-frost.toml"),
        "version = 1\nname = \"Custom Frost\"\nseed = \"#5588cc\"\n",
    )
    .unwrap();
    state.open_source_picker();
    let shadowed_ids: Vec<String> = match state.active_modal {
        Some(ActiveModal::SourcePicker(ref sp)) => sp
            .items
            .iter()
            .filter_map(|item| match item {
                SourcePickerItem::Preset { info, .. } => Some(info.id.clone()),
                _ => None,
            })
            .collect(),
        _ => unreachable!(),
    };
    assert_eq!(shadowed_ids.len(), 13);
    assert_eq!(&shadowed_ids[0..2], &["midnight-spark", "spruce-gold"]);
    assert!(shadowed_ids[2..].contains(&"winter-frost".to_string()));
    state.handle_key(KeyEvent::from(KeyCode::Esc));

    // 3. When active_holiday is None, all 13 presets are strictly alphabetical in one section
    state.active_holiday = None;
    state.open_source_picker();
    let plain_ids: Vec<String> = match state.active_modal {
        Some(ActiveModal::SourcePicker(ref sp)) => sp
            .items
            .iter()
            .filter_map(|item| match item {
                SourcePickerItem::Preset { info, .. } => Some(info.id.clone()),
                _ => None,
            })
            .collect(),
        _ => unreachable!(),
    };
    let mut expected_sorted = plain_ids.clone();
    expected_sorted.sort();
    assert_eq!(plain_ids, expected_sorted);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_tui_mpvpaper_backend_labels_and_wayland_list() {
    let wayland = DisplayServer::Wayland.supported_backends();
    assert_eq!(
        wayland.contains(&WallpaperBackend::Mpvpaper),
        cfg!(feature = "wayland")
    );

    let mut config = AppConfig {
        display_server: DisplayServer::Wayland,
        wallpaper_backend: WallpaperBackend::Mpvpaper,
        ..Default::default()
    };
    let mut state = AppState::new_wizard(config.clone());

    let backend = TestBackend::new(100, 30);
    let mut terminal = Terminal::new(backend).expect("failed to create test terminal");

    for step in [WizardStep::Environment, WizardStep::Finish] {
        if let Some(ref mut w) = state.wizard_state {
            w.step = step;
        }
        terminal
            .draw(|f| views::render_wizard(f, f.area(), &state))
            .expect("render wizard step");
        let rendered: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        let expected = cfg!(feature = "wayland") || step != WizardStep::Environment;
        assert_eq!(
            rendered.contains("mpvpaper"),
            expected,
            "Unexpected 'mpvpaper' visibility on wizard step {step:?}"
        );
    }
    config.wallpaper_backend = WallpaperBackend::Auto;
    let _ = config;
}

#[test]
fn test_tui_expressive_vs_classic_surface_rendering() {
    use crate::config::{Language, TuiStyle};
    use ratatui::style::Color;

    let seed = material_colors::color::Rgb::new(0x38, 0x5e, 0x72);
    let palette = GeneratedPalette::from_seed_color_with_options(
        seed,
        crate::core::PaletteOptions::default(),
    );
    let expected_canvas_bg = Color::from(palette.dark.background);

    for (width, height) in [(200u16, 50u16), (100u16, 30u16), (80u16, 24u16)] {
        for style in [TuiStyle::Expressive, TuiStyle::Classic] {
            for step in [Step::Theme, Step::Preview, Step::Apps, Step::Apply] {
                let mut state = AppState::new(AppConfig {
                    language: Language::Ru,
                    tui_style: style,
                    ..Default::default()
                });
                state.palette = Some(palette.clone());
                state.current_step = step;

                let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
                terminal
                    .draw(|f| crate::tui::render_main_frame(f, &state))
                    .unwrap();
                let buf = terminal.backend().buffer();

                let top_left_bg = buf[(0, 0)].bg;
                match style {
                    TuiStyle::Expressive => {
                        assert_eq!(
                            top_left_bg, expected_canvas_bg,
                            "Expressive canvas must fill background on {width}x{height} {step:?}"
                        );
                        let has_dot = buf.content.iter().any(|c| c.symbol() == "●");
                        assert!(
                            has_dot,
                            "Expressive active indicators must render round dot markers on {width}x{height}"
                        );
                    }
                    TuiStyle::Classic => {
                        assert_eq!(
                            top_left_bg,
                            Color::Reset,
                            "Classic mode must preserve transparent background on {width}x{height} {step:?}"
                        );
                    }
                }
            }
        }
    }

    // Verify modal background respects Classic transparency vs Expressive canvas
    for (style, expected_bg) in [
        (TuiStyle::Classic, Color::Reset),
        (TuiStyle::Expressive, expected_canvas_bg),
    ] {
        let mut state = AppState::new(AppConfig {
            language: Language::Ru,
            tui_style: style,
            ..Default::default()
        });
        state.palette = Some(palette.clone());
        state.open_settings();

        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal
            .draw(|f| crate::tui::render_main_frame(f, &state))
            .unwrap();
        let buf = terminal.backend().buffer();
        // Center of the screen is inside the Settings modal; top-left border cell is outside overlap.
        let modal_corner = buf
            .content
            .iter()
            .find(|c| c.symbol() == "╭")
            .expect("Settings modal rounded corner must exist");
        assert_eq!(
            modal_corner.bg, expected_bg,
            "Modal border background mismatch for {style:?}"
        );
    }
}

#[test]
fn test_wizard_appearance_selects_tui_style() {
    use crate::config::{Language, TuiStyle};
    use crossterm::event::{KeyCode, KeyEvent};

    let mut state = AppState::new_wizard(AppConfig {
        language: Language::En,
        tui_style: TuiStyle::Expressive,
        ..Default::default()
    });
    if let Some(ref mut w) = state.wizard_state {
        w.step = WizardStep::Appearance;
        w.selected_idx = 6; // Classic
    }
    state.handle_key(KeyEvent::from(KeyCode::Enter));
    assert_eq!(state.config.tui_style, TuiStyle::Classic);
    assert_eq!(
        state.wizard_state.as_ref().unwrap().config.tui_style,
        TuiStyle::Classic
    );

    let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
    term.draw(|f| views::render_wizard(f, f.area(), &state))
        .unwrap();
    let text: String = term
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(text.contains("TUI Surface Style"));
    assert!(text.contains("Classic Console"));

    if let Some(ref mut w) = state.wizard_state {
        w.selected_idx = 5; // Expressive
    }
    state.handle_key(KeyEvent::from(KeyCode::Enter));
    assert_eq!(state.config.tui_style, TuiStyle::Expressive);
}

#[test]
fn test_expressive_modals_and_wizard_use_consistent_markers() {
    use crate::config::{Language, TuiStyle};
    use crate::tui::app::{ActiveModal, SourcePickerItem, SourcePickerState, VariantPickerState};
    use ratatui::style::Color;

    let seed = material_colors::color::Rgb::new(0x38, 0x5e, 0x72);
    let palette = GeneratedPalette::from_seed_color_with_options(
        seed,
        crate::core::PaletteOptions::default(),
    );
    let surface_variant_bg = Color::from(palette.dark.surface_variant);

    let buffer_text = |term: &Terminal<TestBackend>| -> String {
        term.backend()
            .buffer()
            .content
            .iter()
            .map(|c| c.symbol())
            .collect()
    };

    // 1. SourcePicker: Expressive has ●, no ➔, and no surface_variant row fill; Classic keeps ➔.
    for style in [TuiStyle::Expressive, TuiStyle::Classic] {
        let mut state = AppState::new(AppConfig {
            language: Language::Ru,
            tui_style: style,
            ..Default::default()
        });
        state.palette = Some(palette.clone());
        let snapshot = state.capture_preview_snapshot();
        state.active_modal = Some(ActiveModal::SourcePicker(SourcePickerState {
            items: vec![SourcePickerItem::ManualWallpaperOrHex],
            selected_idx: 0,
            warnings: Vec::new(),
            snapshot,
        }));

        let mut term = Terminal::new(TestBackend::new(90, 26)).unwrap();
        term.draw(|f| crate::tui::render_main_frame(f, &state))
            .unwrap();
        let text = buffer_text(&term);
        match style {
            TuiStyle::Expressive => {
                assert!(
                    text.contains('●'),
                    "SourcePicker Expressive must render ● marker"
                );
                assert!(
                    !text.contains('➔'),
                    "SourcePicker Expressive must not render Classic ➔ cursor"
                );
                assert!(
                    text.contains(" · "),
                    "SourcePicker Expressive footer must use · separators"
                );
                assert!(
                    !text.contains("[Esc]"),
                    "SourcePicker Expressive footer must not render [Esc] brackets"
                );
                let has_hover_bg = term
                    .backend()
                    .buffer()
                    .content
                    .iter()
                    .any(|c| c.bg == surface_variant_bg);
                assert!(
                    !has_hover_bg,
                    "SourcePicker Expressive must not fill row with surface_variant rectangle"
                );
            }
            TuiStyle::Classic => {
                assert!(
                    text.contains('➔'),
                    "SourcePicker Classic must keep ➔ cursor"
                );
            }
        }
    }

    // 2. VariantPicker: Expressive uses ● and (●), no ➔; Classic keeps ➔ and [●].
    for style in [TuiStyle::Expressive, TuiStyle::Classic] {
        let mut state = AppState::new(AppConfig {
            language: Language::Ru,
            tui_style: style,
            ..Default::default()
        });
        state.palette = Some(palette.clone());
        let snapshot = state.capture_preview_snapshot();
        state.active_modal = Some(ActiveModal::VariantPicker(VariantPickerState {
            selected_idx: 0,
            snapshot,
        }));

        let mut term = Terminal::new(TestBackend::new(90, 26)).unwrap();
        term.draw(|f| crate::tui::render_main_frame(f, &state))
            .unwrap();
        let text = buffer_text(&term);
        match style {
            TuiStyle::Expressive => {
                assert!(text.contains('●'), "VariantPicker Expressive must render ●");
                assert!(
                    text.contains("(●)"),
                    "VariantPicker Expressive must render rounded (●) radio"
                );
                assert!(
                    !text.contains('➔'),
                    "VariantPicker Expressive must not render Classic ➔ cursor"
                );
            }
            TuiStyle::Classic => {
                assert!(
                    text.contains('➔'),
                    "VariantPicker Classic must keep ➔ cursor"
                );
                assert!(
                    text.contains("[●]"),
                    "VariantPicker Classic must keep [●] radio"
                );
            }
        }
    }

    // 3. SettingsModal row 8 (wizard launcher): Expressive uses ● and no ➔.
    let mut settings_state = AppState::new(AppConfig {
        language: Language::Ru,
        tui_style: TuiStyle::Expressive,
        ..Default::default()
    });
    settings_state.palette = Some(palette.clone());
    settings_state.open_settings();
    if let Some(ActiveModal::Settings(ref mut s)) = settings_state.active_modal {
        s.selected_idx = 8;
    }
    let mut term = Terminal::new(TestBackend::new(90, 26)).unwrap();
    term.draw(|f| crate::tui::render_main_frame(f, &settings_state))
        .unwrap();
    let settings_text = buffer_text(&term);
    assert!(
        settings_text.contains('●'),
        "SettingsModal row 8 Expressive must render ●"
    );
    assert!(
        !settings_text.contains('➔'),
        "SettingsModal row 8 Expressive must not render ➔"
    );
    assert!(
        settings_text.contains(" · "),
        "SettingsModal Expressive footer must use · separators"
    );
    assert!(
        !settings_text.contains("[Esc]"),
        "SettingsModal Expressive footer must not render [Esc] brackets"
    );

    // 4. Wizard steps in Expressive: consistent ● title/canvas and no ➔ anywhere.
    for step in [
        WizardStep::Appearance,
        WizardStep::Environment,
        WizardStep::Programs,
        WizardStep::Finish,
    ] {
        let mut state = AppState::new_wizard(AppConfig {
            language: Language::Ru,
            tui_style: TuiStyle::Expressive,
            ..Default::default()
        });
        state.palette = Some(palette.clone());
        if let Some(ref mut w) = state.wizard_state {
            w.step = step;
            w.selected_idx = 0;
        }
        let mut term = Terminal::new(TestBackend::new(100, 30)).unwrap();
        term.draw(|f| views::render_wizard(f, f.area(), &state))
            .unwrap();
        let wiz_text = buffer_text(&term);
        assert!(
            wiz_text.contains('●'),
            "Wizard {step:?} Expressive must render ● markers/title"
        );
        assert!(
            !wiz_text.contains('➔'),
            "Wizard {step:?} Expressive must not render Classic ➔ cursor or separator"
        );
    }

    // 5. Apps view: Expressive uses ━● / ○━ switches (no [x]); Classic keeps [x] / [ ].
    for style in [TuiStyle::Expressive, TuiStyle::Classic] {
        let mut state = AppState::new(AppConfig {
            language: Language::Ru,
            tui_style: style,
            ..Default::default()
        });
        state.palette = Some(palette.clone());
        state.programs = vec![
            crate::tui::app::ProgramItem {
                id: "kitty".to_string(),
                name: "Kitty".to_string(),
                enabled: true,
                output_path: "~/.config/kitty/theme.conf".to_string(),
                extra_targets: Vec::new(),
                reload_cmd: None,
                reload_desc: None,
                hook_enabled: false,
                rule: None,
                catalog_status: None,
            },
            crate::tui::app::ProgramItem {
                id: "mako".to_string(),
                name: "Mako".to_string(),
                enabled: false,
                output_path: "~/.config/mako/config".to_string(),
                extra_targets: Vec::new(),
                reload_cmd: None,
                reload_desc: None,
                hook_enabled: false,
                rule: None,
                catalog_status: None,
            },
        ];
        let mut term = Terminal::new(TestBackend::new(100, 20)).unwrap();
        term.draw(|f| views::render_apps(f, f.area(), &state))
            .unwrap();
        let apps_text = buffer_text(&term);
        let buf = term.backend().buffer();
        let list_text: String = (0..20)
            .flat_map(|y| (0..44).map(move |x| buf[(x, y)].symbol()))
            .collect();
        match style {
            TuiStyle::Expressive => {
                assert!(
                    apps_text.contains("━●"),
                    "Apps Expressive must render enabled switch ━●"
                );
                assert!(
                    apps_text.contains("○━"),
                    "Apps Expressive must render disabled switch ○━"
                );
                assert!(
                    !list_text.contains("[x]"),
                    "Apps Expressive list must not render Classic [x] checkbox"
                );
            }
            TuiStyle::Classic => {
                assert!(
                    list_text.contains("[x]"),
                    "Apps Classic list must keep [x] checkbox"
                );
                assert!(
                    list_text.contains("[ ]"),
                    "Apps Classic list must keep [ ] checkbox"
                );
            }
        }
    }
}

#[test]
fn test_wizard_appearance_scrolls_last_option_into_view() {
    use crate::config::{Language, TuiStyle};

    for (lang, expected_label) in [
        (Language::Ru, "Классический"),
        (Language::En, "Classic Console"),
    ] {
        let mut state = AppState::new_wizard(AppConfig {
            language: lang,
            tui_style: TuiStyle::Expressive,
            ..Default::default()
        });
        if let Some(ref mut w) = state.wizard_state {
            w.step = WizardStep::Appearance;
            w.selected_idx = 6; // Classic style option (last row)
        }
        let mut term = Terminal::new(TestBackend::new(100, 16)).unwrap();
        term.draw(|f| views::render_wizard(f, f.area(), &state))
            .unwrap();
        let text: String = term
            .backend()
            .buffer()
            .content
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(
            text.contains(expected_label),
            "Appearance step on 100x16 must scroll last option '{expected_label}' into view"
        );
    }
}

#[test]
fn test_cycle_contrast_step_advances_to_next_quarter_without_skipping() {
    let mut state = AppState::new(AppConfig {
        contrast_level: 0.13,
        ..Default::default()
    });
    let temp_cfg = std::env::temp_dir().join(format!(
        "termonet_test_contrast_cycle_{}.toml",
        std::process::id()
    ));
    state.custom_config_path = Some(temp_cfg.clone());
    state.palette = Some(GeneratedPalette::from_seed_color_with_options(
        material_colors::color::Rgb::new(0x42, 0x85, 0xf4),
        crate::core::PaletteOptions::default(),
    ));

    state.cycle_contrast_step();
    assert!(
        (state.config.contrast_level - 0.25).abs() < 1e-6,
        "Expected 0.13 -> 0.25, got {}",
        state.config.contrast_level
    );

    state.config.contrast_level = 1.0;
    state.cycle_contrast_step();
    assert!(
        (state.config.contrast_level - (-1.0)).abs() < 1e-6,
        "Expected 1.00 -> -1.00 wrap, got {}",
        state.config.contrast_level
    );

    let _ = std::fs::remove_file(&temp_cfg);
}

#[test]
fn test_modal_hint_line_formatting_and_edge_cases() {
    use crate::config::TuiStyle;
    use ratatui::style::Style;

    let expressive_state = AppState::new(AppConfig {
        tui_style: TuiStyle::Expressive,
        ..Default::default()
    });
    let classic_state = AppState::new(AppConfig {
        tui_style: TuiStyle::Classic,
        ..Default::default()
    });
    let exp_tokens = views::common::UiTokens::from_state(&expressive_state);
    let cls_tokens = views::common::UiTokens::from_state(&classic_state);
    let classic_style = Style::default().fg(Color::Cyan);

    // EN & Cyrillic multi-pair Expressive formatting
    let en_line = views::common::modal_hint_line(
        "[↑/↓] Preview  [Enter] Save  [Esc] Cancel",
        &exp_tokens,
        Color::Blue,
        Color::Gray,
        Color::DarkGray,
        classic_style,
    );
    let en_text: String = en_line.spans.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(en_text, "↑/↓ Preview · Enter Save · Esc Cancel");

    let ru_line = views::common::modal_hint_line(
        "[Enter] Применить  [Esc] Отмена",
        &exp_tokens,
        Color::Blue,
        Color::Gray,
        Color::DarkGray,
        classic_style,
    );
    let ru_text: String = ru_line.spans.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(ru_text, "Enter Применить · Esc Отмена");

    // Classic passthrough keeps brackets verbatim
    let cls_line = views::common::modal_hint_line(
        "[Enter] Save  [Esc] Cancel",
        &cls_tokens,
        Color::Blue,
        Color::Gray,
        Color::DarkGray,
        classic_style,
    );
    let cls_text: String = cls_line.spans.iter().map(|s| s.content.as_ref()).collect();
    assert_eq!(cls_text, "[Enter] Save  [Esc] Cancel");

    // Unclosed bracket, plain text without brackets, and empty string fall back cleanly
    for edge in ["[Unclosed hint", "Plain hint text", ""] {
        let line = views::common::modal_hint_line(
            edge,
            &exp_tokens,
            Color::Blue,
            Color::Gray,
            Color::DarkGray,
            classic_style,
        );
        let text: String = line.spans.iter().map(|s| s.content.as_ref()).collect();
        assert_eq!(text, edge);
    }
}
