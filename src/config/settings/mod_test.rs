use super::*;
use crate::core::HolidayId;

#[test]
fn test_config_serialization_roundtrip() {
    let config = AppConfig::default();
    let serialized = ::toml::to_string_pretty(&config).expect("Serialize to TOML");
    let parsed: AppConfig = ::toml::from_str(&serialized).expect("Deserialize from TOML");
    assert_eq!(config, parsed);
}

#[test]
fn test_commented_toml_roundtrip() {
    let config = AppConfig {
        language: Language::En,
        tui_theme: TuiTheme::Dark,
        tui_style: TuiStyle::Expressive,
        font_mode: FontMode::Pixel,
        holiday_mode: HolidayMode::Auto,
        display_server: DisplayServer::Wayland,
        wallpaper_backend: WallpaperBackend::Swww,
        primary_monitor: Some("DP-1".to_string()),
        manual_wallpaper_path: Some("/home/user/bg.png".to_string()),
        enabled_programs: vec!["kitty".into(), "rofi".into()],
        create_backups: false,
        auto_update_rules: true,
        scheme_variant: SchemeVariant::Content,
        contrast_level: 0.0,
        preset: None,
    };

    let commented = config.to_commented_toml();
    assert!(commented.contains("# [General & Interface]"));
    assert!(commented.contains("# [Wallpaper Engine]"));
    assert!(commented.contains("primary_monitor = \"DP-1\""));

    let parsed: AppConfig = ::toml::from_str(&commented).expect("Deserialize commented TOML");
    assert_eq!(config, parsed);
}

