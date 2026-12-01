//! Headless CLI execution, argument parsing, and registry CLI commands.

pub mod parser;
#[cfg(test)]
mod parser_tests;
#[cfg(feature = "registry")]
pub mod registry_cmd;

pub use crate::config::AppStateCache;
#[cfg(feature = "registry")]
pub use parser::current_epoch_secs;
#[cfg(any(feature = "registry", test))]
pub use parser::should_run_weekly_auto_update;
pub use parser::{
    CliAction, apply_backup_flags, format_help_string, format_version_string, parse_cli_args,
    print_help,
};
#[cfg(feature = "registry")]
pub use registry_cmd::{
    execute_install_with_io, execute_remove_rule_with_io, handle_list_rules, handle_sync_repos,
    handle_update_rules,
};
use std::path::PathBuf;

/// Command line execution arguments.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CliArgs {
    pub apply: bool,
    pub force: bool,
    pub wallpaper: Option<String>,
    pub color: Option<String>,
    pub toggle_theme: bool,
    pub theme: Option<String>,
    pub no_backup: bool,
    pub backup: bool,
}

/// Resolves the configured wallpaper path when `-w/--wallpaper` is not explicitly provided.
#[cfg(feature = "images")]
fn resolve_configured_wallpaper(
    config: &crate::config::AppConfig,
) -> crate::error::Result<PathBuf> {
    #[cfg(feature = "wallpaper")]
    {
        crate::wallpaper::get_current_wallpaper(
            &config.wallpaper_backend,
            config.manual_wallpaper_path.as_deref(),
            config.primary_monitor.as_deref(),
        )
    }
    #[cfg(not(feature = "wallpaper"))]
    {
        match config.wallpaper_backend {
            crate::config::WallpaperBackend::Manual => {
                let raw = config.manual_wallpaper_path.as_deref().ok_or_else(|| {
                    crate::error::TermonetError::WallpaperNotFound(
                        "Manual wallpaper path not specified in configuration".into(),
                    )
                })?;
                let expanded = crate::config::paths::AppPaths::expand_tilde(raw);
                if expanded.exists() {
                    Ok(expanded)
                } else {
                    Err(crate::error::TermonetError::WallpaperNotFound(format!(
                        "Manual wallpaper file not found: {}",
                        expanded.display()
                    )))
                }
            }
            _ => Err(crate::error::TermonetError::Config(
                "Wallpaper auto-detection requires the 'wallpaper' feature to be enabled (pass -w <PATH> or set wallpaper_backend = \"manual\")"
                    .to_string(),
            )),
        }
    }
}

/// Executes headless apply without TUI if `--apply`, `--toggle-theme`, or `--theme` is passed.
/// Returns `Ok(true)` if headless mode was executed, `Ok(false)` if interactive TUI should proceed.
pub fn run_cli_mode(args: &CliArgs) -> crate::error::Result<bool> {
    let config = crate::config::AppConfig::load()?.unwrap_or_default();
    run_cli_mode_with_context(args, config, None, None, None)
}

fn persist_cli_config(
    theme_modified: bool,
    config: &crate::config::AppConfig,
    custom_config_file: Option<&std::path::Path>,
) -> crate::error::Result<()> {
    if !theme_modified {
        return Ok(());
    }
    if let Some(cfg_path) = custom_config_file {
        config.save_to_path(cfg_path)?;
    } else {
        config.save()?;
    }
    Ok(())
}

fn lock_state_file(state_path: &std::path::Path) -> crate::error::Result<std::fs::File> {
    let lock_path = state_path.with_extension("toml.lock");
    if let Some(parent) = lock_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock_path)?;
    let start = std::time::Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(std::fs::TryLockError::WouldBlock)
                if start.elapsed() < std::time::Duration::from_secs(5) =>
            {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            Err(err) => {
                return Err(crate::error::TermonetError::Config(format!(
                    "Failed locking state cache '{}': {err}",
                    lock_path.display()
                )));
            }
        }
    }
}

