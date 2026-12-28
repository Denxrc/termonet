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

    assert!(state.wallpaper_input().is_none());
    let expected = crate::core::RgbColor::new(0x38, 0x5e, 0x72);
    assert_eq!(state.custom_seed_color, Some(expected));
    assert_eq!(state.palette.as_ref().map(|p| p.seed_color), Some(expected));

    #[cfg(not(feature = "images"))]
    {
        state.open_wallpaper_input();
        if let Some(ActiveModal::WallpaperInput(ref mut inp)) = state.active_modal {
            inp.input.clear();
            inp.cursor_pos = 0;
        }
        for ch in "/tmp/termonet-nonexistent.png".chars() {
            state.handle_key(KeyEvent::from(KeyCode::Char(ch)));
        }
        state.handle_key(KeyEvent::from(KeyCode::Enter));

        let err = state
            .wallpaper_input()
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
        Some(t.wizard.saved_success)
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

#[cfg(feature = "images")]
#[test]
fn test_cycle_monitor_wallpaper_caches_palette_and_invalidates_on_file_change() {
    let dir = std::env::temp_dir().join(format!("termonet_tui_mon_cache_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let p1 = dir.join("mon1.png");
    let p2 = dir.join("mon2.png");
    let png_bytes = [
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x08, 0xd7, 0x63, 0xf8,
        0xcf, 0xc0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xdd, 0x8d, 0xb0, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ];
    std::fs::write(&p1, png_bytes).unwrap();
    std::fs::write(&p2, png_bytes).unwrap();

    let mut state = AppState::new_deferred(AppConfig::default(), false);
    state.active_monitors = vec![("DP-1".into(), p1.clone()), ("HDMI-1".into(), p2.clone())];
    state.current_monitor_idx = 0;

    // Seed cache for p2 with a distinctive palette for its current fingerprint
    let sentinel_seed = crate::core::RgbColor::new(0x12, 0x34, 0x56);
    let sentinel_pal = GeneratedPalette::from_seed_color_with_options(
        sentinel_seed.into(),
        crate::core::PaletteOptions::default(),
    );
    let p2_hash = crate::config::AppStateCache::compute_hash(&p2).unwrap();
    state
        .monitor_palettes
        .insert(p2.clone(), (p2_hash, sentinel_pal, vec![sentinel_seed]));

    // Cycling to HDMI-1 must hit the in-memory cache
    state.cycle_monitor_wallpaper();
    assert_eq!(
        state.palette.as_ref().map(|p| p.seed_color),
        Some(sentinel_seed)
    );

    // Corrupting p2 changes its fingerprint, so cycling away and back must invalidate cache
    std::fs::write(&p2, b"corrupted-not-a-png").unwrap();
    state.cycle_monitor_wallpaper(); // back to DP-1
    state.cycle_monitor_wallpaper(); // to HDMI-1 with stale cache
    assert!(
        state.status_is_error,
        "modified wallpaper file must invalidate monitor cache and re-decode"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_cycle_monitor_wallpaper_noop_when_active_preset_is_some() {
    let mut state = AppState::new_deferred(AppConfig::default(), false);
    state.active_monitors = vec![
        ("DP-1".into(), std::path::PathBuf::from("/tmp/dp1.png")),
        ("HDMI-1".into(), std::path::PathBuf::from("/tmp/hdmi1.png")),
    ];
    state.current_monitor_idx = 0;
    state.config.primary_monitor = Some("DP-1".into());
    state.active_preset = Some("catppuccin".into());
    let initial_seed = crate::core::RgbColor::new(0x1e, 0x1e, 0x2e);
    state.palette = Some(GeneratedPalette::from_seed_color_with_options(
        initial_seed.into(),
        crate::core::PaletteOptions::default(),
    ));

    state.cycle_monitor_wallpaper_dir(true);
    state.cycle_monitor_wallpaper_dir(false);

    assert_eq!(state.current_monitor_idx, 0);
    assert_eq!(state.config.primary_monitor.as_deref(), Some("DP-1"));
    assert_eq!(state.active_preset.as_deref(), Some("catppuccin"));
    assert_eq!(
        state.palette.as_ref().map(|p| p.seed_color),
        Some(initial_seed)
    );
}

#[cfg(feature = "images")]
#[test]
fn test_cycle_monitor_wallpaper_recomputes_cached_palette_with_updated_options() {
    use crate::core::{PaletteOptions, SchemeVariant};

    let dir = std::env::temp_dir().join(format!(
        "termonet_tui_mon_cache_opts_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let p1 = dir.join("mon1.png");
    let p2 = dir.join("mon2.png");
    // Write non-PNG bytes to p2 so any accidental disk re-decode would fail with an error.
    std::fs::write(&p1, b"placeholder-1").unwrap();
    std::fs::write(&p2, b"not-a-png-must-use-cache").unwrap();

    let mut state = AppState::new_deferred(AppConfig::default(), false);
    state.active_monitors = vec![("DP-1".into(), p1), ("HDMI-1".into(), p2.clone())];
    state.current_monitor_idx = 0;

    let sentinel_seed = crate::core::RgbColor::new(0x38, 0x5e, 0x72);
    let second_seed = crate::core::RgbColor::new(0x88, 0x44, 0x22);
    let stale_options = PaletteOptions {
        variant: SchemeVariant::Content,
        contrast_level: 0.0,
    };
    let stale_pal =
        GeneratedPalette::from_seed_color_with_options(sentinel_seed.into(), stale_options);
    let p2_hash = crate::config::AppStateCache::compute_hash(&p2).unwrap();
    state.monitor_palettes.insert(
        p2,
        (p2_hash, stale_pal.clone(), vec![sentinel_seed, second_seed]),
    );

    // Update variant and contrast before switching to the cached monitor.
    let updated_options = PaletteOptions {
        variant: SchemeVariant::Vibrant,
        contrast_level: 0.75,
    };
    state.config.scheme_variant = updated_options.variant;
    state.config.contrast_level = updated_options.contrast_level;

    state.cycle_monitor_wallpaper_dir(true);

    assert!(
        !state.status_is_error,
        "cached monitor switch must recompute from cached seed without re-decoding the file"
    );
    assert_eq!(state.seed_candidates, vec![sentinel_seed, second_seed]);

    let expected =
        GeneratedPalette::from_seed_color_with_options(sentinel_seed.into(), updated_options);
    let actual = state.palette.as_ref().expect("palette should be set");
    assert_eq!(actual.seed_color, sentinel_seed);
    assert_eq!(actual.dark.primary, expected.dark.primary);
    assert_eq!(actual.dark.on_surface, expected.dark.on_surface);
    assert_eq!(actual.light.primary, expected.light.primary);
    assert_ne!(
        (actual.dark.primary, actual.dark.on_surface),
        (stale_pal.dark.primary, stale_pal.dark.on_surface),
        "regenerated palette must reflect updated variant and contrast"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "registry")]
#[test]
fn test_scheduled_startup_auto_update_runs_in_background_worker() {
    use crate::registry::{RegistryPaths, RegistryService, RegistryTransport};

    struct NoopTransport;
    impl RegistryTransport for NoopTransport {
        fn fetch_text(&self, _url: &str, _max_bytes: usize) -> Result<String> {
            Ok(String::new())
        }
    }

    let dir = std::env::temp_dir().join(format!("termonet_tui_bg_startup_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let paths = RegistryPaths {
        repos_dir: dir.join("repos"),
        rules_dir: dir.join("rules"),
        templates_dir: dir.join("templates"),
        cache_dir: dir.join("cache"),
        installed_file: dir.join("installed.toml"),
        state_file: dir.join("state.toml"),
    };
    let svc = RegistryService::with_paths_and_transport(paths, NoopTransport, "1.7.3".into());

    let mut state = AppState::new_deferred(AppConfig::default(), false);
    state.set_registry(std::sync::Arc::new(svc));
    state.async_registry = true;
    state.schedule_startup_auto_update(1_700_000_000);
    state.trigger_scheduled_startup_auto_update();

    assert!(state.pending_startup_auto_update.is_none());
    assert!(state.has_active_background_task());
    // Must not flash "Loading..." on silent startup check
    assert!(state.status_message.is_none());

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let mut completed = false;
    while std::time::Instant::now() < deadline {
        if state.poll_background_tasks() {
            completed = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(completed, "background startup auto-update should complete");
    assert!(!state.has_active_background_task());

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(feature = "registry")]
#[test]
fn test_startup_auto_update_refreshes_catalog_even_when_no_packages_updated() {
    use crate::registry::{
        AutoUpdateOutcome, CatalogEntry, CatalogStatus, RegistryPaths, RegistryService,
        RegistryTransport, UpdateReport,
    };
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct CountingRegistry {
        inner: RegistryService<NoopTransport>,
        catalog_calls: AtomicUsize,
    }
    struct NoopTransport;
    impl RegistryTransport for NoopTransport {
        fn fetch_text(&self, _url: &str, _max_bytes: usize) -> Result<String> {
            Ok(String::new())
        }
    }
    impl crate::registry::RegistryOps for CountingRegistry {
        fn sync_indexes(&self) -> Result<Vec<String>> {
            self.inner.sync_indexes()
        }
        fn sync_indexes_if_empty(&self) -> Result<Vec<String>> {
            self.inner.sync_indexes_if_empty()
        }
        fn catalog(&self) -> Result<(Vec<CatalogEntry>, Vec<String>)> {
            let (entries, _, warnings) = self.catalog_with_rules()?;
            Ok((entries, warnings))
        }
        fn catalog_with_rules(&self) -> Result<crate::registry::CatalogWithRules> {
            self.catalog_calls.fetch_add(1, Ordering::SeqCst);
            Ok((
                vec![CatalogEntry {
                    id: "foot".into(),
                    name: "Foot".into(),
                    category: "terminal".into(),
                    description: String::new(),
                    description_ru: String::new(),
                    status: CatalogStatus::Available {
                        repo: "official".into(),
                        compatible: true,
                    },
                    output_path: None,
                    target_config: None,
                    reload_cmd: None,
                    min_termonet_version: Some("1.6.0".into()),
                }],
                std::collections::HashMap::new(),
                Vec::new(),
            ))
        }
        fn prepare_install(
            &self,
            specs: &[String],
            force: bool,
        ) -> Result<Vec<crate::registry::PreparedInstall>> {
            self.inner.prepare_install(specs, force)
        }
        fn commit_install(
            &self,
            prepared: &[crate::registry::PreparedInstall],
            force: bool,
            create_backups: bool,
        ) -> Result<Vec<String>> {
            self.inner.commit_install(prepared, force, create_backups)
        }
        fn update_installed(&self, force: bool, create_backups: bool) -> Result<UpdateReport> {
            self.inner.update_installed(force, create_backups)
        }
        fn update_specific_ids(
            &self,
            ids: &[String],
            force: bool,
            create_backups: bool,
        ) -> Result<UpdateReport> {
            self.inner.update_specific_ids(ids, force, create_backups)
        }
        fn remove_program(&self, id: &str) -> Result<()> {
            self.inner.remove_program(id)
        }
        fn maybe_auto_update(
            &self,
            _config: &AppConfig,
            _now_epoch_secs: u64,
        ) -> AutoUpdateOutcome {
            AutoUpdateOutcome::Completed(UpdateReport {
                skipped_modified: vec!["kitty".into()],
                ..Default::default()
            })
        }
    }

    let dir = std::env::temp_dir().join(format!(
        "termonet_tui_startup_refresh_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let paths = RegistryPaths {
        repos_dir: dir.join("repos"),
        rules_dir: dir.join("rules"),
        templates_dir: dir.join("templates"),
        cache_dir: dir.join("cache"),
        installed_file: dir.join("installed.toml"),
        state_file: dir.join("state.toml"),
    };
    let svc = std::sync::Arc::new(CountingRegistry {
        inner: RegistryService::with_paths_and_transport(paths, NoopTransport, "1.7.3".into()),
        catalog_calls: AtomicUsize::new(0),
    });

    let mut state = AppState::new_deferred(AppConfig::default(), false);
    state.set_registry(svc.clone());
    state.run_startup_auto_update(1_700_000_000);

    assert_eq!(
        svc.catalog_calls.load(Ordering::SeqCst),
        1,
        "Completed startup auto-update must refresh catalog even when updated list is empty"
    );
    assert_eq!(state.programs.len(), 1);
    assert_eq!(state.programs[0].id, "foot");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_empty_programs_views_render_empty_message_at_minimal_inner_height() {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    // Wide terminal so long localized `programs_empty` is not wrapped; height 3 -> box(3 => inner_height=1)
    let backend = TestBackend::new(220, 3);
    let mut terminal = Terminal::new(backend).unwrap();

    let state = AppState::new_deferred(AppConfig::default(), false);
    let t = get_translations(state.config.language);
    terminal
        .draw(|f| {
            crate::tui::views::render_apps(f, f.area(), &state);
        })
        .unwrap();
    let buf_text: String = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(
        buf_text.contains(t.tui.programs_empty),
        "render_apps must still show programs_empty when inner_height == 1"
    );

    // Wizard Programs step with empty catalog and height 7 -> header(3) + body(3 => inner_height=1) + footer(1)
    let backend_wiz = TestBackend::new(160, 7);
    let mut term_wiz = Terminal::new(backend_wiz).unwrap();
    let mut wiz_state = AppState::new_deferred(AppConfig::default(), true);
    if let Some(ref mut w) = wiz_state.wizard_state {
        w.step = WizardStep::Programs;
    }
    term_wiz
        .draw(|f| {
            crate::tui::views::render_wizard(f, f.area(), &wiz_state);
        })
        .unwrap();
    let wiz_text: String = term_wiz
        .backend()
        .buffer()
        .content
        .iter()
        .map(|c| c.symbol())
        .collect();
    assert!(
        wiz_text.contains(t.tui.programs_empty),
        "wizard render_step_programs must still show programs_empty when inner_height == 1"
    );
}

#[test]
fn test_transactional_apply_theme_fallback_cache_and_manual_hex_preset_clear() {
    use crate::template::ProgramRule;

    let temp_dir =
        std::env::temp_dir().join(format!("termonet_tui_tx_fixes_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let cfg_path = temp_dir.join("config.toml");
    let state_path = temp_dir.join("state.toml");
    let tpl_dir = temp_dir.join("templates");
    std::fs::create_dir_all(&tpl_dir).unwrap();

    // 1. Failing rule during apply_theme must NOT overwrite config.toml
    let initial_cfg = AppConfig {
        enabled_programs: vec!["existing".to_string()],
        preset: Some("nord".to_string()),
        ..Default::default()
    };
    initial_cfg.save_to_path(&cfg_path).unwrap();

    let broken_rule = ProgramRule::from_toml(
        "version = 1\nname = \"BrokenApp\"\ntemplate = \"missing.tmpl\"\noutput_path = \"~/.config/broken/c.conf\"\n",
    )
    .unwrap();
    let mut state = AppState::new_deferred(initial_cfg.clone(), false);
    state.custom_config_path = Some(cfg_path.clone());
    state.custom_state_path = Some(state_path.clone());
    state.custom_templates_dir = Some(tpl_dir);
    state.palette = Some(GeneratedPalette::from_seed_color_with_options(
        material_colors::color::Rgb::new(0x38, 0x5e, 0x72),
        crate::core::PaletteOptions::default(),
    ));
    state.programs = vec![crate::tui::app::ProgramItem {
        id: "broken-app".to_string(),
        name: "BrokenApp".to_string(),
        output_path: "~/.config/broken/c.conf".to_string(),
        extra_targets: Vec::new(),
        enabled: true,
        reload_cmd: None,
        reload_desc: None,
        hook_enabled: false,
        rule: Some(broken_rule),
        catalog_status: None,
    }];
    assert!(state.apply_theme().is_err());
    assert!(
        !state_path.exists(),
        "state.toml must NOT be updated when apply_theme fails"
    );

    // 2. Fallback palette apply_theme (no preset, no wallpaper, no custom_seed) updates state.toml
    state.programs.clear();
    state.apply_theme().unwrap();
    let loaded_state = crate::config::AppStateCache::load_from_path(&state_path).unwrap();
    assert_eq!(loaded_state.last_seed_color.as_deref(), Some("#385e72"));

    // 3. Entering manual HEX outside wizard clears config.preset in config.toml
    assert!(state.apply_manual_wallpaper("#225588"));
    assert!(state.config.preset.is_none());
    let saved_cfg = AppConfig::load_from_path(&cfg_path).unwrap();
    assert!(saved_cfg.preset.is_none());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(feature = "registry")]
#[test]
fn test_startup_auto_update_serializes_queued_user_registry_action() {
    use crate::registry::{AutoUpdateOutcome, CatalogEntry, UpdateReport};
    use std::sync::{Arc, Mutex, mpsc};

    struct GatedRegistry {
        events: Arc<Mutex<Vec<&'static str>>>,
        started_tx: Mutex<Option<mpsc::Sender<()>>>,
        release_rx: Mutex<Option<mpsc::Receiver<()>>>,
    }

    impl crate::registry::RegistryOps for GatedRegistry {
        fn sync_indexes(&self) -> Result<Vec<String>> {
            Ok(Vec::new())
        }
        fn sync_indexes_if_empty(&self) -> Result<Vec<String>> {
            Ok(Vec::new())
        }
        fn catalog(&self) -> Result<(Vec<CatalogEntry>, Vec<String>)> {
            Ok((Vec::new(), Vec::new()))
        }
        fn catalog_with_rules(&self) -> Result<crate::registry::CatalogWithRules> {
            Ok((Vec::new(), std::collections::HashMap::new(), Vec::new()))
        }
        fn prepare_install(
            &self,
            _specs: &[String],
            _force: bool,
        ) -> Result<Vec<crate::registry::PreparedInstall>> {
            Ok(Vec::new())
        }
        fn commit_install(
            &self,
            _prepared: &[crate::registry::PreparedInstall],
            _force: bool,
            _create_backups: bool,
        ) -> Result<Vec<String>> {
            Ok(Vec::new())
        }
        fn update_installed(&self, _force: bool, _create_backups: bool) -> Result<UpdateReport> {
            self.events.lock().unwrap().push("user_start");
            std::thread::sleep(std::time::Duration::from_millis(10));
            self.events.lock().unwrap().push("user_end");
            Ok(UpdateReport::default())
        }
        fn update_specific_ids(
            &self,
            _ids: &[String],
            _force: bool,
            _create_backups: bool,
        ) -> Result<UpdateReport> {
            Ok(UpdateReport::default())
        }
        fn remove_program(&self, _id: &str) -> Result<()> {
            Ok(())
        }
        fn maybe_auto_update(
            &self,
            _config: &AppConfig,
            _now_epoch_secs: u64,
        ) -> AutoUpdateOutcome {
            self.events.lock().unwrap().push("startup_start");
            if let Some(tx) = self.started_tx.lock().unwrap().take() {
                let _ = tx.send(());
            }
            if let Some(rx) = self.release_rx.lock().unwrap().take() {
                let _ = rx.recv();
            }
            self.events.lock().unwrap().push("startup_end");
            AutoUpdateOutcome::Completed(UpdateReport::default())
        }
    }

    let events = Arc::new(Mutex::new(Vec::new()));
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let reg = Arc::new(GatedRegistry {
        events: Arc::clone(&events),
        started_tx: Mutex::new(Some(started_tx)),
        release_rx: Mutex::new(Some(release_rx)),
    });

    let mut state = AppState::new_deferred(AppConfig::default(), false);
    state.set_registry(reg);
    state.async_registry = true;
    state.run_startup_auto_update(1_700_000_000);

    started_rx
        .recv_timeout(std::time::Duration::from_secs(2))
        .expect("startup auto-update should start");

    state.trigger_registry_update();
    assert!(state.pending_queued_registry_task.is_some());
    assert!(state.pending_registry_task.is_none());
    assert!(state.has_active_background_task());

    release_tx.send(()).unwrap();

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while state.has_active_background_task() && std::time::Instant::now() < deadline {
        state.poll_background_tasks();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }

    assert!(!state.has_active_background_task());
    assert_eq!(
        *events.lock().unwrap(),
        vec!["startup_start", "startup_end", "user_start", "user_end"]
    );
}

#[test]
fn test_apply_theme_preserves_unloaded_enabled_programs_and_deduplicates_hooks() {
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_tui_apply_guard_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    let tpl_dir = temp_dir.join("templates");
    let hook_dir = temp_dir.join("hooks");
    std::fs::create_dir_all(&tpl_dir).unwrap();
    std::fs::create_dir_all(&hook_dir).unwrap();
    std::fs::write(tpl_dir.join("shared.tmpl"), "{{ active.primary.hex }}\n").unwrap();

    let cfg_path = temp_dir.join("config.toml");
    let state_path = temp_dir.join("state.toml");
    let shared_hook = format!("mktemp {}/hit.XXXXXX", hook_dir.display());
    let rule1 = ProgramRule::from_toml(&format!(
        "version = 1\nname = \"App1\"\ntemplate = \"shared.tmpl\"\noutput_path = \"{}\"\nreload_cmd = \"{shared_hook}\"\n",
        temp_dir.join("app1.conf").display()
    ))
    .unwrap();
    let rule2 = ProgramRule::from_toml(&format!(
        "version = 1\nname = \"App2\"\ntemplate = \"shared.tmpl\"\noutput_path = \"{}\"\nreload_cmd = \"{shared_hook}\"\n",
        temp_dir.join("app2.conf").display()
    ))
    .unwrap();

    let cfg = AppConfig {
        enabled_programs: vec![
            "missing_broken_app".to_string(),
            "app1".to_string(),
            "app2".to_string(),
        ],
        create_backups: false,
        ..Default::default()
    };
    let mut state = AppState::new_deferred(cfg, false);
    state.custom_config_path = Some(cfg_path.clone());
    state.custom_state_path = Some(state_path);
    state.custom_templates_dir = Some(tpl_dir);
    state.palette = Some(GeneratedPalette::from_seed_color_with_options(
        material_colors::color::Rgb::new(0x38, 0x5e, 0x72),
        crate::core::PaletteOptions::default(),
    ));
    state.programs = vec![
        crate::tui::app::ProgramItem {
            id: "app1".to_string(),
            name: "App1".to_string(),
            output_path: temp_dir.join("app1.conf").display().to_string(),
            extra_targets: Vec::new(),
            enabled: true,
            reload_cmd: Some(shared_hook.clone()),
            reload_desc: None,
            hook_enabled: true,
            rule: Some(rule1),
            catalog_status: None,
        },
        crate::tui::app::ProgramItem {
            id: "app2".to_string(),
            name: "App2".to_string(),
            output_path: temp_dir.join("app2.conf").display().to_string(),
            extra_targets: Vec::new(),
            enabled: true,
            reload_cmd: Some(shared_hook),
            reload_desc: None,
            hook_enabled: true,
            rule: Some(rule2),
            catalog_status: None,
        },
        crate::tui::app::ProgramItem {
            id: "app3".to_string(),
            name: "App3".to_string(),
            output_path: temp_dir.join("app3.conf").display().to_string(),
            extra_targets: Vec::new(),
            enabled: false,
            reload_cmd: None,
            reload_desc: None,
            hook_enabled: false,
            rule: None,
            catalog_status: None,
        },
    ];

    state.apply_theme().unwrap();
    assert!(
        state
            .config
            .enabled_programs
            .iter()
            .any(|p| p == "missing_broken_app"),
        "Unloaded enabled program IDs must be preserved across apply_theme"
    );
    assert!(state.config.enabled_programs.iter().any(|p| p == "app1"));
    assert!(state.config.enabled_programs.iter().any(|p| p == "app2"));
    assert!(!state.config.enabled_programs.iter().any(|p| p == "app3"));

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
    while std::fs::read_dir(&hook_dir).unwrap().count() == 0 && std::time::Instant::now() < deadline
    {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    std::thread::sleep(std::time::Duration::from_millis(100));
    let hits = std::fs::read_dir(&hook_dir).unwrap().count();
    assert_eq!(hits, 1, "Identical detached hooks must run only once");

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(feature = "images")]
#[test]
fn test_cycle_monitor_wallpaper_keeps_primary_monitor_on_decode_failure() {
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_tui_mon_rollback_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let valid_png = temp_dir.join("valid.png");
    let img = image::RgbImage::from_fn(8, 8, |_, _| image::Rgb([40, 120, 200]));
    img.save(&valid_png).unwrap();
    let bad_png = temp_dir.join("corrupt.png");
    std::fs::write(&bad_png, b"not a valid png").unwrap();

    let cfg = AppConfig {
        primary_monitor: Some("DP-1".to_string()),
        ..Default::default()
    };
    let mut state = AppState::new_deferred(cfg, false);
    state.active_monitors = vec![
        ("DP-1".to_string(), valid_png),
        ("HDMI-A-1".to_string(), bad_png),
    ];
    state.current_monitor_idx = 0;

    state.cycle_monitor_wallpaper();
    assert!(state.status_is_error);
    assert_eq!(
        state.config.primary_monitor.as_deref(),
        Some("DP-1"),
        "primary_monitor must not change when target monitor wallpaper decode fails"
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}
