#[cfg(feature = "registry")]
use crate::TermonetError;
use crate::cli::*;
use crate::config::{AppConfig, Language};
#[cfg(feature = "registry")]
use crate::error::Result;
#[cfg(feature = "registry")]
use crate::registry::RegistryService;

#[test]
fn test_parse_cli_args_rejects_unknown_flags() {
    let args = vec!["termonet".to_string(), "--unknown-flag".to_string()];
    assert!(parse_cli_args(&args).is_err());

    let typo = vec![
        "termonet".to_string(),
        "--theem".to_string(),
        "dark".to_string(),
    ];
    assert!(parse_cli_args(&typo).is_err());
}

#[test]
fn test_parse_cli_args_defers_reset_rules_with_backup_flags() {
    let args = vec![
        "termonet".to_string(),
        "--reset-rules".to_string(),
        "--no-backup".to_string(),
    ];
    assert_eq!(
        parse_cli_args(&args).unwrap(),
        CliAction::UpdateRules {
            force: true,
            no_backup: true,
            backup: false
        }
    );

    let args_help = vec![
        "termonet".to_string(),
        "--reset-rules".to_string(),
        "--help".to_string(),
    ];
    assert_eq!(parse_cli_args(&args_help).unwrap(), CliAction::Help);

    for flag in ["-V", "--version"] {
        let args_ver = vec!["termonet".to_string(), flag.to_string()];
        assert_eq!(parse_cli_args(&args_ver).unwrap(), CliAction::Version);
    }
}

#[test]
fn test_parse_cli_args_registry_commands() {
    assert_eq!(
        parse_cli_args(&["termonet".into(), "--list-rules".into()]).unwrap(),
        CliAction::ListRules
    );
    assert_eq!(
        parse_cli_args(&["termonet".into(), "--sync-repos".into()]).unwrap(),
        CliAction::SyncRepos
    );
    assert_eq!(
        parse_cli_args(&[
            "termonet".into(),
            "--install".into(),
            "official/waybar,kitty".into(),
            "--install".into(),
            "rofi".into(),
            "-y".into(),
        ])
        .unwrap(),
        CliAction::Install {
            specs: vec!["official/waybar".into(), "kitty".into(), "rofi".into()],
            yes: true,
            force: false,
            no_backup: false,
            backup: false,
        }
    );
    assert_eq!(
        parse_cli_args(&[
            "termonet".into(),
            "--remove-rule".into(),
            "kitty".into(),
            "--yes".into()
        ])
        .unwrap(),
        CliAction::RemoveRule {
            id: "kitty".into(),
            yes: true,
        }
    );
    assert_eq!(
        parse_cli_args(&["termonet".into(), "--update-rules".into()]).unwrap(),
        CliAction::UpdateRules {
            force: false,
            no_backup: false,
            backup: false,
        }
    );
    assert_eq!(
        parse_cli_args(&["termonet".into(), "--reset-rules".into()]).unwrap(),
        CliAction::UpdateRules {
            force: true,
            no_backup: false,
            backup: true,
        }
    );
}

#[test]
fn test_parse_cli_args_rejects_combining_registry_and_apply() {
    for bad in [
        vec!["termonet", "--install", "kitty", "--apply"],
        vec!["termonet", "--update-rules", "--toggle-theme"],
        vec!["termonet", "--remove-rule", "kitty", "--theme", "dark"],
        vec!["termonet", "--install", "kitty", "--remove-rule", "rofi"],
        vec!["termonet", "--list-rules", "--apply"],
    ] {
        let owned: Vec<String> = bad.into_iter().map(str::to_string).collect();
        assert!(
            parse_cli_args(&owned).is_err(),
            "Expected conflict error for {owned:?}"
        );
    }
}

#[test]
fn test_should_run_weekly_auto_update_excludes_toggle_and_theme() {
    assert!(should_run_weekly_auto_update(&CliArgs {
        apply: true,
        ..Default::default()
    }));
    assert!(!should_run_weekly_auto_update(&CliArgs {
        apply: true,
        toggle_theme: true,
        ..Default::default()
    }));
    assert!(!should_run_weekly_auto_update(&CliArgs {
        apply: true,
        theme: Some("dark".into()),
        ..Default::default()
    }));
    assert!(!should_run_weekly_auto_update(&CliArgs::default()));
}