/// Headless execution with configurable context (useful for testing and embedding).
pub fn run_cli_mode_with_context(
    args: &CliArgs,
    config: crate::config::AppConfig,
    custom_rules: Option<Vec<crate::template::ProgramRule>>,
    custom_state_file: Option<&std::path::Path>,
    custom_config_file: Option<&std::path::Path>,
) -> crate::error::Result<bool> {
    run_cli_mode_with_full_context(
        args,
        config,
        custom_rules,
        custom_state_file,
        custom_config_file,
        None,
    )
}

/// Headless execution with configurable rules, state, config, and templates directory overrides.
pub fn run_cli_mode_with_full_context(
    args: &CliArgs,
    mut config: crate::config::AppConfig,
    custom_rules: Option<Vec<crate::template::ProgramRule>>,
    custom_state_file: Option<&std::path::Path>,
    custom_config_file: Option<&std::path::Path>,
    custom_templates_dir: Option<&std::path::Path>,
) -> crate::error::Result<bool> {
    if !args.apply && !args.toggle_theme && args.theme.is_none() {
        return Ok(false);
    }

    if args.no_backup && args.backup {
        return Err(crate::error::TermonetError::Config(
            "Options '--backup' and '--no-backup' cannot be combined".to_string(),
        ));
    }

    if args.no_backup {
        config.create_backups = false;
    } else if args.backup {
        config.create_backups = true;
    }

    let state_path_owned = match custom_state_file {
        Some(p) => p.to_path_buf(),
        None => crate::config::AppPaths::state_file()?,
    };
    let (cache, state_warn) = match AppStateCache::load_with_warning_from_path(&state_path_owned) {
        Ok(res) => res,
        Err(err) => {
            eprintln!("Warning: could not read state cache: {err}");
            (AppStateCache::default(), None)
        }
    };
    if let Some(warn) = state_warn {
        eprintln!("Warning: {warn}");
    }

    let config_fp = if custom_rules.is_none() {
        Some(AppStateCache::compute_config_fingerprint(
            &config.enabled_programs,
            crate::config::AppPaths::rules_dir().ok().as_deref(),
            crate::config::AppPaths::templates_dir().ok().as_deref(),
        ))
    } else {
        Some(AppStateCache::compute_config_fingerprint(
            &config.enabled_programs,
            None,
            custom_templates_dir,
        ))
    };

    // 1. Determine target theme mode (is_dark: bool) without persisting config until apply succeeds
    let (is_dark, theme_modified) = if let Some(ref theme_str) = args.theme {
        let dark = match theme_str.to_lowercase().as_str() {
            "dark" => true,
            "light" => false,
            other => {
                return Err(crate::error::TermonetError::Config(format!(
                    "Invalid theme mode: '{other}'. Expected 'dark' or 'light'"
                )));
            }
        };
        config.tui_theme = if dark {
            crate::config::TuiTheme::Dark
        } else {
            crate::config::TuiTheme::Light
        };
        (dark, true)
    } else if args.toggle_theme {
        let current_is_dark = cache
            .last_is_dark
            .unwrap_or_else(|| config.tui_theme.is_dark());
        let new_is_dark = !current_is_dark;
        config.tui_theme = if new_is_dark {
            crate::config::TuiTheme::Dark
        } else {
            crate::config::TuiTheme::Light
        };
        (new_is_dark, true)
    } else {
        (config.tui_theme.is_dark(), false)
    };

    #[cfg(feature = "images")]
    let mut wallpaper_path_buf: Option<PathBuf> = None;
    let fallback_wall_buf: Option<PathBuf> = cache.last_wallpaper_path.as_ref().map(PathBuf::from);
    let cached_wallpaper_still_exists = fallback_wall_buf.as_deref().is_none_or(|p| p.exists());

    // 2. Resolve Palette and CacheSource (checking cache before expensive image decoding)
    let (palette, source) = if let Some(ref hex_str) = args.color {
        let rgb = crate::core::RgbColor::from_hex(hex_str)?;
        let src = crate::config::CacheSource::Color(rgb);
        if !args.force && cache.is_up_to_date_with_config(&src, is_dark, config_fp.as_deref()) {
            persist_cli_config(theme_modified, &config, custom_config_file)?;
            println!("Theme is already up to date.");
            return Ok(true);
        }
        let palette = crate::core::GeneratedPalette::from_seed_color(rgb.into());
        (palette, src)
    } else if (args.toggle_theme || args.theme.is_some())
        && args.wallpaper.is_none()
        && cached_wallpaper_still_exists
        && let Some(ref cached_hex) = cache.last_seed_color
        && let Ok(rgb) = crate::core::RgbColor::from_hex(cached_hex)
    {
        let source = match fallback_wall_buf.as_deref() {
            Some(p) => crate::config::CacheSource::Wallpaper(p),
            None => crate::config::CacheSource::Color(rgb),
        };
        if !args.force && cache.is_up_to_date_with_config(&source, is_dark, config_fp.as_deref()) {
            persist_cli_config(theme_modified, &config, custom_config_file)?;
            println!("Theme is already up to date.");
            return Ok(true);
        }
        let palette = crate::core::GeneratedPalette::from_seed_color(rgb.into());
        (palette, source)
    } else {
        #[cfg(not(feature = "images"))]
        {
            return Err(crate::error::TermonetError::Config(
                "Image palette extraction requires the 'images' feature to be enabled (use -c/--color <HEX> instead)"
                    .to_string(),
            ));
        }
        #[cfg(feature = "images")]
        {
            let wp: PathBuf = if let Some(ref manual) = args.wallpaper {
                let p = crate::config::paths::AppPaths::expand_tilde(manual);
                if !p.exists() {
                    return Err(crate::error::TermonetError::WallpaperNotFound(format!(
                        "Specified wallpaper not found: {}",
                        p.display()
                    )));
                }
                p
            } else {
                resolve_configured_wallpaper(&config)?
            };

            let wp_path = wallpaper_path_buf.insert(wp).as_path();
            let source = crate::config::CacheSource::Wallpaper(wp_path);
            if !args.force
                && cache.is_up_to_date_with_config(&source, is_dark, config_fp.as_deref())
            {
                persist_cli_config(theme_modified, &config, custom_config_file)?;
                println!(
                    "Theme is already up to date with active wallpaper: {}",
                    wp_path.display()
                );
                return Ok(true);
            }

            println!("Generating Material You palette for: {}", wp_path.display());
            let palette = crate::core::GeneratedPalette::from_image_path(wp_path)?;
            (palette, source)
        }
    };

    let engine = crate::template::TemplateEngine::new();

    // 3. Load rules and apply enabled programs, collecting all failures instead of short-circuiting
    let rules = if let Some(r) = custom_rules {
        r
    } else {
        crate::template::ProgramRule::load_all()?
    };

    let mut applied_count = 0usize;
    let mut rule_errors: Vec<String> = Vec::new();
    for rule in &rules {
        if rule.matches_enabled_list(&config.enabled_programs) {
            match rule.apply_from_templates_dir(
                &engine,
                &palette,
                is_dark,
                config.create_backups,
                custom_templates_dir,
            ) {
                Ok(()) => {
                    applied_count += 1;
                    println!("  ✔ Applied theme for: {}", rule.name);
                    if let Some(cmd) = rule.effective_reload_cmd() {
                        if rule.execute_reload_hook() {
                            println!("    Hook executed: {cmd}");
                        } else {
                            eprintln!("    Warning: hook failed or timed out: {cmd}");
                        }
                    }
                }
                Err(err) => {
                    eprintln!("  ✖ Failed applying theme for {}: {err}", rule.name);
                    rule_errors.push(format!("{}: {err}", rule.name));
                }
            }
        }
    }

    if !rule_errors.is_empty() {
        return Err(crate::error::TermonetError::Config(rule_errors.join("; ")));
    }

    if applied_count == 0 && !config.enabled_programs.is_empty() {
        #[cfg(feature = "registry")]
        eprintln!(
            "Warning: none of the enabled programs ({}) have installed rules in rules/. Run 'termonet --list-rules' and 'termonet --install <id>' to install them.",
            config.enabled_programs.join(", ")
        );
        #[cfg(not(feature = "registry"))]
        eprintln!(
            "Warning: none of the enabled programs ({}) have installed rules in ~/.config/termonet/rules/. Place .toml/.tmpl files in ~/.config/termonet/rules/ and ~/.config/termonet/templates/ (or rebuild with the 'registry' feature).",
            config.enabled_programs.join(", ")
        );
    }

    // 4. Persist config changes (if --theme / --toggle-theme) and update cache only after apply succeeds
    persist_cli_config(theme_modified, &config, custom_config_file)?;

    let _state_lock = lock_state_file(&state_path_owned)?;
    let mut new_cache = cache;
    new_cache.update_source_with_fingerprint(&source, is_dark, &palette.seed_color, config_fp);
    new_cache.save_to_path(&state_path_owned)?;

    println!(
        "Successfully applied Material You theme ({}) across {} program(s)!",
        if is_dark { "dark" } else { "light" },
        applied_count
    );
    Ok(true)
}

