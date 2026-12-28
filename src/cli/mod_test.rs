use super::*;

#[test]
fn test_cli_mode_skips_when_apply_false() {
    let args = CliArgs {
        apply: false,
        force: false,
        wallpaper: None,
        ..Default::default()
    };
    let res = run_cli_mode(&args);
    assert!(!res.unwrap());
}

#[test]
fn test_cli_mode_fails_on_missing_wallpaper() {
    let args = CliArgs {
        apply: true,
        wallpaper: Some("/non_existent_wall_xyz_12345.png".to_string()),
        ..Default::default()
    };
    let res = run_cli_mode(&args);
    assert!(res.is_err());
}

#[test]
fn test_cli_color_apply_succeeds_without_wallpaper_daemon() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_cli_color_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&temp_dir);
    let state_file = temp_dir.join("state.toml");

    let args = CliArgs {
        apply: true,
        force: true,
        color: Some("#385e72".to_string()),
        ..Default::default()
    };

    let config = crate::config::AppConfig {
        enabled_programs: Vec::new(), // isolate from real filesystem dotfiles
        ..Default::default()
    };

    let res = run_cli_mode_with_options(
        &args,
        config,
        CliRunContext {
            custom_rules: Some(Vec::new()),
            state_file: Some(&state_file),
            ..Default::default()
        },
    );
    assert!(res.is_ok());
    assert!(res.unwrap());

    let cache = AppStateCache::load_from_path(&state_file).unwrap();
    assert_eq!(cache.last_seed_color.as_deref(), Some("#385e72"));
    assert_eq!(cache.last_wallpaper_path, None);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_cli_theme_explicit_and_toggle() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_cli_theme_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&temp_dir);
    let state_file = temp_dir.join("state.toml");
    let config_file = temp_dir.join("config.toml");

    let args_light = CliArgs {
        apply: true,
        force: true,
        color: Some("#385e72".to_string()),
        theme: Some("light".to_string()),
        ..Default::default()
    };

    let config = crate::config::AppConfig {
        enabled_programs: Vec::new(),
        ..Default::default()
    };

    run_cli_mode_with_options(
        &args_light,
        config.clone(),
        CliRunContext {
            custom_rules: Some(Vec::new()),
            state_file: Some(&state_file),
            config_file: Some(&config_file),
            ..Default::default()
        },
    )
    .unwrap();

    let cfg = crate::config::AppConfig::load_from_path(&config_file).unwrap();
    assert_eq!(cfg.tui_theme, crate::config::TuiTheme::Light);
    let cache = AppStateCache::load_from_path(&state_file).unwrap();
    assert_eq!(cache.last_is_dark, Some(false));

    // Toggle theme
    let args_toggle = CliArgs {
        toggle_theme: true,
        ..Default::default()
    };
    run_cli_mode_with_options(
        &args_toggle,
        cfg,
        CliRunContext {
            custom_rules: Some(Vec::new()),
            state_file: Some(&state_file),
            config_file: Some(&config_file),
            ..Default::default()
        },
    )
    .unwrap();

    let cfg2 = crate::config::AppConfig::load_from_path(&config_file).unwrap();
    assert_eq!(cfg2.tui_theme, crate::config::TuiTheme::Dark);
    let cache2 = AppStateCache::load_from_path(&state_file).unwrap();
    assert_eq!(cache2.last_is_dark, Some(true));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_cli_theme_does_not_mutate_config_on_apply_failure() {
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_cli_transactional_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let state_file = temp_dir.join("state.toml");
    let config_file = temp_dir.join("config.toml");

    let initial_config = crate::config::AppConfig {
        tui_theme: crate::config::TuiTheme::Dark,
        enabled_programs: vec!["Broken".into()],
        ..Default::default()
    };
    initial_config.save_to_path(&config_file).unwrap();

    let failing_rule = crate::template::ProgramRule {
        id: String::new(),
        version: 1,
        name: "Broken".into(),
        template: "missing_nonexistent_template_xyz.tmpl".into(),
        output_path: temp_dir.join("out.conf"),
        target_config: None,
        import_line: None,
        import_position: crate::template::ImportPosition::Bottom,
        reload_cmd: None,
        comment_style: None,
        files: vec![],
        patches: vec![],
    };

    let args = CliArgs {
        theme: Some("light".into()),
        color: Some("#385e72".into()),
        apply: true,
        ..Default::default()
    };

    let res = run_cli_mode_with_options(
        &args,
        initial_config,
        CliRunContext {
            custom_rules: Some(vec![failing_rule]),
            state_file: Some(&state_file),
            config_file: Some(&config_file),
            ..Default::default()
        },
    );
    assert!(res.is_err());

    // config_file must still have Dark theme because apply failed
    let persisted = crate::config::AppConfig::load_from_path(&config_file).unwrap();
    assert_eq!(persisted.tui_theme, crate::config::TuiTheme::Dark);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_cli_color_mode_works_without_images_or_wallpaper() {
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_cli_color_headless_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let state_file = temp_dir.join("state.toml");

    let args = CliArgs {
        apply: true,
        force: true,
        color: Some("#385e72".to_string()),
        ..Default::default()
    };

    let config = crate::config::AppConfig {
        enabled_programs: Vec::new(),
        ..Default::default()
    };

    let res = run_cli_mode_with_options(
        &args,
        config,
        CliRunContext {
            custom_rules: Some(Vec::new()),
            state_file: Some(&state_file),
            ..Default::default()
        },
    );
    assert!(res.unwrap());

    let cache = AppStateCache::load_from_path(&state_file).unwrap();
    assert_eq!(cache.last_seed_color.as_deref(), Some("#385e72"));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(all(feature = "images", not(feature = "wallpaper")))]
#[test]
fn test_cli_manual_backend_works_without_wallpaper_feature() {
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_cli_manual_no_wp_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let state_file = temp_dir.join("state.toml");
    let img_path = temp_dir.join("wall.png");
    image::RgbaImage::from_pixel(4, 4, image::Rgba([0x38, 0x5e, 0x72, 0xff]))
        .save(&img_path)
        .unwrap();

    let args = CliArgs {
        apply: true,
        force: true,
        ..Default::default()
    };

    let config = crate::config::AppConfig {
        enabled_programs: Vec::new(),
        wallpaper_backend: crate::config::WallpaperBackend::Manual,
        manual_wallpaper_path: Some(img_path.to_string_lossy().into_owned()),
        ..Default::default()
    };

    let res = run_cli_mode_with_options(
        &args,
        config,
        CliRunContext {
            custom_rules: Some(Vec::new()),
            state_file: Some(&state_file),
            ..Default::default()
        },
    );
    assert!(
        res.is_ok(),
        "Manual backend should succeed without wallpaper feature: {:?}",
        res
    );
    assert!(res.unwrap());

    let auto_config = crate::config::AppConfig {
        enabled_programs: Vec::new(),
        wallpaper_backend: crate::config::WallpaperBackend::Auto,
        ..Default::default()
    };
    let auto_err = run_cli_mode_with_options(
        &args,
        auto_config,
        CliRunContext {
            custom_rules: Some(Vec::new()),
            state_file: Some(&state_file),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(
        auto_err.to_string().contains("wallpaper"),
        "Expected error mentioning wallpaper, got: {auto_err}"
    );

    let missing_manual_config = crate::config::AppConfig {
        enabled_programs: Vec::new(),
        wallpaper_backend: crate::config::WallpaperBackend::Manual,
        manual_wallpaper_path: Some(temp_dir.join("missing.png").to_string_lossy().into_owned()),
        ..Default::default()
    };
    let missing_err = run_cli_mode_with_options(
        &args,
        missing_manual_config,
        CliRunContext {
            custom_rules: Some(Vec::new()),
            state_file: Some(&state_file),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(matches!(
        missing_err,
        crate::error::TermonetError::WallpaperNotFound(_)
    ));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(not(feature = "images"))]
#[test]
fn test_cli_wallpaper_flag_errors_without_images_feature() {
    let args = CliArgs {
        apply: true,
        wallpaper: Some("wall.png".to_string()),
        ..Default::default()
    };
    let config = crate::config::AppConfig {
        enabled_programs: Vec::new(),
        ..Default::default()
    };
    let err = run_cli_mode_with_options(
        &args,
        config,
        CliRunContext {
            custom_rules: Some(Vec::new()),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("images"),
        "Expected error mentioning images, got: {err}"
    );
}

#[test]
fn test_cli_theme_persists_even_on_cache_hit() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_cli_theme_hit_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let state_file = temp_dir.join("state.toml");
    let cfg_file = temp_dir.join("config.toml");

    let config = crate::config::AppConfig {
        tui_theme: crate::config::TuiTheme::Dark,
        enabled_programs: vec!["kitty".to_string()],
        ..Default::default()
    };
    config.save_to_path(&cfg_file).unwrap();

    let rgb = crate::core::RgbColor::new(0x11, 0x22, 0x33);
    let fp = AppStateCache::compute_config_fingerprint(&config.enabled_programs, None, None);
    let mut cache = AppStateCache::default();
    cache.update_source_with_options(
        &crate::config::CacheSource::Color(rgb),
        false,
        &rgb,
        Some(fp),
        crate::core::PaletteOptions::default(),
    );
    cache.save_to_path(&state_file).unwrap();

    let args = CliArgs {
        apply: true,
        theme: Some("light".to_string()),
        color: Some("#112233".to_string()),
        ..Default::default()
    };
    let handled = run_cli_mode_with_options(
        &args,
        config,
        CliRunContext {
            custom_rules: Some(Vec::new()),
            state_file: Some(&state_file),
            config_file: Some(&cfg_file),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(handled);

    let saved_raw = std::fs::read_to_string(&cfg_file).unwrap();
    let saved: crate::config::AppConfig = toml::from_str(&saved_raw).unwrap();
    assert_eq!(
        saved.tui_theme,
        crate::config::TuiTheme::Light,
        "--theme light must persist to config.toml even on cache hit"
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_cli_partial_rule_failure_attempts_all_and_preserves_config_and_state() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_cli_partial_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let cfg_file = temp_dir.join("config.toml");
    let state_file = temp_dir.join("state.toml");
    let good_tmpl = temp_dir.join("good.tmpl");
    let good_out = temp_dir.join("good-out.conf");
    std::fs::write(&good_tmpl, "fg = {{ active.primary.hex }}\n").unwrap();

    let initial_config = crate::config::AppConfig {
        tui_theme: crate::config::TuiTheme::Dark,
        enabled_programs: vec!["bad".to_string(), "good".to_string()],
        ..Default::default()
    };
    initial_config.save_to_path(&cfg_file).unwrap();

    let bad_rule = crate::template::ProgramRule {
        id: "bad".to_string(),
        version: 1,
        name: "Bad".to_string(),
        template: "missing.tmpl".to_string(),
        output_path: temp_dir.join("bad-out.conf"),
        target_config: None,
        import_line: None,
        import_position: crate::template::ImportPosition::Bottom,
        reload_cmd: None,
        comment_style: None,
        files: vec![],
        patches: vec![],
    };
    let good_rule = crate::template::ProgramRule {
        id: "good".to_string(),
        version: 1,
        name: "Good".to_string(),
        template: "good.tmpl".to_string(),
        output_path: good_out.clone(),
        target_config: None,
        import_line: None,
        import_position: crate::template::ImportPosition::Bottom,
        reload_cmd: None,
        comment_style: None,
        files: vec![],
        patches: vec![],
    };

    let args = CliArgs {
        apply: true,
        theme: Some("light".to_string()),
        color: Some("#336699".to_string()),
        ..Default::default()
    };
    let res = run_cli_mode_with_options(
        &args,
        initial_config,
        CliRunContext {
            custom_rules: Some(vec![bad_rule, good_rule]),
            state_file: Some(&state_file),
            config_file: Some(&cfg_file),
            templates_dir: Some(&temp_dir),
            ..Default::default()
        },
    );
    assert!(res.is_err(), "Partial rule failure must return Err");
    assert!(
        good_out.exists(),
        "Valid rule after failing rule must still be applied"
    );

    let after_cfg: crate::config::AppConfig =
        toml::from_str(&std::fs::read_to_string(&cfg_file).unwrap()).unwrap();
    assert_eq!(
        after_cfg.tui_theme,
        crate::config::TuiTheme::Dark,
        "config.toml must remain untouched when apply fails partially"
    );
    assert!(
        !state_file.exists(),
        "state.toml must remain untouched when apply fails partially"
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_cli_hooks_execute_concurrently_and_block_red_commands() {
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_cli_parallel_hooks_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    std::fs::write(temp_dir.join("ok.tmpl"), "color={{ active.primary.hex }}").unwrap();

    let state_file = temp_dir.join("state.toml");
    let make_rule = |name: &str, out: &str, cmd: &str| crate::template::ProgramRule {
        id: name.to_lowercase(),
        version: 1,
        name: name.to_string(),
        template: "ok.tmpl".to_string(),
        output_path: temp_dir.join(out),
        target_config: None,
        import_line: None,
        import_position: crate::template::ImportPosition::Bottom,
        reload_cmd: Some(cmd.to_string()),
        comment_style: None,
        files: vec![],
        patches: vec![],
    };

    let a_started = temp_dir.join("a.started");
    let b_started = temp_dir.join("b.started");
    let a_done = temp_dir.join("a.done");
    let b_done = temp_dir.join("b.done");
    let red_ran = temp_dir.join("red.ran");

    // Deterministic rendezvous barrier: each hook signals its start and waits for the peer's
    // start marker before creating its done marker. Succeeds if and only if both hooks overlap
    // concurrently, without depending on CI wall-clock timing or fsync latency.
    let make_rendezvous = |own_start: &std::path::Path,
                           peer_start: &std::path::Path,
                           own_done: &std::path::Path| {
        format!(
            "touch \"{}\" && for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20; do test -f \"{}\" && touch \"{}\" && exit 0; sleep 0.05; done; exit 1",
            own_start.display(),
            peer_start.display(),
            own_done.display()
        )
    };
    let hook_a_cmd = make_rendezvous(&a_started, &b_started, &a_done);
    let hook_b_cmd = make_rendezvous(&b_started, &a_started, &b_done);
    let hook_red_cmd = format!("touch \"{}\" && sudo true", red_ran.display());

    let rules = vec![
        make_rule("HookA", "a.conf", &hook_a_cmd),
        make_rule("HookB", "b.conf", &hook_b_cmd),
        make_rule("HookRed", "c.conf", &hook_red_cmd),
    ];
    let config = crate::config::AppConfig {
        enabled_programs: vec!["hooka".into(), "hookb".into(), "hookred".into()],
        ..Default::default()
    };
    let args = CliArgs {
        apply: true,
        force: true,
        color: Some("#385e72".to_string()),
        ..Default::default()
    };

    let applied = run_cli_mode_with_options(
        &args,
        config,
        CliRunContext {
            custom_rules: Some(rules),
            state_file: Some(&state_file),
            templates_dir: Some(&temp_dir),
            ..Default::default()
        },
    )
    .unwrap();

    assert!(applied);
    assert!(temp_dir.join("a.conf").exists());
    assert!(temp_dir.join("b.conf").exists());
    assert!(temp_dir.join("c.conf").exists());
    assert!(
        a_done.exists() && b_done.exists(),
        "Both hooks must rendezvous concurrently (a_done={}, b_done={})",
        a_done.exists(),
        b_done.exists()
    );
    assert!(
        !red_ran.exists(),
        "Red hook must be blocked before spawning sh"
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(feature = "registry")]
#[test]
fn test_cli_install_preview_displays_v2_extra_files_and_patches() {
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_cli_v2_preview_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    let paths = crate::registry::RegistryPaths {
        repos_dir: temp_dir.join("repos"),
        rules_dir: temp_dir.join("rules"),
        templates_dir: temp_dir.join("templates"),
        cache_dir: temp_dir.join("cache"),
        installed_file: temp_dir.join("installed.toml"),
        state_file: temp_dir.join("state.toml"),
    };

    let rule_txt = concat!(
        "version = 2\n",
        "name = \"V2App\"\n",
        "template = \"v2app.tmpl\"\n",
        "output_path = \"~/.config/v2app/colors.conf\"\n",
        "target_config = \"~/.config/v2app/app.conf\"\n",
        "import_line = \"include colors.conf\"\n",
        "\n",
        "[[files]]\n",
        "template = \"v2app-extra.tmpl\"\n",
        "output_path = \"~/.config/v2app/extra.css\"\n",
        "target_config = \"~/.config/v2app/style.css\"\n",
        "import_line = \"@import 'extra.css';\"\n",
        "write_mode = \"create_if_missing\"\n",
        "when = \"dark\"\n",
        "\n",
        "[[patches]]\n",
        "format = \"ini\"\n",
        "path = \"~/.config/v2app/settings.ini\"\n",
        "section = \"Theme\"\n",
        "[patches.set]\n",
        "theme = \"Termonet\"\n",
        "\n",
        "[[patches]]\n",
        "format = \"json\"\n",
        "path = \"~/.config/v2app/settings.json\"\n",
        "create_if_missing = false\n",
        "when = \"light\"\n",
        "[patches.set]\n",
        "\"workbench.colorTheme\" = \"Termonet\"\n",
        "\n",
        "[[patches]]\n",
        "format = \"marker_block\"\n",
        "path = \"~/.config/v2app/hypr.conf\"\n",
        "content = \"# marker\"\n",
    );
    let files_only_rule = concat!(
        "version = 2\n",
        "name = \"FilesOnly\"\n",
        "[[files]]\n",
        "content = \"dark = 1\"\n",
        "output_path = \"~/.config/filesonly/dark.conf\"\n",
        "when = \"dark\"\n",
        "[[files]]\n",
        "content = \"light = 1\"\n",
        "output_path = \"~/.config/filesonly/light.conf\"\n",
        "write_mode = \"create_if_missing\"\n",
        "when = \"light\"\n",
    );
    let primary_tmpl = "# termonet-version: 1\nfg = {{ active.primary.hex }}\n";
    let extra_tmpl = "# termonet-version: 2\n/* {{ active.primary.hex }} */\n";
    let r_sha = crate::registry::sha256_hex(rule_txt.as_bytes());
    let f_sha = crate::registry::sha256_hex(files_only_rule.as_bytes());
    let t_sha = crate::registry::sha256_hex(primary_tmpl.as_bytes());
    let e_sha = crate::registry::sha256_hex(extra_tmpl.as_bytes());

    let manifest = format!(
        concat!(
            "schema_version = 2\n\n",
            "[[programs]]\n",
            "id = \"v2app\"\n",
            "name = \"V2App\"\n",
            "category = \"desktop\"\n",
            "rule = \"rules/v2app.toml\"\n",
            "template = \"templates/v2app.tmpl\"\n",
            "rule_version = 2\n",
            "template_version = 1\n",
            "min_termonet_version = \"1.8.0\"\n",
            "rule_sha256 = \"{r_sha}\"\n",
            "template_sha256 = \"{t_sha}\"\n\n",
            "[[programs.extra_templates]]\n",
            "path = \"templates/v2app/extra.tmpl\"\n",
            "filename = \"v2app-extra.tmpl\"\n",
            "version = 2\n",
            "sha256 = \"{e_sha}\"\n\n",
            "[[programs]]\n",
            "id = \"filesonly\"\n",
            "name = \"FilesOnly\"\n",
            "category = \"desktop\"\n",
            "rule = \"rules/filesonly.toml\"\n",
            "rule_version = 2\n",
            "min_termonet_version = \"1.8.0\"\n",
            "rule_sha256 = \"{f_sha}\"\n",
        ),
        r_sha = r_sha,
        t_sha = t_sha,
        e_sha = e_sha,
        f_sha = f_sha,
    );

    struct V2Mock {
        manifest: String,
        rule: String,
        files_only_rule: String,
        primary_tmpl: String,
        extra_tmpl: String,
    }
    impl crate::registry::RegistryTransport for V2Mock {
        fn fetch_text(&self, url: &str, _max_bytes: usize) -> crate::Result<String> {
            if url.ends_with("/registry.toml") {
                Ok(self.manifest.clone())
            } else if url.ends_with("/rules/v2app.toml") {
                Ok(self.rule.clone())
            } else if url.ends_with("/rules/filesonly.toml") {
                Ok(self.files_only_rule.clone())
            } else if url.ends_with("/templates/v2app.tmpl") {
                Ok(self.primary_tmpl.clone())
            } else if url.ends_with("/templates/v2app/extra.tmpl") {
                Ok(self.extra_tmpl.clone())
            } else {
                Err(crate::TermonetError::Registry(format!("unexpected {url}")))
            }
        }
    }

    let svc = crate::registry::RegistryService::with_paths_and_transport(
        paths,
        V2Mock {
            manifest,
            rule: rule_txt.to_string(),
            files_only_rule: files_only_rule.to_string(),
            primary_tmpl: primary_tmpl.to_string(),
            extra_tmpl: extra_tmpl.to_string(),
        },
        "1.8.0".into(),
    );
    svc.ensure_default_repo_config().unwrap();

    let mut cfg = crate::config::AppConfig::default();
    let cfg_file = temp_dir.join("config.toml");
    cfg.save_to_path(&cfg_file).unwrap();

    let mut input = std::io::Cursor::new(b"n\n");
    let mut output = Vec::new();
    let ok = crate::cli::execute_install_with_io(
        &svc,
        &["v2app".into()],
        false,
        false,
        &mut cfg,
        &cfg_file,
        &mut input,
        &mut output,
    )
    .unwrap();
    assert!(!ok);

    let out_str = String::from_utf8(output).unwrap();
    for expected in [
        "~/.config/v2app/colors.conf",
        "~/.config/v2app/app.conf",
        "~/.config/v2app/extra.css",
        "~/.config/v2app/style.css",
        "[create_if_missing]",
        "[dark]",
        "~/.config/v2app/settings.ini",
        "[patch:ini]",
        "~/.config/v2app/settings.json",
        "[patch:json]",
        "[create_if_missing=false]",
        "[light]",
        "~/.config/v2app/hypr.conf",
        "[patch:marker]",
    ] {
        assert!(
            out_str.contains(expected),
            "Expected CLI install preview to contain '{expected}', got:\n{out_str}"
        );
    }

    // Multi-entry primary-less [[files]] preview omits output_path: and lists all extra_file summaries
    let mut input2 = std::io::Cursor::new(b"n\n");
    let mut output2 = Vec::new();
    let ok2 = crate::cli::execute_install_with_io(
        &svc,
        &["filesonly".into()],
        false,
        false,
        &mut cfg,
        &cfg_file,
        &mut input2,
        &mut output2,
    )
    .unwrap();
    assert!(!ok2);

    let out_files_only = String::from_utf8(output2).unwrap();
    assert!(
        !out_files_only.contains("output_path:"),
        "Primary-less [[files]] preview must omit output_path:, got:\n{out_files_only}"
    );
    for expected in [
        "extra_file:    ~/.config/filesonly/dark.conf [dark]",
        "extra_file:    ~/.config/filesonly/light.conf [create_if_missing] [light]",
    ] {
        assert!(
            out_files_only.contains(expected),
            "Expected primary-less CLI install preview to contain '{expected}', got:\n{out_files_only}"
        );
    }

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_cli_config_only_save_persists_variant_contrast_preset_and_clear() {
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_cli_config_only_save_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let cfg_file = temp_dir.join("config.toml");
    let presets_dir = temp_dir.join("presets");
    std::fs::create_dir_all(&presets_dir).unwrap();

    let initial = crate::config::AppConfig::default();
    initial.save_to_path(&cfg_file).unwrap();

    // 1. Save --variant vibrant --contrast -0.25 --save
    let args_engine = CliArgs {
        variant: Some(crate::core::SchemeVariant::Vibrant),
        contrast: Some(-0.25),
        save: true,
        ..Default::default()
    };
    let handled = run_cli_mode_with_options(
        &args_engine,
        initial,
        CliRunContext {
            custom_rules: Some(Vec::new()),
            config_file: Some(&cfg_file),
            presets_dir: Some(&presets_dir),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(handled);

    let cfg1 = crate::config::AppConfig::load_from_path(&cfg_file).unwrap();
    assert_eq!(cfg1.scheme_variant, crate::core::SchemeVariant::Vibrant);
    assert!((cfg1.contrast_level - (-0.25)).abs() < f64::EPSILON);
    assert_eq!(cfg1.preset, None);

    // 2. Save --preset catppuccin-mocha --save -> stores canonical "catppuccin"
    let args_preset = CliArgs {
        preset: Some(PresetArg::Named("catppuccin-mocha".to_string())),
        save: true,
        ..Default::default()
    };
    let handled = run_cli_mode_with_options(
        &args_preset,
        cfg1,
        CliRunContext {
            custom_rules: Some(Vec::new()),
            config_file: Some(&cfg_file),
            presets_dir: Some(&presets_dir),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(handled);

    let cfg2 = crate::config::AppConfig::load_from_path(&cfg_file).unwrap();
    assert_eq!(cfg2.preset.as_deref(), Some("catppuccin"));
    assert_eq!(cfg2.scheme_variant, crate::core::SchemeVariant::Vibrant);

    // 3. Invalid --preset nonexistent --save fails without modifying config.toml
    let args_missing = CliArgs {
        preset: Some(PresetArg::Named("nonexistent".to_string())),
        save: true,
        ..Default::default()
    };
    let err = run_cli_mode_with_options(
        &args_missing,
        cfg2.clone(),
        CliRunContext {
            custom_rules: Some(Vec::new()),
            config_file: Some(&cfg_file),
            presets_dir: Some(&presets_dir),
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(
        err.to_string().contains("nonexistent"),
        "Expected unknown preset error, got: {err}"
    );
    let cfg_after_err = crate::config::AppConfig::load_from_path(&cfg_file).unwrap();
    assert_eq!(cfg_after_err.preset.as_deref(), Some("catppuccin"));

    // 4. Clear preset via --preset none --save
    let args_clear = CliArgs {
        preset: Some(PresetArg::Clear),
        save: true,
        ..Default::default()
    };
    let handled = run_cli_mode_with_options(
        &args_clear,
        cfg2,
        CliRunContext {
            custom_rules: Some(Vec::new()),
            config_file: Some(&cfg_file),
            presets_dir: Some(&presets_dir),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(handled);

    let cfg3 = crate::config::AppConfig::load_from_path(&cfg_file).unwrap();
    assert_eq!(cfg3.preset, None);
    assert_eq!(cfg3.scheme_variant, crate::core::SchemeVariant::Vibrant);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_cli_apply_with_save_is_transactional_and_isolated() {
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_cli_apply_save_iso_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let cfg_file = temp_dir.join("config.toml");
    let state_file = temp_dir.join("state.toml");
    let presets_dir = temp_dir.join("presets");
    std::fs::create_dir_all(&presets_dir).unwrap();

    let initial = crate::config::AppConfig {
        tui_theme: crate::config::TuiTheme::Dark,
        scheme_variant: crate::core::SchemeVariant::Content,
        contrast_level: 0.0,
        create_backups: true,
        enabled_programs: vec!["broken".to_string()],
        ..Default::default()
    };
    initial.save_to_path(&cfg_file).unwrap();

    let failing_rule = crate::template::ProgramRule {
        id: "broken".to_string(),
        version: 1,
        name: "Broken".to_string(),
        template: "missing_template_xyz.tmpl".to_string(),
        output_path: temp_dir.join("broken.conf"),
        target_config: None,
        import_line: None,
        import_position: crate::template::ImportPosition::Bottom,
        reload_cmd: None,
        comment_style: None,
        files: vec![],
        patches: vec![],
    };

    // 1. On rule failure with -a --variant vibrant --save, config.toml is NOT modified
    let args_fail_save = CliArgs {
        apply: true,
        color: Some("#385e72".to_string()),
        variant: Some(crate::core::SchemeVariant::Vibrant),
        contrast: Some(0.5),
        no_backup: true,
        save: true,
        ..Default::default()
    };
    let res = run_cli_mode_with_options(
        &args_fail_save,
        initial.clone(),
        CliRunContext {
            custom_rules: Some(vec![failing_rule]),
            state_file: Some(&state_file),
            config_file: Some(&cfg_file),
            templates_dir: Some(&temp_dir),
            presets_dir: Some(&presets_dir),
        },
    );
    assert!(res.is_err());

    let after_fail = crate::config::AppConfig::load_from_path(&cfg_file).unwrap();
    assert_eq!(
        after_fail.scheme_variant,
        crate::core::SchemeVariant::Content
    );
    assert!((after_fail.contrast_level - 0.0).abs() < f64::EPSILON);
    assert!(after_fail.create_backups);

    // 2. Review Focus #2: --theme light --variant vibrant --no-backup WITHOUT --save
    //    persists ONLY tui_theme = Light and leaves scheme_variant/create_backups untouched
    let ok_config = crate::config::AppConfig {
        enabled_programs: Vec::new(),
        ..initial
    };
    ok_config.save_to_path(&cfg_file).unwrap();

    let args_theme_oneshot = CliArgs {
        theme: Some("light".to_string()),
        color: Some("#385e72".to_string()),
        variant: Some(crate::core::SchemeVariant::Vibrant),
        contrast: Some(0.5),
        no_backup: true,
        save: false,
        ..Default::default()
    };
    let handled = run_cli_mode_with_options(
        &args_theme_oneshot,
        ok_config,
        CliRunContext {
            custom_rules: Some(Vec::new()),
            state_file: Some(&state_file),
            config_file: Some(&cfg_file),
            templates_dir: Some(&temp_dir),
            presets_dir: Some(&presets_dir),
        },
    )
    .unwrap();
    assert!(handled);

    let after_oneshot = crate::config::AppConfig::load_from_path(&cfg_file).unwrap();
    assert_eq!(after_oneshot.tui_theme, crate::config::TuiTheme::Light);
    assert_eq!(
        after_oneshot.scheme_variant,
        crate::core::SchemeVariant::Content,
        "One-shot --variant must not leak into config.toml during --theme auto-save"
    );
    assert!(
        (after_oneshot.contrast_level - 0.0).abs() < f64::EPSILON,
        "One-shot --contrast must not leak into config.toml during --theme auto-save"
    );
    assert!(
        after_oneshot.create_backups,
        "One-shot --no-backup must not leak into config.toml during --theme auto-save"
    );

    // 3. On successful -a --variant vibrant --contrast 0.5 --no-backup --save, settings persist
    let args_apply_save = CliArgs {
        apply: true,
        force: true,
        color: Some("#385e72".to_string()),
        variant: Some(crate::core::SchemeVariant::Vibrant),
        contrast: Some(0.5),
        no_backup: true,
        save: true,
        ..Default::default()
    };
    let handled = run_cli_mode_with_options(
        &args_apply_save,
        after_oneshot,
        CliRunContext {
            custom_rules: Some(Vec::new()),
            state_file: Some(&state_file),
            config_file: Some(&cfg_file),
            templates_dir: Some(&temp_dir),
            presets_dir: Some(&presets_dir),
        },
    )
    .unwrap();
    assert!(handled);

    let after_apply_save = crate::config::AppConfig::load_from_path(&cfg_file).unwrap();
    assert_eq!(
        after_apply_save.scheme_variant,
        crate::core::SchemeVariant::Vibrant
    );
    assert!((after_apply_save.contrast_level - 0.5).abs() < f64::EPSILON);
    assert!(!after_apply_save.create_backups);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_cli_apply_preset_works_without_images_and_invalidates_on_local_edit() {
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_cli_preset_apply_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let state_file = temp_dir.join("state.toml");
    let cfg_file = temp_dir.join("config.toml");
    let templates_dir = temp_dir.join("templates");
    let presets_dir = temp_dir.join("presets");
    std::fs::create_dir_all(&templates_dir).unwrap();
    std::fs::create_dir_all(&presets_dir).unwrap();

    let tmpl_path = templates_dir.join("app.tmpl");
    let out_path = temp_dir.join("app.conf");
    std::fs::write(&tmpl_path, "primary={{ active.primary.hex }}\n").unwrap();

    let rule = crate::template::ProgramRule {
        id: "demo".to_string(),
        version: 1,
        name: "Demo".to_string(),
        template: "app.tmpl".to_string(),
        output_path: out_path.clone(),
        target_config: None,
        import_line: None,
        import_position: crate::template::ImportPosition::Bottom,
        reload_cmd: None,
        comment_style: None,
        files: vec![],
        patches: vec![],
    };

    let config = crate::config::AppConfig {
        enabled_programs: vec!["demo".to_string()],
        ..Default::default()
    };

    // 1. Apply built-in `nord` preset (works even under --no-default-features)
    let args_nord = CliArgs {
        apply: true,
        preset: Some(PresetArg::Named("nord".to_string())),
        ..Default::default()
    };
    let handled = run_cli_mode_with_options(
        &args_nord,
        config.clone(),
        CliRunContext {
            custom_rules: Some(vec![rule.clone()]),
            state_file: Some(&state_file),
            config_file: Some(&cfg_file),
            templates_dir: Some(&templates_dir),
            presets_dir: Some(&presets_dir),
        },
    )
    .unwrap();
    assert!(handled);
    let rendered_nord = std::fs::read_to_string(&out_path).unwrap();
    assert_eq!(rendered_nord.trim(), "primary=#88c0d0");

    let cache_nord = AppStateCache::load_from_path(&state_file).unwrap();
    assert_eq!(cache_nord.last_preset.as_deref(), Some("nord"));
    assert_eq!(
        cache_nord.last_preset_fingerprint.as_deref(),
        Some("builtin:nord:v2")
    );

    // 2. Second run hits cache (overwrite output with sentinel to prove cache hit skips re-render)
    std::fs::write(&out_path, "sentinel\n").unwrap();
    let handled = run_cli_mode_with_options(
        &args_nord,
        config.clone(),
        CliRunContext {
            custom_rules: Some(vec![rule.clone()]),
            state_file: Some(&state_file),
            config_file: Some(&cfg_file),
            templates_dir: Some(&templates_dir),
            presets_dir: Some(&presets_dir),
        },
    )
    .unwrap();
    assert!(handled);
    assert_eq!(
        std::fs::read_to_string(&out_path).unwrap(),
        "sentinel\n",
        "Second run with unchanged built-in preset must hit cache"
    );

    // 3. Create local custom preset and apply it
    let local_preset_path = presets_dir.join("custom-glow.toml");
    std::fs::write(
        &local_preset_path,
        concat!(
            "version = 1\n",
            "name = \"Custom Glow\"\n",
            "seed = \"#ff5500\"\n",
            "[dark]\n",
            "primary = \"#112233\"\n",
        ),
    )
    .unwrap();

    // Verify handle_list_presets_from lists both built-in and local presets
    let listed = handle_list_presets_from(Some(&presets_dir));
    assert!(listed.contains("nord"));
    assert!(listed.contains("winter-frost"));
    assert!(listed.contains("spruce-gold"));
    assert!(listed.contains("midnight-spark"));
    assert!(listed.contains("[holiday: new-year]"));
    assert!(listed.contains("custom-glow"));
    assert!(listed.contains("[local]"));

    let args_local = CliArgs {
        apply: true,
        preset: Some(PresetArg::Named("custom-glow".to_string())),
        ..Default::default()
    };
    run_cli_mode_with_options(
        &args_local,
        config.clone(),
        CliRunContext {
            custom_rules: Some(vec![rule.clone()]),
            state_file: Some(&state_file),
            config_file: Some(&cfg_file),
            templates_dir: Some(&templates_dir),
            presets_dir: Some(&presets_dir),
        },
    )
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(&out_path).unwrap().trim(),
        "primary=#112233"
    );
    let fp1 = AppStateCache::load_from_path(&state_file)
        .unwrap()
        .last_preset_fingerprint
        .unwrap();

    // 4. Cache hit on unchanged local preset
    std::fs::write(&out_path, "sentinel-local\n").unwrap();
    run_cli_mode_with_options(
        &args_local,
        config.clone(),
        CliRunContext {
            custom_rules: Some(vec![rule.clone()]),
            state_file: Some(&state_file),
            config_file: Some(&cfg_file),
            templates_dir: Some(&templates_dir),
            presets_dir: Some(&presets_dir),
        },
    )
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(&out_path).unwrap(),
        "sentinel-local\n"
    );

    // 5. Review Focus #3: Editing local .toml content invalidates cache without --force
    std::fs::write(
        &local_preset_path,
        concat!(
            "version = 1\n",
            "name = \"Custom Glow\"\n",
            "seed = \"#ff5500\"\n",
            "[dark]\n",
            "primary = \"#445566\"\n",
        ),
    )
    .unwrap();
    run_cli_mode_with_options(
        &args_local,
        config,
        CliRunContext {
            custom_rules: Some(vec![rule]),
            state_file: Some(&state_file),
            config_file: Some(&cfg_file),
            templates_dir: Some(&templates_dir),
            presets_dir: Some(&presets_dir),
        },
    )
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(&out_path).unwrap().trim(),
        "primary=#445566",
        "Edited local preset file must invalidate state cache and re-apply"
    );
    let fp2 = AppStateCache::load_from_path(&state_file)
        .unwrap()
        .last_preset_fingerprint
        .unwrap();
    assert_ne!(fp1, fp2);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_cli_active_config_preset_conflicts_with_variant_unless_overridden() {
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_cli_preset_conflict_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let cfg_file = temp_dir.join("config.toml");
    let state_file = temp_dir.join("state.toml");
    let presets_dir = temp_dir.join("presets");
    std::fs::create_dir_all(&presets_dir).unwrap();

    let config = crate::config::AppConfig {
        preset: Some("nord".to_string()),
        enabled_programs: Vec::new(),
        ..Default::default()
    };
    config.save_to_path(&cfg_file).unwrap();

    // 1. Active config.preset + --variant vibrant -a -> Err(Config)
    let args_conflict = CliArgs {
        apply: true,
        variant: Some(crate::core::SchemeVariant::Vibrant),
        ..Default::default()
    };
    let err = run_cli_mode_with_options(
        &args_conflict,
        config.clone(),
        CliRunContext {
            custom_rules: Some(Vec::new()),
            state_file: Some(&state_file),
            config_file: Some(&cfg_file),
            templates_dir: Some(&temp_dir),
            presets_dir: Some(&presets_dir),
        },
    )
    .unwrap_err();
    assert!(
        matches!(err, crate::error::TermonetError::Config(_)),
        "Expected Config error, got: {err:?}"
    );
    assert!(
        err.to_string().contains("nord") && err.to_string().contains("--preset none"),
        "Expected error naming active preset and --preset none, got: {err}"
    );

    // 2. --preset none --variant vibrant -c #385e72 -a succeeds without mutating config.preset
    let args_clear_override = CliArgs {
        apply: true,
        preset: Some(PresetArg::Clear),
        color: Some("#385e72".to_string()),
        variant: Some(crate::core::SchemeVariant::Vibrant),
        ..Default::default()
    };
    let handled = run_cli_mode_with_options(
        &args_clear_override,
        config.clone(),
        CliRunContext {
            custom_rules: Some(Vec::new()),
            state_file: Some(&state_file),
            config_file: Some(&cfg_file),
            templates_dir: Some(&temp_dir),
            presets_dir: Some(&presets_dir),
        },
    )
    .unwrap();
    assert!(handled);

    let cfg_after_clear = crate::config::AppConfig::load_from_path(&cfg_file).unwrap();
    assert_eq!(cfg_after_clear.preset.as_deref(), Some("nord"));
    let cache = AppStateCache::load_from_path(&state_file).unwrap();
    assert_eq!(cache.last_preset, None);
    assert_eq!(
        cache.last_scheme_variant,
        Some(crate::core::SchemeVariant::Vibrant)
    );

    // 3. -c #385e72 --variant vibrant -a overrides config.preset without mutating config.toml
    let args_color_override = CliArgs {
        apply: true,
        force: true,
        color: Some("#385e72".to_string()),
        variant: Some(crate::core::SchemeVariant::Expressive),
        ..Default::default()
    };
    let handled = run_cli_mode_with_options(
        &args_color_override,
        config,
        CliRunContext {
            custom_rules: Some(Vec::new()),
            state_file: Some(&state_file),
            config_file: Some(&cfg_file),
            templates_dir: Some(&temp_dir),
            presets_dir: Some(&presets_dir),
        },
    )
    .unwrap();
    assert!(handled);

    let cfg_after_color = crate::config::AppConfig::load_from_path(&cfg_file).unwrap();
    assert_eq!(cfg_after_color.preset.as_deref(), Some("nord"));
    let cache2 = AppStateCache::load_from_path(&state_file).unwrap();
    assert_eq!(cache2.last_preset, None);
    assert_eq!(
        cache2.last_scheme_variant,
        Some(crate::core::SchemeVariant::Expressive)
    );

    // 4. --preset nord --variant vibrant (CLI preset, not config.toml) reports accurate origin
    let cli_preset_conflict = CliArgs {
        apply: true,
        preset: Some(PresetArg::Named("nord".to_string())),
        variant: Some(crate::core::SchemeVariant::Vibrant),
        ..Default::default()
    };
    let err_cli = run_cli_mode_with_options(
        &cli_preset_conflict,
        crate::config::AppConfig::default(),
        CliRunContext {
            custom_rules: Some(Vec::new()),
            state_file: Some(&state_file),
            config_file: Some(&cfg_file),
            templates_dir: Some(&temp_dir),
            presets_dir: Some(&presets_dir),
        },
    )
    .unwrap_err();
    let msg_cli = err_cli.to_string();
    assert!(
        msg_cli.contains("passed via --preset") && !msg_cli.contains("config.toml"),
        "CLI preset conflict must not blame config.toml: {msg_cli}"
    );

    // 5. Preset precedence note formats cleanly when preset stays active in config
    let note = super::format_preset_precedence_note("nord", crate::config::Language::En);
    assert!(note.contains("nord") && note.contains("--preset none --save"));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(feature = "registry")]
#[test]
fn test_cli_install_force_config_save_failure_preserves_previously_installed_rule() {
    use std::collections::HashMap;

    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_cli_install_rollback_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    let paths = crate::registry::RegistryPaths {
        repos_dir: temp_dir.join("repos"),
        rules_dir: temp_dir.join("rules"),
        templates_dir: temp_dir.join("templates"),
        cache_dir: temp_dir.join("cache"),
        installed_file: temp_dir.join("installed.toml"),
        state_file: temp_dir.join("state.toml"),
    };

    let foot_rule = "version = 1\nname = \"Foot\"\ntemplate = \"foot.tmpl\"\noutput_path = \"~/.config/foot/colors.ini\"\n";
    let foot_tmpl = "# termonet-version: 1\nfg = {{ active.primary.hex }}\n";
    let kitty_rule = "version = 1\nname = \"Kitty\"\ntemplate = \"kitty.tmpl\"\noutput_path = \"~/.config/kitty/colors.conf\"\n";
    let kitty_tmpl = "# termonet-version: 1\nforeground {{ active.primary.hex }}\n";

    let manifest = format!(
        "schema_version = 1\n\n\
         [[programs]]\nid = \"foot\"\nname = \"Foot\"\ncategory = \"terminal\"\ndescription = \"Foot\"\nrule = \"rules/foot.toml\"\ntemplate = \"templates/foot.tmpl\"\nrule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.6.0\"\nrule_sha256 = \"{}\"\ntemplate_sha256 = \"{}\"\n\n\
         [[programs]]\nid = \"kitty\"\nname = \"Kitty\"\ncategory = \"terminal\"\ndescription = \"Kitty\"\nrule = \"rules/kitty.toml\"\ntemplate = \"templates/kitty.tmpl\"\nrule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.6.0\"\nrule_sha256 = \"{}\"\ntemplate_sha256 = \"{}\"\n",
        crate::registry::sha256_hex(foot_rule.as_bytes()),
        crate::registry::sha256_hex(foot_tmpl.as_bytes()),
        crate::registry::sha256_hex(kitty_rule.as_bytes()),
        crate::registry::sha256_hex(kitty_tmpl.as_bytes()),
    );

    struct MapMock(HashMap<String, String>);
    impl crate::registry::RegistryTransport for MapMock {
        fn fetch_text(&self, url: &str, _max_bytes: usize) -> crate::error::Result<String> {
            self.0
                .get(url)
                .cloned()
                .ok_or_else(|| crate::error::TermonetError::Registry(format!("404: {url}")))
        }
    }

    let base = crate::registry::OFFICIAL_REPO_URL;
    let mut map = HashMap::new();
    map.insert(format!("{base}/registry.toml"), manifest);
    map.insert(format!("{base}/rules/foot.toml"), foot_rule.to_string());
    map.insert(format!("{base}/templates/foot.tmpl"), foot_tmpl.to_string());
    map.insert(format!("{base}/rules/kitty.toml"), kitty_rule.to_string());
    map.insert(
        format!("{base}/templates/kitty.tmpl"),
        kitty_tmpl.to_string(),
    );

    let svc = crate::registry::RegistryService::with_paths_and_transport(
        paths.clone(),
        MapMock(map),
        "2.0.0".into(),
    );
    svc.ensure_default_repo_config().unwrap();
    svc.sync_indexes().unwrap();

    // 1. Install foot normally, then remove it from enabled_programs.
    let ok_cfg_file = temp_dir.join("ok_config.toml");
    let mut cfg = crate::config::AppConfig::default();
    let mut input = std::io::Cursor::new(b"");
    let mut output = Vec::new();
    crate::cli::execute_install_with_io(
        &svc,
        &["foot".into()],
        true,
        false,
        &mut cfg,
        &ok_cfg_file,
        &mut input,
        &mut output,
    )
    .unwrap();
    cfg.enabled_programs.clear();

    // 2. Point config_file at a directory so save_to_path fails cleanly.
    let bad_cfg_file = temp_dir.join("blocked_config.toml");
    std::fs::create_dir_all(&bad_cfg_file).unwrap();

    let err_foot = crate::cli::execute_install_with_io(
        &svc,
        &["foot".into()],
        true,
        true,
        &mut cfg,
        &bad_cfg_file,
        &mut std::io::Cursor::new(b""),
        &mut Vec::new(),
    );
    assert!(err_foot.is_err());
    assert!(cfg.enabled_programs.is_empty());
    assert!(
        paths.rules_dir.join("foot.toml").is_file(),
        "Previously installed foot rule must NOT be removed on config save failure"
    );
    assert!(
        paths.templates_dir.join("foot.tmpl").is_file(),
        "Previously installed foot template must NOT be removed on config save failure"
    );

    // 3. Brand-new package kitty MUST still be rolled back on config save failure.
    let err_kitty = crate::cli::execute_install_with_io(
        &svc,
        &["kitty".into()],
        true,
        false,
        &mut cfg,
        &bad_cfg_file,
        &mut std::io::Cursor::new(b""),
        &mut Vec::new(),
    );
    assert!(err_kitty.is_err());
    assert!(
        !paths.rules_dir.join("kitty.toml").exists(),
        "Newly installed kitty rule must be rolled back on config save failure"
    );

    // 4. If installed.toml fails right before commit_install (e.g. corrupt/locked), abort
    //    without touching previously installed rules or templates.
    struct CorruptThenConfirm {
        installed_file: std::path::PathBuf,
        done: bool,
    }
    impl std::io::Read for CorruptThenConfirm {
        fn read(&mut self, _buf: &mut [u8]) -> std::io::Result<usize> {
            Ok(0)
        }
    }
    impl std::io::BufRead for CorruptThenConfirm {
        fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
            Ok(&[])
        }
        fn consume(&mut self, _amt: usize) {}
        fn read_line(&mut self, buf: &mut String) -> std::io::Result<usize> {
            if !self.done {
                self.done = true;
                std::fs::write(&self.installed_file, b"corrupt = [toml")?;
                buf.push_str("y\n");
                return Ok(2);
            }
            Ok(0)
        }
    }

    let mut corrupt_reader = CorruptThenConfirm {
        installed_file: paths.installed_file.clone(),
        done: false,
    };
    let err_corrupt = crate::cli::execute_install_with_io(
        &svc,
        &["foot".into()],
        false,
        true,
        &mut cfg,
        &ok_cfg_file,
        &mut corrupt_reader,
        &mut Vec::new(),
    );
    assert!(
        err_corrupt.is_err(),
        "execute_install_with_io must fail when installed_program_ids() errors"
    );
    assert!(
        paths.rules_dir.join("foot.toml").is_file(),
        "Previously installed foot rule must remain intact on snapshot failure"
    );
    assert!(
        paths.templates_dir.join("foot.tmpl").is_file(),
        "Previously installed foot template must remain intact on snapshot failure"
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_cli_deduplicates_identical_reload_hooks() {
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_cli_hook_dedup_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    let tpl_dir = temp_dir.join("templates");
    let hook_dir = temp_dir.join("hooks");
    std::fs::create_dir_all(&tpl_dir).unwrap();
    std::fs::create_dir_all(&hook_dir).unwrap();
    std::fs::write(tpl_dir.join("shared.tmpl"), "{{ active.primary.hex }}\n").unwrap();

    let shared_hook = format!("mktemp {}/hit.XXXXXX", hook_dir.display());
    let rule1 = crate::template::ProgramRule::from_toml(&format!(
        "version = 1\nname = \"AppOne\"\ntemplate = \"shared.tmpl\"\noutput_path = \"{}\"\nreload_cmd = \"{shared_hook}\"\n",
        temp_dir.join("app1.conf").display()
    ))
    .unwrap();
    let rule2 = crate::template::ProgramRule::from_toml(&format!(
        "version = 1\nname = \"AppTwo\"\ntemplate = \"shared.tmpl\"\noutput_path = \"{}\"\nreload_cmd = \"{shared_hook}\"\n",
        temp_dir.join("app2.conf").display()
    ))
    .unwrap();

    let cfg_file = temp_dir.join("config.toml");
    let state_file = temp_dir.join("state.toml");
    let presets_dir = temp_dir.join("presets");
    std::fs::create_dir_all(&presets_dir).unwrap();

    let cfg = crate::config::AppConfig {
        enabled_programs: vec!["appone".into(), "apptwo".into()],
        create_backups: false,
        ..Default::default()
    };
    let args = CliArgs {
        apply: true,
        force: true,
        color: Some("#385e72".to_string()),
        ..Default::default()
    };

    let handled = run_cli_mode_with_options(
        &args,
        cfg,
        CliRunContext {
            custom_rules: Some(vec![rule1, rule2]),
            state_file: Some(&state_file),
            config_file: Some(&cfg_file),
            templates_dir: Some(&tpl_dir),
            presets_dir: Some(&presets_dir),
        },
    )
    .unwrap();
    assert!(handled);

    let hits = std::fs::read_dir(&hook_dir).unwrap().count();
    assert_eq!(hits, 1, "Identical reload_cmd hooks must run only once");

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(feature = "images")]
#[test]
fn test_cli_wallpaper_apply_saves_seed_candidates() {
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_cli_seed_cands_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let wp_path = temp_dir.join("wall.png");
    let img = image::RgbImage::from_fn(32, 32, |x, y| {
        if x < 16 {
            image::Rgb([40, 110, 210])
        } else if y < 16 {
            image::Rgb([220, 90, 50])
        } else {
            image::Rgb([50, 180, 100])
        }
    });
    img.save(&wp_path).unwrap();

    let cfg_file = temp_dir.join("config.toml");
    let state_file = temp_dir.join("state.toml");
    let presets_dir = temp_dir.join("presets");
    std::fs::create_dir_all(&presets_dir).unwrap();

    let args = CliArgs {
        apply: true,
        force: true,
        wallpaper: Some(wp_path.display().to_string()),
        ..Default::default()
    };

    let handled = run_cli_mode_with_options(
        &args,
        crate::config::AppConfig::default(),
        CliRunContext {
            custom_rules: Some(Vec::new()),
            state_file: Some(&state_file),
            config_file: Some(&cfg_file),
            templates_dir: Some(&temp_dir),
            presets_dir: Some(&presets_dir),
        },
    )
    .unwrap();
    assert!(handled);

    let cache = AppStateCache::load_from_path(&state_file).unwrap();
    assert!(
        !cache.cached_seed_candidates().is_empty(),
        "CLI wallpaper apply must persist extracted seed candidates into state.toml"
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_cli_lang_oneshot_does_not_mutate_config_and_save_persists() {
    use crate::config::{AppConfig, Language};

    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_cli_lang_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let cfg_file = temp_dir.join("config.toml");
    let state_file = temp_dir.join("state.toml");
    let presets_dir = temp_dir.join("presets");
    std::fs::create_dir_all(&presets_dir).unwrap();

    // 1. Config-only `--lang ru --save` persists language = "ru"
    let base_en = AppConfig {
        language: Language::En,
        ..Default::default()
    };
    base_en.save_to_path(&cfg_file).unwrap();

    let handled = run_cli_mode_with_options(
        &CliArgs {
            lang: Some(Language::Ru),
            save: true,
            ..Default::default()
        },
        base_en.clone(),
        CliRunContext {
            custom_rules: Some(Vec::new()),
            state_file: Some(&state_file),
            config_file: Some(&cfg_file),
            templates_dir: Some(&temp_dir),
            presets_dir: Some(&presets_dir),
        },
    )
    .unwrap();
    assert!(handled);
    let saved = AppConfig::load_with_migration_from_path(&cfg_file)
        .unwrap()
        .unwrap();
    assert_eq!(saved.language, Language::Ru);

    // 2. One-shot `--lang ru -a -c '#2196f3'` (without --save) does NOT mutate config.toml
    base_en.save_to_path(&cfg_file).unwrap();
    let handled = run_cli_mode_with_options(
        &CliArgs {
            apply: true,
            force: true,
            color: Some("#2196f3".to_string()),
            lang: Some(Language::Ru),
            ..Default::default()
        },
        base_en.clone(),
        CliRunContext {
            custom_rules: Some(Vec::new()),
            state_file: Some(&state_file),
            config_file: Some(&cfg_file),
            templates_dir: Some(&temp_dir),
            presets_dir: Some(&presets_dir),
        },
    )
    .unwrap();
    assert!(handled);
    let after_oneshot = AppConfig::load_with_migration_from_path(&cfg_file)
        .unwrap()
        .unwrap();
    assert_eq!(after_oneshot.language, Language::En);

    // 3. Apply with `--lang ru -a -c '#2196f3' --save` persists language = "ru"
    let handled = run_cli_mode_with_options(
        &CliArgs {
            apply: true,
            force: true,
            color: Some("#2196f3".to_string()),
            lang: Some(Language::Ru),
            save: true,
            ..Default::default()
        },
        base_en,
        CliRunContext {
            custom_rules: Some(Vec::new()),
            state_file: Some(&state_file),
            config_file: Some(&cfg_file),
            templates_dir: Some(&temp_dir),
            presets_dir: Some(&presets_dir),
        },
    )
    .unwrap();
    assert!(handled);
    let after_save = AppConfig::load_with_migration_from_path(&cfg_file)
        .unwrap()
        .unwrap();
    assert_eq!(after_save.language, Language::Ru);

    let _ = std::fs::remove_dir_all(&temp_dir);
}