#[cfg(feature = "registry")]
#[test]
fn test_cli_install_aborts_without_modifying_config_on_decline_or_error() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_cli_install_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    let paths = crate::registry::RegistryPaths {
        repos_dir: temp_dir.join("repos"),
        rules_dir: temp_dir.join("rules"),
        templates_dir: temp_dir.join("templates"),
        cache_dir: temp_dir.join("cache"),
        installed_file: temp_dir.join("installed.toml"),
        state_file: temp_dir.join("state.toml"),
    };

    struct EmptyMock;
    impl crate::registry::RegistryTransport for EmptyMock {
        fn fetch_text(&self, url: &str, _max_bytes: usize) -> Result<String> {
            Err(TermonetError::Registry(format!("offline mock: {url}")))
        }
    }

    let svc = crate::registry::RegistryService::with_paths_and_transport(
        paths,
        EmptyMock,
        "1.6.0".into(),
    );
    svc.ensure_default_repo_config().unwrap();

    let mut cfg = AppConfig::default();
    let cfg_file = temp_dir.join("config.toml");
    cfg.save_to_path(&cfg_file).unwrap();

    let mut input = std::io::Cursor::new(b"n\n");
    let mut output = Vec::new();
    let res = execute_install_with_io(
        &svc,
        &["kitty".into()],
        false,
        false,
        &mut cfg,
        &cfg_file,
        &mut input,
        &mut output,
    );
    assert!(res.is_err());
    let saved = AppConfig::load_from_path(&cfg_file).unwrap();
    assert!(saved.enabled_programs.is_empty());

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(feature = "registry")]
#[test]
fn test_cli_install_preview_warning_decline_accept_and_remove() {
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_cli_install_flow_{}",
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

    let rule_txt = "version = 1\nname = \"Foot\"\ntemplate = \"foot.tmpl\"\noutput_path = \"~/.config/foot/colors.ini\"\ntarget_config = \"~/.config/foot/foot.ini\"\nreload_cmd = \"killall -SIGUSR1 foot\"\n";
    let tmpl_txt = "# termonet-version: 1\nfg = {{ active.primary.hex }}\n";
    let r_sha = crate::registry::sha256_hex(rule_txt.as_bytes());
    let t_sha = crate::registry::sha256_hex(tmpl_txt.as_bytes());
    let manifest = format!(
        "schema_version = 1\n\n[[programs]]\nid = \"foot\"\nname = \"Foot\"\ncategory = \"terminal\"\ndescription = \"Foot\"\nrule = \"rules/foot.toml\"\ntemplate = \"templates/foot.tmpl\"\nrule_version = 1\ntemplate_version = 1\nmin_termonet_version = \"1.6.0\"\nrule_sha256 = \"{r_sha}\"\ntemplate_sha256 = \"{t_sha}\"\n"
    );

    struct ValidMock {
        manifest: String,
        rule: String,
        tmpl: String,
    }
    impl crate::registry::RegistryTransport for ValidMock {
        fn fetch_text(&self, url: &str, _max_bytes: usize) -> Result<String> {
            if url.ends_with("/registry.toml") {
                Ok(self.manifest.clone())
            } else if url.ends_with("/rules/foot.toml") {
                Ok(self.rule.clone())
            } else if url.ends_with("/templates/foot.tmpl") {
                Ok(self.tmpl.clone())
            } else {
                Err(TermonetError::Registry(format!("unexpected {url}")))
            }
        }
    }

    let svc = crate::registry::RegistryService::with_paths_and_transport(
        paths.clone(),
        ValidMock {
            manifest,
            rule: rule_txt.into(),
            tmpl: tmpl_txt.into(),
        },
        "1.6.0".into(),
    );
    svc.ensure_default_repo_config().unwrap();

    let mut cfg = AppConfig::default();
    let cfg_file = temp_dir.join("config.toml");
    cfg.save_to_path(&cfg_file).unwrap();

    // 1. Decline prompt ('n') -> warns about reload_cmd, does NOT write files or config
    let mut input_no = std::io::Cursor::new(b"n\n");
    let mut output_no = Vec::new();
    let ok_no = execute_install_with_io(
        &svc,
        &["foot".into()],
        false,
        false,
        &mut cfg,
        &cfg_file,
        &mut input_no,
        &mut output_no,
    )
    .unwrap();
    assert!(!ok_no);
    let out_str = String::from_utf8(output_no).unwrap();
    assert!(out_str.contains("WARNING reload_cmd"));
    assert!(out_str.contains("killall -SIGUSR1 foot"));
    assert!(!paths.rules_dir.join("foot.toml").exists());
    assert!(
        AppConfig::load_from_path(&cfg_file)
            .unwrap()
            .enabled_programs
            .is_empty()
    );

    // 2. Accept prompt ('y') -> installs files and enables program
    let mut input_yes = std::io::Cursor::new(b"y\n");
    let mut output_yes = Vec::new();
    let ok_yes = execute_install_with_io(
        &svc,
        &["foot".into()],
        false,
        false,
        &mut cfg,
        &cfg_file,
        &mut input_yes,
        &mut output_yes,
    )
    .unwrap();
    assert!(ok_yes);
    assert!(paths.rules_dir.join("foot.toml").exists());
    assert_eq!(
        AppConfig::load_from_path(&cfg_file)
            .unwrap()
            .enabled_programs,
        vec!["foot".to_string()]
    );

    // 3. Remove rule -> deletes files and removes from enabled_programs
    let mut input_rm = std::io::Cursor::new(b"");
    let mut output_rm = Vec::new();
    let ok_rm = execute_remove_rule_with_io(
        &svc,
        "foot",
        true,
        &mut cfg,
        &cfg_file,
        &mut input_rm,
        &mut output_rm,
    )
    .unwrap();
    assert!(ok_rm);
    assert!(!paths.rules_dir.join("foot.toml").exists());
    assert!(
        AppConfig::load_from_path(&cfg_file)
            .unwrap()
            .enabled_programs
            .is_empty()
    );

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_stress_cli_invalid_flags_and_empty_install() {
    for bad in [
        vec!["termonet", "--install", "", "--apply"],
        vec!["termonet", "--install", ",,,", "--apply"],
        vec!["termonet", "--install", ",,,"],
        vec!["termonet", "--list-rules", "--sync-repos"],
        vec!["termonet", "--install", "kitty", "--update-rules"],
        vec!["termonet", "--reset-rules", "--remove-rule", "kitty"],
        vec!["termonet", "--install", "kitty", "--theme", "dark"],
    ] {
        let owned: Vec<String> = bad.iter().map(|s| s.to_string()).collect();
        assert!(
            parse_cli_args(&owned).is_err(),
            "Expected error for args {bad:?}"
        );
    }

    // Invalid --theme / --color values parsed cleanly must fail in run_cli_mode_with_options
    for runtime_bad in [
        vec!["termonet", "--theme", "neon"],
        vec!["termonet", "--color", "nothex", "--apply"],
    ] {
        let owned: Vec<String> = runtime_bad.iter().map(|s| s.to_string()).collect();
        let CliAction::Run { cli_args, .. } = parse_cli_args(&owned).unwrap() else {
            panic!("Expected CliAction::Run for {runtime_bad:?}");
        };
        assert!(
            crate::cli::run_cli_mode_with_options(
                &cli_args,
                AppConfig::default(),
                crate::cli::CliRunContext {
                    custom_rules: Some(Vec::new()),
                    ..Default::default()
                },
            )
            .is_err(),
            "Expected runtime error for {runtime_bad:?}"
        );
    }

    // Invalid program ID in --remove-rule must fail before modifying config or filesystem
    #[cfg(feature = "registry")]
    {
        let temp_dir =
            std::env::temp_dir().join(format!("termonet_cli_stress_rm_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);
        let paths = crate::registry::RegistryPaths {
            repos_dir: temp_dir.join("repos"),
            rules_dir: temp_dir.join("rules"),
            templates_dir: temp_dir.join("templates"),
            cache_dir: temp_dir.join("cache"),
            installed_file: temp_dir.join("installed.toml"),
            state_file: temp_dir.join("state.toml"),
        };
        struct EmptyMock;
        impl crate::registry::RegistryTransport for EmptyMock {
            fn fetch_text(&self, url: &str, _max_bytes: usize) -> Result<String> {
                Err(TermonetError::Registry(format!("offline mock: {url}")))
            }
        }
        let svc = RegistryService::with_paths_and_transport(paths, EmptyMock, "1.6.0".into());
        let mut cfg = AppConfig::default();
        let cfg_file = temp_dir.join("config.toml");
        let mut input = std::io::Cursor::new(b"");
        let mut output = Vec::new();
        assert!(
            execute_remove_rule_with_io(
                &svc,
                "../etc/passwd",
                true,
                &mut cfg,
                &cfg_file,
                &mut input,
                &mut output,
            )
            .is_err()
        );
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    assert_eq!(
        parse_cli_args(&["termonet".into(), "--help".into()]).unwrap(),
        CliAction::Help
    );
    assert_eq!(
        parse_cli_args(&["termonet".into(), "--version".into()]).unwrap(),
        CliAction::Version
    );
}

#[test]
fn test_format_version_string_lists_all_seven_flags() {
    let ver = format_version_string();
    let expected_prefix = format!("termonet {} (", env!("CARGO_PKG_VERSION"));
    assert!(
        ver.starts_with(&expected_prefix) && ver.ends_with(')'),
        "Unexpected version string format: {ver}"
    );

    for (flag, enabled) in [
        ("tui", cfg!(feature = "tui")),
        ("registry", cfg!(feature = "registry")),
        ("images", cfg!(feature = "images")),
        ("video", cfg!(feature = "video")),
        ("wallpaper", cfg!(feature = "wallpaper")),
        ("wayland", cfg!(feature = "wayland")),
        ("x11", cfg!(feature = "x11")),
        ("de", cfg!(feature = "de")),
    ] {
        let token = format!("{}{flag}", if enabled { '+' } else { '-' });
        assert!(
            ver.contains(&token),
            "Expected '{token}' in version string '{ver}'"
        );
    }
}

#[test]
fn test_help_output_matches_enabled_features() {
    let help = format_help_string(Language::En);
    assert!(help.contains("--apply"));
    assert!(help.contains("--color"));
    assert!(help.contains("--version"));
    assert_eq!(help.contains("--list-rules"), cfg!(feature = "registry"));
    assert_eq!(help.contains("--install"), cfg!(feature = "registry"));
    assert_eq!(help.contains("--wallpaper"), cfg!(feature = "images"));
    assert_eq!(
        help.contains("MP4/MKV/WebM"),
        cfg!(all(feature = "images", feature = "video"))
    );
    assert_eq!(
        help.contains("--debug-wallpaper"),
        cfg!(feature = "wallpaper")
    );
    assert_eq!(help.contains("--wizard"), cfg!(feature = "tui"));
    assert_eq!(help.contains("TUI Controls:"), cfg!(feature = "tui"));
    #[cfg(feature = "tui")]
    {
        assert!(help.contains("Theme / Preview / Apps / Apply"));
        assert!(help.contains("Toggle WCAG 2.1 Contrast / 16 ANSI table (in Preview)"));
        assert!(help.contains("Toggle reload hook for selected app (in Apps)"));
        assert!(help.contains("Open compact System Settings modal"));
        assert!(help.contains("F1 / ?"));
        assert!(help.contains("Show keyboard shortcuts help overlay"));
        assert_eq!(help.contains("install [↓] app"), cfg!(feature = "registry"));
        assert_eq!(
            help.contains("Activate option, toggle app, or apply theme"),
            !cfg!(feature = "registry")
        );
        assert_eq!(
            help.contains("Sync repositories and update installed rules (in Apps)"),
            cfg!(feature = "registry")
        );
        assert_eq!(
            help.contains("Remove downloaded registry program files (in Apps)"),
            cfg!(feature = "registry")
        );
        assert_eq!(
            help.contains("Auto-detect wallpaper from active daemon (in Theme)"),
            cfg!(feature = "wallpaper")
        );
    }
}

#[test]
fn test_parse_cli_args_rejects_conflicting_backup_flags_and_accepts_dash_wallpaper_path() {
    let conflict: Vec<String> = ["termonet", "--backup", "--no-backup"]
        .into_iter()
        .map(str::to_string)
        .collect();
    assert!(
        parse_cli_args(&conflict).is_err(),
        "Conflicting --backup and --no-backup must return Err"
    );

    let dash_after_w: Vec<String> = ["termonet", "-w", "-wall.png"]
        .into_iter()
        .map(str::to_string)
        .collect();
    match parse_cli_args(&dash_after_w).unwrap() {
        CliAction::Run { cli_args, .. } => {
            assert_eq!(cli_args.wallpaper.as_deref(), Some("-wall.png"));
        }
        other => panic!("Expected CliAction::Run, got: {other:?}"),
    }

    let after_double_dash: Vec<String> = ["termonet", "--", "-wall.png"]
        .into_iter()
        .map(str::to_string)
        .collect();
    match parse_cli_args(&after_double_dash).unwrap() {
        CliAction::Run { cli_args, .. } => {
            assert_eq!(cli_args.wallpaper.as_deref(), Some("-wall.png"));
        }
        other => panic!("Expected CliAction::Run, got: {other:?}"),
    }
}

fn owned_args(raw: &[&str]) -> Vec<String> {
    raw.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn test_parse_variant_contrast_preset_and_inline_equals() {
    let args = owned_args(&[
        "termonet",
        "--variant",
        "vibrant",
        "--contrast",
        "-0.5",
        "--apply",
        "--save",
    ]);
    match parse_cli_args(&args).unwrap() {
        CliAction::Run { cli_args, .. } => {
            assert_eq!(cli_args.variant, Some(crate::core::SchemeVariant::Vibrant));
            assert_eq!(cli_args.contrast, Some(-0.5));
            assert!(cli_args.apply);
            assert!(cli_args.save);
        }
        other => panic!("Expected CliAction::Run, got: {other:?}"),
    }

    let inline = owned_args(&[
        "termonet",
        "--variant=tonal-spot",
        "--contrast=-0.5",
        "--color=#385e72",
        "--theme=dark",
    ]);
    match parse_cli_args(&inline).unwrap() {
        CliAction::Run { cli_args, .. } => {
            assert_eq!(
                cli_args.variant,
                Some(crate::core::SchemeVariant::TonalSpot)
            );
            assert_eq!(cli_args.contrast, Some(-0.5));
            assert_eq!(cli_args.color.as_deref(), Some("#385e72"));
            assert_eq!(cli_args.theme.as_deref(), Some("dark"));
            assert!(cli_args.apply);
        }
        other => panic!("Expected CliAction::Run, got: {other:?}"),
    }

    let pos_contrast = owned_args(&["termonet", "--contrast", "0.75", "--contrast", "-0.0"]);
    match parse_cli_args(&pos_contrast).unwrap() {
        CliAction::Run { cli_args, .. } => {
            let c = cli_args.contrast.unwrap();
            assert_eq!(c, 0.0);
            assert!(!c.is_sign_negative(), "-0.0 must normalize to +0.0");
        }
        other => panic!("Expected CliAction::Run, got: {other:?}"),
    }

    let preset_named = owned_args(&["termonet", "--preset", "catppuccin-mocha", "--save"]);
    match parse_cli_args(&preset_named).unwrap() {
        CliAction::Run { cli_args, .. } => {
            assert_eq!(
                cli_args.preset,
                Some(PresetArg::Named("catppuccin-mocha".to_string()))
            );
            assert!(cli_args.save);
        }
        other => panic!("Expected CliAction::Run, got: {other:?}"),
    }

    for clear_args in [
        owned_args(&["termonet", "--preset=none"]),
        owned_args(&["termonet", "--preset", "off"]),
    ] {
        match parse_cli_args(&clear_args).unwrap() {
            CliAction::Run { cli_args, .. } => {
                assert_eq!(cli_args.preset, Some(PresetArg::Clear));
            }
            other => panic!("Expected CliAction::Run, got: {other:?}"),
        }
    }

    assert_eq!(
        parse_cli_args(&owned_args(&["termonet", "--list-presets"])).unwrap(),
        CliAction::ListPresets
    );
}

#[test]
fn test_parse_rejects_invalid_variant_contrast_and_preset() {
    for bad in [
        &["termonet", "--contrast", "1.5"][..],
        &["termonet", "--contrast", "-1.1"],
        &["termonet", "--contrast", "NaN"],
        &["termonet", "--contrast", "inf"],
        &["termonet", "--contrast", "abc"],
        &["termonet", "--contrast", "--apply"],
        &["termonet", "--contrast"],
        &["termonet", "--variant", "invalid"],
        &["termonet", "--variant=--apply"],
        &["termonet", "--preset", "../bad"],
        &["termonet", "--preset=a/b"],
        &["termonet", "--preset", ""],
        &["termonet", "--apply=true"],
    ] {
        let args = owned_args(bad);
        assert!(
            parse_cli_args(&args).is_err(),
            "Expected parse error for {bad:?}"
        );
    }
}

#[test]
fn test_parse_unified_four_category_conflict_matrix() {
    for bad in [
        // Category C: palette sources
        &["termonet", "-c", "#112233", "-w", "a.png"][..],
        &["termonet", "-c", "#112233", "--preset", "nord"],
        &["termonet", "-w", "a.png", "--preset", "nord"],
        &["termonet", "a.png", "b.png"],
        &["termonet", "-w", "a.png", "b.png"],
        &["termonet", "-w", "a.png", "-w", "b.png"],
        // Category B: triggers & --save
        &["termonet", "--theme", "dark", "--toggle-theme"],
        &["termonet", "--wizard", "-a"],
        &["termonet", "-i", "--theme", "dark"],
        &["termonet", "--init", "--toggle-theme"],
        &["termonet", "--wizard", "--save"],
        &["termonet", "--save"],
        &["termonet", "-a", "--save"],
        &["termonet", "-w", "a.png", "--variant", "vibrant", "--save"],
        &[
            "termonet",
            "-c",
            "#112233",
            "--variant",
            "vibrant",
            "--save",
        ],
        // Category A: standalone actions
        &["termonet", "--debug-wallpaper", "-a"],
        &["termonet", "--list-presets", "-a"],
        &["termonet", "--list-presets", "--list-rules"],
        &["termonet", "--list-presets", "--save"],
        &["termonet", "--list-rules", "--variant", "vibrant"],
        // Category D: engine tuning vs named preset
        &["termonet", "--preset", "nord", "--variant", "vibrant"],
        &["termonet", "--preset", "nord", "--contrast", "0.5"],
    ] {
        let args = owned_args(bad);
        assert!(
            parse_cli_args(&args).is_err(),
            "Expected conflict error for {bad:?}"
        );
    }
}

#[test]
fn test_parse_allows_preset_clear_with_engine_flags_and_save() {
    let args1 = owned_args(&[
        "termonet",
        "--preset",
        "none",
        "--variant",
        "vibrant",
        "--contrast",
        "0.5",
        "--save",
    ]);
    match parse_cli_args(&args1).unwrap() {
        CliAction::Run { cli_args, .. } => {
            assert_eq!(cli_args.preset, Some(PresetArg::Clear));
            assert_eq!(cli_args.variant, Some(crate::core::SchemeVariant::Vibrant));
            assert_eq!(cli_args.contrast, Some(0.5));
            assert!(cli_args.save);
            assert!(!cli_args.apply);
        }
        other => panic!("Expected CliAction::Run, got: {other:?}"),
    }

    let args2 = owned_args(&[
        "termonet",
        "--preset",
        "off",
        "--variant",
        "expressive",
        "-a",
        "--save",
    ]);
    match parse_cli_args(&args2).unwrap() {
        CliAction::Run { cli_args, .. } => {
            assert_eq!(cli_args.preset, Some(PresetArg::Clear));
            assert_eq!(
                cli_args.variant,
                Some(crate::core::SchemeVariant::Expressive)
            );
            assert!(cli_args.apply);
            assert!(cli_args.save);
        }
        other => panic!("Expected CliAction::Run, got: {other:?}"),
    }

    let args3 = owned_args(&["termonet", "--theme", "dark", "--save"]);
    match parse_cli_args(&args3).unwrap() {
        CliAction::Run { cli_args, .. } => {
            assert_eq!(cli_args.theme.as_deref(), Some("dark"));
            assert!(cli_args.apply);
            assert!(cli_args.save);
        }
        other => panic!("Expected CliAction::Run, got: {other:?}"),
    }
}

#[test]
fn test_help_output_documents_block_b_options() {
    let help = format_help_string(Language::En);
    assert!(help.contains("Color Engine & Presets:"));
    assert!(help.contains("--variant"));
    assert!(help.contains("--contrast"));
    assert!(help.contains("--preset"));
    assert!(help.contains("--list-presets"));
    assert!(help.contains("--save"));
    #[cfg(not(feature = "images"))]
    assert!(help.contains("requires -c/--color or --preset <NAME>"));
}

#[test]
fn test_parse_rejects_unused_modifiers_on_incompatible_actions() {
    for bad in [
        &["termonet", "--list-presets", "-y"][..],
        &["termonet", "--list-presets", "-f"],
        &["termonet", "--list-rules", "--no-backup"],
        &["termonet", "--sync-repos", "-f"],
        &["termonet", "--sync-repos", "--backup"],
        &["termonet", "--debug-wallpaper", "-y"],
        &["termonet", "--remove-rule", "kitty", "--no-backup"],
        &["termonet", "--remove-rule", "kitty", "-f"],
        &["termonet", "--update-rules", "-y"],
        &["termonet", "-a", "-y"],
        &["termonet", "-f"],
    ] {
        let args = owned_args(bad);
        assert!(
            parse_cli_args(&args).is_err(),
            "Expected unused modifier rejection for {bad:?}"
        );
    }
}

#[test]
fn test_cli_parser_and_runner_errors_localize_in_ru_and_en() {
    crate::i18n::with_language(Language::Ru, || {
        let unknown = parse_cli_args(&owned_args(&["termonet", "--bogus"]))
            .expect_err("Expected unknown option error");
        assert!(
            unknown.to_string().contains("Неизвестная опция"),
            "Expected Russian unknown option error, got: {unknown}"
        );

        let conflict = parse_cli_args(&owned_args(&["termonet", "--backup", "--no-backup"]))
            .expect_err("Expected backup conflict error");
        assert!(
            conflict.to_string().contains("нельзя комбинировать"),
            "Expected Russian backup conflict error, got: {conflict}"
        );

        let contrast = parse_cli_args(&owned_args(&["termonet", "--contrast", "abc"]))
            .expect_err("Expected invalid contrast error");
        assert!(
            contrast
                .to_string()
                .contains("Некорректный уровень контраста"),
            "Expected Russian invalid contrast error, got: {contrast}"
        );
    });

    crate::i18n::with_language(Language::En, || {
        let unknown = parse_cli_args(&owned_args(&["termonet", "--bogus"]))
            .expect_err("Expected unknown option error");
        assert!(
            unknown.to_string().contains("Unknown option"),
            "Expected English unknown option error, got: {unknown}"
        );

        let conflict = parse_cli_args(&owned_args(&["termonet", "--backup", "--no-backup"]))
            .expect_err("Expected backup conflict error");
        assert!(
            conflict.to_string().contains("cannot be combined"),
            "Expected English backup conflict error, got: {conflict}"
        );

        let contrast = parse_cli_args(&owned_args(&["termonet", "--contrast", "abc"]))
            .expect_err("Expected invalid contrast error");
        assert!(
            contrast.to_string().contains("Invalid contrast level"),
            "Expected English invalid contrast error, got: {contrast}"
        );
    });
}

#[test]
fn test_parse_and_extract_lang_flag() {
    // Space-separated and inline forms (case-insensitive)
    match parse_cli_args(&owned_args(&["termonet", "--lang", "ru"])).unwrap() {
        CliAction::Run { cli_args, .. } => {
            assert_eq!(cli_args.lang, Some(Language::Ru));
            assert!(!cli_args.save);
        }
        other => panic!("Expected CliAction::Run, got: {other:?}"),
    }
    match parse_cli_args(&owned_args(&["termonet", "--lang=en"])).unwrap() {
        CliAction::Run { cli_args, .. } => {
            assert_eq!(cli_args.lang, Some(Language::En));
        }
        other => panic!("Expected CliAction::Run, got: {other:?}"),
    }
    match parse_cli_args(&owned_args(&["termonet", "--lang=RU", "--save"])).unwrap() {
        CliAction::Run { cli_args, .. } => {
            assert_eq!(cli_args.lang, Some(Language::Ru));
            assert!(cli_args.save);
        }
        other => panic!("Expected CliAction::Run, got: {other:?}"),
    }

    // Works globally with --help, --list-rules, --list-presets, --install, and --apply
    assert_eq!(
        parse_cli_args(&owned_args(&["termonet", "--lang", "en", "--help"])).unwrap(),
        CliAction::Help
    );
    assert_eq!(
        parse_cli_args(&owned_args(&["termonet", "--lang", "ru", "--list-rules"])).unwrap(),
        CliAction::ListRules
    );
    assert_eq!(
        parse_cli_args(&owned_args(&["termonet", "--lang=ru", "--list-presets"])).unwrap(),
        CliAction::ListPresets
    );
    assert!(matches!(
        parse_cli_args(&owned_args(&[
            "termonet",
            "--lang",
            "en",
            "--install",
            "kitty"
        ]))
        .unwrap(),
        CliAction::Install { .. }
    ));
    match parse_cli_args(&owned_args(&["termonet", "--lang", "ru", "-a"])).unwrap() {
        CliAction::Run { cli_args, .. } => {
            assert_eq!(cli_args.lang, Some(Language::Ru));
            assert!(cli_args.apply);
        }
        other => panic!("Expected CliAction::Run, got: {other:?}"),
    }

    // Pre-scan helper: last valid wins, respects `--`, skips value-taking flags
    assert_eq!(
        extract_cli_lang_override(&owned_args(&["termonet", "--help", "--lang", "ru"])),
        Some(Language::Ru)
    );
    assert_eq!(
        extract_cli_lang_override(&owned_args(&["termonet", "--lang", "ru", "--lang=EN"])),
        Some(Language::En)
    );
    assert_eq!(
        extract_cli_lang_override(&owned_args(&["termonet", "--", "--lang", "ru"])),
        None
    );
    assert_eq!(
        extract_cli_lang_override(&owned_args(&["termonet", "-w", "--lang", "ru"])),
        None
    );
    assert_eq!(
        extract_cli_lang_override(&owned_args(&["termonet", "--lang", "fr"])),
        None
    );
    assert_eq!(
        extract_cli_lang_override(&owned_args(&["termonet", "--lang"])),
        None
    );

    // Help output documents --lang <en|ru> in both languages
    assert!(format_help_string(Language::En).contains("--lang <en|ru>"));
    assert!(format_help_string(Language::Ru).contains("--lang <en|ru>"));

    // Invalid and missing values return localized errors
    crate::i18n::with_language(Language::Ru, || {
        let missing = parse_cli_args(&owned_args(&["termonet", "--lang"]))
            .expect_err("Expected missing lang error");
        assert!(
            missing.to_string().contains("Не указан код языка"),
            "Expected Russian missing lang error, got: {missing}"
        );
        let flag_as_val = parse_cli_args(&owned_args(&["termonet", "--lang", "--apply"]))
            .expect_err("Expected missing lang error before flag");
        assert!(
            flag_as_val.to_string().contains("Не указан код языка"),
            "Expected Russian missing lang error, got: {flag_as_val}"
        );
        let invalid = parse_cli_args(&owned_args(&["termonet", "--lang", "fr"]))
            .expect_err("Expected invalid lang error");
        assert!(
            invalid.to_string().contains("Некорректный язык 'fr'"),
            "Expected Russian invalid lang error, got: {invalid}"
        );
        let empty = parse_cli_args(&owned_args(&["termonet", "--lang="]))
            .expect_err("Expected empty inline lang error");
        assert!(
            empty.to_string().contains("Не указан код языка"),
            "Expected Russian missing lang error for empty inline, got: {empty}"
        );
    });
    crate::i18n::with_language(Language::En, || {
        let missing = parse_cli_args(&owned_args(&["termonet", "--lang"]))
            .expect_err("Expected missing lang error");
        assert!(
            missing.to_string().contains("Missing language code"),
            "Expected English missing lang error, got: {missing}"
        );
        let invalid = parse_cli_args(&owned_args(&["termonet", "--lang", "fr"]))
            .expect_err("Expected invalid lang error");
        assert!(
            invalid.to_string().contains("Invalid language 'fr'"),
            "Expected English invalid lang error, got: {invalid}"
        );
    });
}