#[cfg(test)]
mod tests {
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

        let res =
            run_cli_mode_with_context(&args, config, Some(Vec::new()), Some(&state_file), None);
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

        run_cli_mode_with_context(
            &args_light,
            config.clone(),
            Some(Vec::new()),
            Some(&state_file),
            Some(&config_file),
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
        run_cli_mode_with_context(
            &args_toggle,
            cfg,
            Some(Vec::new()),
            Some(&state_file),
            Some(&config_file),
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
        };

        let args = CliArgs {
            theme: Some("light".into()),
            color: Some("#385e72".into()),
            apply: true,
            ..Default::default()
        };

        let res = run_cli_mode_with_context(
            &args,
            initial_config,
            Some(vec![failing_rule]),
            Some(&state_file),
            Some(&config_file),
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

        let res =
            run_cli_mode_with_context(&args, config, Some(Vec::new()), Some(&state_file), None);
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

        let res =
            run_cli_mode_with_context(&args, config, Some(Vec::new()), Some(&state_file), None);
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
        let auto_err = run_cli_mode_with_context(
            &args,
            auto_config,
            Some(Vec::new()),
            Some(&state_file),
            None,
        )
        .unwrap_err();
        assert!(
            auto_err.to_string().contains("wallpaper"),
            "Expected error mentioning wallpaper, got: {auto_err}"
        );

        let missing_manual_config = crate::config::AppConfig {
            enabled_programs: Vec::new(),
            wallpaper_backend: crate::config::WallpaperBackend::Manual,
            manual_wallpaper_path: Some(
                temp_dir.join("missing.png").to_string_lossy().into_owned(),
            ),
            ..Default::default()
        };
        let missing_err = run_cli_mode_with_context(
            &args,
            missing_manual_config,
            Some(Vec::new()),
            Some(&state_file),
            None,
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
        let err =
            run_cli_mode_with_context(&args, config, Some(Vec::new()), None, None).unwrap_err();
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
        cache.update_source_with_fingerprint(
            &crate::config::CacheSource::Color(rgb),
            false,
            &rgb,
            Some(fp),
        );
        cache.save_to_path(&state_file).unwrap();

        let args = CliArgs {
            apply: true,
            theme: Some("light".to_string()),
            color: Some("#112233".to_string()),
            ..Default::default()
        };
        let handled = run_cli_mode_with_context(
            &args,
            config,
            Some(Vec::new()),
            Some(&state_file),
            Some(&cfg_file),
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
        };

        let args = CliArgs {
            apply: true,
            theme: Some("light".to_string()),
            color: Some("#336699".to_string()),
            ..Default::default()
        };
        let res = run_cli_mode_with_full_context(
            &args,
            initial_config,
            Some(vec![bad_rule, good_rule]),
            Some(&state_file),
            Some(&cfg_file),
            Some(&temp_dir),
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
}