#[test]
fn test_config_save_and_load_from_path() {
    let temp_dir = std::env::temp_dir().join(format!("termonet_test_cfg_{}", std::process::id()));
    let test_file = temp_dir.join("sub").join("test_config.toml");

    let config = AppConfig {
        language: Language::En,
        tui_theme: TuiTheme::Light,
        font_mode: FontMode::Standard,
        wallpaper_backend: WallpaperBackend::Hyprpaper,
        enabled_programs: vec!["kitty".into(), "waybar".into()],
        ..Default::default()
    };

    config.save_to_path(&test_file).expect("Save to test path");
    assert!(test_file.exists());

    let loaded = AppConfig::load_from_path(&test_file).expect("Load from test path");
    assert_eq!(loaded, config);

    // Cleanup
    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_partial_config_fallback() {
    let minimal_toml = r#"
        language = "en"
        tui_theme = "light"
    "#;
    let parsed: AppConfig = ::toml::from_str(minimal_toml).expect("Deserialize partial");
    assert_eq!(parsed.language, Language::En);
    assert_eq!(parsed.tui_theme, TuiTheme::Light);
    assert_eq!(parsed.font_mode, FontMode::Pixel);
    assert_eq!(parsed.display_server, DisplayServer::Wayland);
    assert!(!parsed.create_backups);
}

#[test]
fn test_config_migration_on_outdated_schema() {
    let legacy_v1_toml = r#"
# Termonet Configuration
language = "en"
tui_theme = "light"
font_mode = "standard"
display_server = "wayland"
wallpaper_backend = "hyprpaper"
# Available built-in targets:
#   "alacritty" - Alacritty terminal
enabled_programs = [
    "kitty",
    "waybar"
]
"#;
    assert!(AppConfig::needs_migration(legacy_v1_toml));

    let parsed: AppConfig = ::toml::from_str(legacy_v1_toml).expect("parse legacy config");
    assert_eq!(parsed.language, Language::En);
    assert_eq!(parsed.tui_theme, TuiTheme::Light);
    assert!(!parsed.create_backups);

    let upgraded = parsed.to_commented_toml();
    assert!(upgraded.contains("Schema Version: 7"));
    assert!(upgraded.contains("create_backups = false"));
    assert!(upgraded.contains("auto_update_rules = true"));
    assert!(!upgraded.contains("alacritty"));
    assert!(!AppConfig::needs_migration(&upgraded));
}

#[test]
fn test_stress_corrupted_config_parsing() {
    let massive_garbage = "[termonet]\n".repeat(1_000);
    let strictly_invalid_configs: Vec<&str> = vec![
        "This is totally invalid TOML ][ ][ #$@!",
        "language = \"klingon\"\ntui_theme = 99999",
        "wallpaper_backend = \"hyper-quantum-daemon\"",
        "enabled_programs = 42",
        "display_server = true",
        &massive_garbage,
    ];

    for cfg_str in strictly_invalid_configs {
        let res = ::toml::from_str::<AppConfig>(cfg_str);
        assert!(
            res.is_err(),
            "Corrupted configuration must fail deserialization: {cfg_str}"
        );
    }

    // An empty config string must safely parse and provide default values for missing fields
    let empty_res = ::toml::from_str::<AppConfig>("");
    assert!(empty_res.is_ok());
    let empty_config = empty_res.unwrap();
    assert_eq!(empty_config.language, Language::default());
    assert_eq!(empty_config.tui_theme, TuiTheme::default());
    assert_eq!(
        empty_config.enabled_programs,
        AppConfig::default().enabled_programs
    );

    // Explicit empty enabled_programs = [] must remain empty
    let explicit_empty: AppConfig = ::toml::from_str("enabled_programs = []").unwrap();
    assert!(explicit_empty.enabled_programs.is_empty());
}

#[test]
fn test_commented_toml_escapes_special_chars() {
    let config = AppConfig {
        primary_monitor: Some(r#"DP-"1"\main"#.to_string()),
        manual_wallpaper_path: Some(r#"/home/user/My "Walls"\bg.png"#.to_string()),
        enabled_programs: vec![r#"my"app"#.to_string(), r#"path\app"#.to_string()],
        ..Default::default()
    };

    let commented = config.to_commented_toml();
    let parsed: AppConfig =
        ::toml::from_str(&commented).expect("Escaped commented TOML must parse cleanly");
    assert_eq!(parsed, config);
}

#[test]
fn test_custom_minimal_config_not_overwritten_by_migration() {
    let minimal_custom = "language = \"en\"\ntui_theme = \"light\"\n";
    assert!(!AppConfig::needs_migration(minimal_custom));
}

#[test]
fn test_config_v3_defaults_have_empty_programs_and_auto_update_enabled() {
    let config = AppConfig::default();
    assert!(config.enabled_programs.is_empty());
    assert!(config.auto_update_rules);
    let commented = config.to_commented_toml();
    assert!(commented.contains("Schema Version: 7"));
    assert!(commented.contains("auto_update_rules = true"));
}

#[test]
fn test_config_v2_migration_preserves_enabled_programs_and_adds_auto_update() {
    let v2_toml = r#"
# Termonet Configuration
# Schema Version: 2
language = "ru"
tui_theme = "dark"
font_mode = "pixel"
display_server = "wayland"
wallpaper_backend = "auto"
enabled_programs = [
    "kitty",
    "waybar"
]
create_backups = true
"#;
    assert!(AppConfig::needs_migration(v2_toml));
    let parsed: AppConfig = ::toml::from_str(v2_toml).expect("parse v2 config");
    assert_eq!(parsed.enabled_programs, vec!["kitty", "waybar"]);
    assert!(parsed.auto_update_rules);
    assert!(parsed.create_backups);

    let upgraded = parsed.to_commented_toml();
    assert!(upgraded.contains("Schema Version: 7"));
    assert!(upgraded.contains("auto_update_rules = true"));
    assert!(!AppConfig::needs_migration(&upgraded));

    let temp_path = std::env::temp_dir().join(format!(
        "termonet_cfg_v2_migrated_{}.toml",
        std::process::id()
    ));
    parsed.save_to_path(&temp_path).unwrap();
    let saved_text = std::fs::read_to_string(&temp_path).unwrap();
    assert!(!AppConfig::needs_migration(&saved_text));
    let _ = std::fs::remove_file(&temp_path);
}

#[test]
fn test_config_parses_all_backends_under_any_features() {
    for (backend_str, expected) in [
        ("swww", WallpaperBackend::Swww),
        ("mpvpaper", WallpaperBackend::Mpvpaper),
        ("kde", WallpaperBackend::Kde),
        ("feh", WallpaperBackend::Feh),
        ("auto", WallpaperBackend::Auto),
        ("manual", WallpaperBackend::Manual),
    ] {
        let raw = format!("display_server = \"x11\"\nwallpaper_backend = \"{backend_str}\"\n");
        let parsed: Result<AppConfig> = ::toml::from_str(&raw).map_err(TermonetError::from);
        assert!(
            parsed.is_ok(),
            "Expected config with wallpaper_backend = {backend_str} to parse"
        );
        let cfg = parsed.unwrap();
        assert_eq!(cfg.display_server, DisplayServer::X11);
        assert_eq!(cfg.wallpaper_backend, expected);
    }
}

#[test]
fn test_supported_backends_matches_compiled_features() {
    let backends = DisplayServer::Wayland.supported_backends();
    assert_eq!(
        backends.contains(&WallpaperBackend::Swww),
        cfg!(feature = "wayland")
    );
    assert_eq!(
        backends.contains(&WallpaperBackend::Mpvpaper),
        cfg!(feature = "wayland")
    );
    assert_eq!(
        backends.contains(&WallpaperBackend::Gnome),
        cfg!(feature = "de")
    );
    assert_eq!(
        backends.contains(&WallpaperBackend::Kde),
        cfg!(feature = "de")
    );
    assert_eq!(
        backends.contains(&WallpaperBackend::Auto),
        cfg!(feature = "wallpaper")
    );
    assert_eq!(
        backends.contains(&WallpaperBackend::Manual),
        cfg!(feature = "images")
    );

    let x11_backends = DisplayServer::X11.supported_backends();
    assert_eq!(
        x11_backends.contains(&WallpaperBackend::Feh),
        cfg!(feature = "x11")
    );
    assert_eq!(
        x11_backends.contains(&WallpaperBackend::Nitrogen),
        cfg!(feature = "x11")
    );
    assert_eq!(
        x11_backends.contains(&WallpaperBackend::Gnome),
        cfg!(feature = "de")
    );
    assert_eq!(
        x11_backends.contains(&WallpaperBackend::Kde),
        cfg!(feature = "de")
    );
    assert_eq!(
        x11_backends.contains(&WallpaperBackend::Auto),
        cfg!(feature = "wallpaper")
    );
    assert_eq!(
        x11_backends.contains(&WallpaperBackend::Manual),
        cfg!(feature = "images")
    );
    for wayland_only in [
        WallpaperBackend::Swww,
        WallpaperBackend::Hyprpaper,
        WallpaperBackend::Awww,
        WallpaperBackend::Wpaperd,
        WallpaperBackend::Swaybg,
        WallpaperBackend::Mpvpaper,
    ] {
        assert!(
            !x11_backends.contains(&wayland_only),
            "X11 backends should not include Wayland backend {wayland_only:?}"
        );
    }
}

#[test]
fn test_needs_migration_checks_only_header_and_preserves_minimal_config() {
    let minimal_with_body_comment =
        "language = \"en\"\n# Termonet Configuration mentioned in body\n";
    assert!(!AppConfig::needs_migration(minimal_with_body_comment));

    let minimal_with_legacy_text = "language = \"en\"\n# \"alacritty\" - Alacritty terminal note\n";
    assert!(!AppConfig::needs_migration(minimal_with_legacy_text));

    let v7_header = "# ==============================================================================\n# Termonet Configuration\n# Path: ~/.config/termonet/config.toml\n# Schema Version: 7\n# ==============================================================================\nlanguage = \"en\"\n";
    assert!(!AppConfig::needs_migration(v7_header));

    let v6_header = "# ==============================================================================\n# Termonet Configuration\n# Path: ~/.config/termonet/config.toml\n# Schema Version: 6\n# ==============================================================================\nlanguage = \"en\"\n";
    assert!(AppConfig::needs_migration(v6_header));

    let v5_header = "# ==============================================================================\n# Termonet Configuration\n# Path: ~/.config/termonet/config.toml\n# Schema Version: 5\n# ==============================================================================\nlanguage = \"en\"\n";
    assert!(AppConfig::needs_migration(v5_header));

    let v4_header = "# ==============================================================================\n# Termonet Configuration\n# Path: ~/.config/termonet/config.toml\n# Schema Version: 4\n# ==============================================================================\nlanguage = \"en\"\n";
    assert!(AppConfig::needs_migration(v4_header));

    let v3_header = "# ==============================================================================\n# Termonet Configuration\n# Path: ~/.config/termonet/config.toml\n# Schema Version: 3\n# ==============================================================================\nlanguage = \"en\"\n";
    assert!(AppConfig::needs_migration(v3_header));

    let v2_header = "# ==============================================================================\n# Termonet Configuration\n# Schema Version: 2\n";
    assert!(AppConfig::needs_migration(v2_header));
}

#[test]
fn test_config_v4_roundtrip_and_v3_migration() {
    let v3_toml = r#"
# ==============================================================================
# Termonet Configuration
# Schema Version: 3
# ==============================================================================
language = "en"
tui_theme = "light"
font_mode = "standard"
display_server = "wayland"
wallpaper_backend = "swww"
enabled_programs = [
    "kitty",
    "waybar"
]
auto_update_rules = false
create_backups = true
"#;
    assert!(AppConfig::needs_migration(v3_toml));

    let parsed: AppConfig = ::toml::from_str(v3_toml).expect("parse v3 config");
    assert_eq!(parsed.language, Language::En);
    assert_eq!(parsed.tui_theme, TuiTheme::Light);
    assert_eq!(parsed.enabled_programs, vec!["kitty", "waybar"]);
    assert!(!parsed.auto_update_rules);
    assert!(parsed.create_backups);
    assert_eq!(parsed.scheme_variant, SchemeVariant::Content);
    assert_eq!(parsed.contrast_level, 0.0);
    assert_eq!(parsed.preset, None);

    let upgraded = parsed.to_commented_toml();
    assert!(upgraded.contains("Schema Version: 7"));
    assert!(upgraded.contains("# [Color Engine & Presets]"));
    assert!(upgraded.contains("scheme_variant = \"content\""));
    assert!(upgraded.contains("contrast_level = 0.0"));
    assert!(upgraded.contains("# preset = \"catppuccin\""));
    assert!(!AppConfig::needs_migration(&upgraded));

    let custom = AppConfig {
        scheme_variant: SchemeVariant::Vibrant,
        contrast_level: -0.25,
        preset: Some("nord".to_string()),
        ..Default::default()
    };
    let custom_toml = custom.to_commented_toml();
    assert!(custom_toml.contains("scheme_variant = \"vibrant\""));
    assert!(custom_toml.contains("contrast_level = -0.25"));
    assert!(custom_toml.contains("preset = \"nord\""));

    let reparsed: AppConfig =
        ::toml::from_str(&custom_toml).expect("deserialize v4 commented TOML");
    assert_eq!(reparsed, custom);
}

#[test]
fn test_config_validation_rejects_bad_contrast_and_traversal_preset_and_normalizes_clear() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_cfg_validate_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    for (name, content) in [
        ("bad_high.toml", "contrast_level = 1.5\n"),
        ("bad_low.toml", "contrast_level = -1.5\n"),
        ("bad_nan.toml", "contrast_level = nan\n"),
        ("bad_inf.toml", "contrast_level = inf\n"),
        ("bad_traversal.toml", "preset = \"../bad\"\n"),
        ("bad_slash.toml", "preset = \"a/b\"\n"),
    ] {
        let p = temp_dir.join(name);
        std::fs::write(&p, content).unwrap();
        let res = AppConfig::load_from_path(&p);
        assert!(
            res.is_err(),
            "Expected validation error for {name} ({content:?})"
        );
    }

    for (name, content) in [
        (
            "clear_none.toml",
            "preset = \"none\"\ncontrast_level = -0.0\n",
        ),
        ("clear_off.toml", "preset = \" OFF \"\n"),
        ("clear_empty.toml", "preset = \"   \"\n"),
    ] {
        let p = temp_dir.join(name);
        std::fs::write(&p, content).unwrap();
        let loaded = AppConfig::load_from_path(&p).expect("clear preset should load");
        assert_eq!(loaded.preset, None, "Expected None preset for {name}");
        assert!(
            !loaded.contrast_level.is_sign_negative(),
            "Expected normalized +0.0 contrast for {name}"
        );
    }

    let norm_path = temp_dir.join("norm_preset.toml");
    std::fs::write(&norm_path, "preset = \"  Nord  \"\n").unwrap();
    let loaded = AppConfig::load_from_path(&norm_path).expect("valid preset should load");
    assert_eq!(loaded.preset.as_deref(), Some("nord"));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_parse_dbus_color_scheme_tokens() {
    assert_eq!(parse_dbus_color_scheme("  variant       uint32 10\n"), None);
    assert_eq!(parse_dbus_color_scheme("  variant       uint32 20\n"), None);
    assert_eq!(
        parse_dbus_color_scheme("  variant       uint32 2\n"),
        Some(false)
    );
    assert_eq!(
        parse_dbus_color_scheme("  variant       uint32 1\n"),
        Some(true)
    );
    assert_eq!(parse_dbus_color_scheme("uint32 1"), Some(true));
    assert_eq!(parse_dbus_color_scheme("uint32"), None);
}

#[cfg(unix)]
#[test]
fn test_load_migration_tolerates_read_only_config_file() {
    use std::os::unix::fs::PermissionsExt;

    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_ro_migration_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let cfg_path = temp_dir.join("config.toml");
    let v3_toml = "# ==============================================================================\n# Termonet Configuration\n# Schema Version: 3\n# ==============================================================================\nlanguage = \"en\"\ntui_theme = \"light\"\n";
    assert!(AppConfig::needs_migration(v3_toml));
    std::fs::write(&cfg_path, v3_toml).unwrap();

    std::fs::set_permissions(&cfg_path, std::fs::Permissions::from_mode(0o444)).unwrap();
    std::fs::set_permissions(&temp_dir, std::fs::Permissions::from_mode(0o555)).unwrap();

    let loaded = AppConfig::load_with_migration_from_path(&cfg_path);

    // Restore writable permissions before assertions and cleanup.
    let _ = std::fs::set_permissions(&temp_dir, std::fs::Permissions::from_mode(0o755));
    let _ = std::fs::set_permissions(&cfg_path, std::fs::Permissions::from_mode(0o644));

    let cfg = loaded
        .expect("Read-only migration failure should be tolerated")
        .expect("Config file exists");
    assert_eq!(cfg.language, Language::En);
    assert_eq!(cfg.tui_theme, TuiTheme::Light);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_holiday_mode_toml_roundtrip_and_invalid_value() {
    for (raw, expected) in [
        ("auto", HolidayMode::Auto),
        ("off", HolidayMode::Off),
        ("none", HolidayMode::Off),
        ("new-year", HolidayMode::Forced(HolidayId::NewYear)),
        ("NEW_YEAR", HolidayMode::Forced(HolidayId::NewYear)),
    ] {
        let cfg: AppConfig = ::toml::from_str(&format!("holiday_mode = \"{raw}\""))
            .expect("holiday_mode must deserialize");
        assert_eq!(cfg.holiday_mode, expected);
    }

    let forced = AppConfig {
        holiday_mode: HolidayMode::Forced(HolidayId::NewYear),
        ..Default::default()
    };
    let toml_text = forced.to_commented_toml();
    assert!(toml_text.contains("holiday_mode = \"new-year\""));
    let reparsed: AppConfig = ::toml::from_str(&toml_text).expect("round-trip TOML");
    assert_eq!(
        reparsed.holiday_mode,
        HolidayMode::Forced(HolidayId::NewYear)
    );

    let err = ::toml::from_str::<AppConfig>("holiday_mode = \"halloween-party\"")
        .expect_err("invalid holiday_mode must fail");
    assert!(err.to_string().contains("unknown holiday_mode"));
}

#[test]
fn test_v4_config_migrates_to_v5_preserving_settings_and_defaulting_holiday_mode() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_v4_to_v5_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let cfg_path = temp_dir.join("config.toml");

    let v4_toml = r#"# ==============================================================================
# Termonet Configuration
# Schema Version: 4
# ==============================================================================
language = "en"
tui_theme = "light"
font_mode = "standard"
scheme_variant = "vibrant"
contrast_level = 0.5
preset = "nord"
enabled_programs = ["kitty"]
create_backups = true
"#;
    assert!(AppConfig::needs_migration(v4_toml));
    std::fs::write(&cfg_path, v4_toml).unwrap();

    let migrated = AppConfig::load_with_migration_from_path(&cfg_path)
        .expect("load v4 config")
        .expect("config exists");
    assert_eq!(migrated.language, Language::En);
    assert_eq!(migrated.tui_theme, TuiTheme::Light);
    assert_eq!(migrated.scheme_variant, SchemeVariant::Vibrant);
    assert_eq!(migrated.preset.as_deref(), Some("nord"));
    assert_eq!(migrated.holiday_mode, HolidayMode::Auto);

    let disk_text = std::fs::read_to_string(&cfg_path).unwrap();
    assert!(disk_text.contains("# Schema Version: 7"));
    assert!(disk_text.contains("holiday_mode = \"auto\""));
    assert!(!AppConfig::needs_migration(&disk_text));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_v5_config_migrates_to_v6_and_supports_mpvpaper_roundtrip() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_v5_to_v6_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let cfg_path = temp_dir.join("config.toml");

    let v5_toml = r#"# ==============================================================================
# Termonet Configuration
# Schema Version: 5
# ==============================================================================
language = "ru"
display_server = "wayland"
wallpaper_backend = "mpvpaper"
holiday_mode = "auto"
"#;
    assert!(AppConfig::needs_migration(v5_toml));
    std::fs::write(&cfg_path, v5_toml).unwrap();

    let migrated = AppConfig::load_with_migration_from_path(&cfg_path)
        .expect("load v5 config")
        .expect("config exists");
    assert_eq!(migrated.language, Language::Ru);
    assert_eq!(migrated.wallpaper_backend, WallpaperBackend::Mpvpaper);

    let disk_text = std::fs::read_to_string(&cfg_path).unwrap();
    assert!(disk_text.contains("# Schema Version: 7"));
    assert!(disk_text.contains("wallpaper_backend = \"mpvpaper\""));
    assert!(!AppConfig::needs_migration(&disk_text));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_v6_config_migrates_to_v7_and_supports_tui_style_roundtrip() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_v6_to_v7_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let cfg_path = temp_dir.join("config.toml");

    let v6_toml = r#"# ==============================================================================
# Termonet Configuration
# Schema Version: 6
# ==============================================================================
language = "en"
tui_theme = "dark"
wallpaper_backend = "auto"
"#;
    assert!(AppConfig::needs_migration(v6_toml));
    std::fs::write(&cfg_path, v6_toml).unwrap();

    let migrated = AppConfig::load_with_migration_from_path(&cfg_path)
        .expect("load v6 config")
        .expect("config exists");
    assert_eq!(migrated.tui_style, TuiStyle::Expressive);

    let disk_text = std::fs::read_to_string(&cfg_path).unwrap();
    assert!(disk_text.contains("# Schema Version: 7"));
    assert!(disk_text.contains("tui_style = \"expressive\""));
    assert!(!AppConfig::needs_migration(&disk_text));

    let classic = AppConfig {
        tui_style: TuiStyle::Classic,
        ..migrated
    };
    classic.save_to_path(&cfg_path).unwrap();
    let reloaded = AppConfig::load_from_path(&cfg_path).unwrap();
    assert_eq!(reloaded.tui_style, TuiStyle::Classic);

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_invalid_tui_style_toml_rejected() {
    let err = ::toml::from_str::<AppConfig>("tui_style = \"neon\"");
    assert!(err.is_err(), "unknown tui_style variant must fail parsing");
}
