//! Headless CLI execution, argument parsing, and registry CLI commands.

pub mod help;
pub mod parser;
#[cfg(test)]
mod parser_test;
#[cfg(feature = "registry")]
pub mod registry_cmd;

pub use crate::config::AppStateCache;
use crate::i18n::{get_translations, render_tpl};
#[cfg(feature = "registry")]
pub use parser::current_epoch_secs;
#[cfg(any(feature = "registry", test))]
pub use parser::should_run_weekly_auto_update;
pub use parser::{
    CliAction, apply_backup_flags, extract_cli_lang_override, format_help_string,
    format_version_string, parse_cli_args, print_help,
};
#[cfg(feature = "registry")]
pub use registry_cmd::{
    execute_install_with_io, execute_remove_rule_with_io, handle_list_rules, handle_sync_repos,
    handle_update_rules,
};
use std::path::PathBuf;

/// CLI preset selector passed via `--preset`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PresetArg {
    /// Explicit built-in or local preset name/alias.
    Named(String),
    /// Explicit keyword (`none` / `off`) clearing the active preset.
    Clear,
}

/// Command line execution arguments.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CliArgs {
    pub apply: bool,
    pub force: bool,
    pub wallpaper: Option<String>,
    pub color: Option<String>,
    pub toggle_theme: bool,
    pub theme: Option<String>,
    pub no_backup: bool,
    pub backup: bool,
    pub variant: Option<crate::core::SchemeVariant>,
    pub contrast: Option<f64>,
    pub preset: Option<PresetArg>,
    pub save: bool,
    pub lang: Option<crate::config::Language>,
}

/// Resolves the configured wallpaper path when `-w/--wallpaper` is not explicitly provided.
#[cfg(feature = "images")]
fn resolve_configured_wallpaper(
    config: &crate::config::AppConfig,
    #[cfg_attr(feature = "wallpaper", allow(unused_variables))] lang: crate::config::Language,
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
                        get_translations(lang)
                            .err
                            .cli
                            .manual_wallpaper_not_configured
                            .to_string(),
                    )
                })?;
                let expanded = crate::config::paths::AppPaths::resolve_user_path(raw);
                if expanded.exists() {
                    Ok(expanded)
                } else {
                    Err(crate::error::TermonetError::WallpaperNotFound(render_tpl(
                        get_translations(lang).err.cli.manual_wallpaper_not_found,
                        &[("{path}", &expanded.display().to_string())],
                    )))
                }
            }
            _ => Err(crate::error::TermonetError::Config(
                get_translations(lang)
                    .err
                    .cli
                    .feature_wallpaper_required
                    .to_string(),
            )),
        }
    }
}

/// Formats the list of available built-in and local presets from `presets_dir`.
#[must_use]
pub fn handle_list_presets_from(presets_dir: Option<&std::path::Path>) -> String {
    let (presets, warnings) = crate::core::presets::list_presets_from(presets_dir);
    crate::core::presets::format_preset_list(&presets, &warnings)
}

/// Prints all available built-in and local presets to stdout.
pub fn handle_list_presets() -> crate::error::Result<()> {
    let presets_dir = crate::config::AppPaths::presets_dir().ok();
    print!("{}", handle_list_presets_from(presets_dir.as_deref()));
    Ok(())
}

/// Optional path and rule overrides for headless CLI execution (embedding and tests).
#[derive(Debug, Default)]
pub struct CliRunContext<'a> {
    pub custom_rules: Option<Vec<crate::template::ProgramRule>>,
    pub state_file: Option<&'a std::path::Path>,
    pub config_file: Option<&'a std::path::Path>,
    pub templates_dir: Option<&'a std::path::Path>,
    pub presets_dir: Option<&'a std::path::Path>,
}

/// Executes headless apply without TUI if `--apply`, `--toggle-theme`, `--theme`, or `--save` is passed.
/// Returns `Ok(true)` if headless mode was executed, `Ok(false)` if interactive TUI should proceed.
pub fn run_cli_mode(args: &CliArgs) -> crate::error::Result<bool> {
    let config = crate::config::AppConfig::load()?.unwrap_or_default();
    run_cli_mode_with_options(args, config, CliRunContext::default())
}

fn format_preset_precedence_note(active_preset: &str, lang: crate::config::Language) -> String {
    let tr = get_translations(lang);
    render_tpl(tr.cli.run_preset_precedence, &[("{preset}", active_preset)])
}

fn maybe_print_preset_precedence_note(args: &CliArgs, config: &crate::config::AppConfig) {
    if args.save
        && (args.variant.is_some() || args.contrast.is_some())
        && let Some(ref active_preset) = config.preset
    {
        println!(
            "{}",
            format_preset_precedence_note(active_preset, args.lang.unwrap_or(config.language))
        );
    }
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

fn handle_config_only_save(
    args: &CliArgs,
    mut config: crate::config::AppConfig,
    custom_config_file: Option<&std::path::Path>,
    effective_presets_dir: Option<&std::path::Path>,
) -> crate::error::Result<bool> {
    let effective_lang = args.lang.unwrap_or(config.language);
    let tr = get_translations(effective_lang);
    if args.no_backup && args.backup {
        return Err(crate::error::TermonetError::Config(
            tr.err.cli.backup_conflict.to_string(),
        ));
    }

    if args.wallpaper.is_some() || args.color.is_some() {
        return Err(crate::error::TermonetError::Config(
            tr.err.cli.save_with_oneshot_source.to_string(),
        ));
    }

    if matches!(args.preset, Some(PresetArg::Named(_)))
        && (args.variant.is_some() || args.contrast.is_some())
    {
        return Err(crate::error::TermonetError::Config(
            tr.err.cli.preset_with_engine_tuning.to_string(),
        ));
    }

    let has_saveable = args.variant.is_some()
        || args.contrast.is_some()
        || args.preset.is_some()
        || args.backup
        || args.no_backup
        || args.lang.is_some();
    if !has_saveable {
        return Err(crate::error::TermonetError::Config(
            tr.err.cli.save_requires_setting.to_string(),
        ));
    }

    let validated_contrast = args
        .contrast
        .map(crate::core::PaletteOptions::validate_contrast)
        .transpose()?;

    let resolved_preset_update = match args.preset {
        Some(PresetArg::Named(ref name)) => {
            let resolved = crate::core::presets::resolve_preset_from(name, effective_presets_dir)?;
            Some(Some(resolved.info.id))
        }
        Some(PresetArg::Clear) => Some(None),
        None => None,
    };

    let mut saved_items: Vec<String> = Vec::new();
    if let Some(variant) = args.variant {
        config.scheme_variant = variant;
        saved_items.push(format!("scheme_variant = {variant}"));
    }
    if let Some(contrast) = validated_contrast {
        config.contrast_level = contrast;
        saved_items.push(format!("contrast_level = {contrast}"));
    }
    if let Some(preset_update) = resolved_preset_update {
        match preset_update {
            Some(ref id) => saved_items.push(format!("preset = {id}")),
            None => saved_items.push("preset = none".to_string()),
        }
        config.preset = preset_update;
    }
    if args.no_backup {
        config.create_backups = false;
        saved_items.push("create_backups = false".to_string());
    } else if args.backup {
        config.create_backups = true;
        saved_items.push("create_backups = true".to_string());
    }
    if let Some(lang) = args.lang {
        config.language = lang;
        saved_items.push(format!("language = {lang}"));
    }

    persist_cli_config(true, &config, custom_config_file)?;
    let tr = get_translations(effective_lang);
    println!(
        "{}",
        render_tpl(
            tr.cli.run_saved_config,
            &[("{items}", &saved_items.join(", "))]
        )
    );
    maybe_print_preset_precedence_note(
        &CliArgs {
            save: true,
            variant: args.variant,
            contrast: args.contrast,
            ..Default::default()
        },
        &config,
    );

    Ok(true)
}

/// Headless execution with configurable rules, state, config, templates, and presets overrides.
pub fn run_cli_mode_with_options(
    args: &CliArgs,
    config: crate::config::AppConfig,
    ctx: CliRunContext<'_>,
) -> crate::error::Result<bool> {
    let effective_lang = args.lang.unwrap_or(config.language);
    let tr = get_translations(effective_lang);
    let CliRunContext {
        custom_rules,
        state_file: custom_state_file,
        config_file: custom_config_file,
        templates_dir: custom_templates_dir,
        presets_dir: custom_presets_dir,
    } = ctx;
    let default_presets_dir = if custom_presets_dir.is_none() {
        crate::config::AppPaths::presets_dir().ok()
    } else {
        None
    };
    let effective_presets_dir = custom_presets_dir.or(default_presets_dir.as_deref());

    let is_apply_mode = args.apply || args.toggle_theme || args.theme.is_some();
    if !is_apply_mode {
        if args.save {
            return handle_config_only_save(
                args,
                config,
                custom_config_file,
                effective_presets_dir,
            );
        }
        return Ok(false);
    }

    if args.no_backup && args.backup {
        return Err(crate::error::TermonetError::Config(
            tr.err.cli.backup_conflict.to_string(),
        ));
    }

    let effective_create_backups = if args.no_backup {
        false
    } else if args.backup {
        true
    } else {
        config.create_backups
    };

    let validated_cli_contrast = args
        .contrast
        .map(crate::core::PaletteOptions::validate_contrast)
        .transpose()?;
    let palette_options = crate::core::PaletteOptions::normalized(
        args.variant.unwrap_or(config.scheme_variant),
        validated_cli_contrast.unwrap_or(config.contrast_level),
    )?;

    let (effective_preset, preset_from_cli): (Option<String>, bool) =
        if args.color.is_some() || args.wallpaper.is_some() {
            (None, false)
        } else {
            match args.preset {
                Some(PresetArg::Named(ref name)) => (Some(name.clone()), true),
                Some(PresetArg::Clear) => (None, false),
                None => (config.preset.clone(), false),
            }
        };

    if let Some(ref active_preset) = effective_preset
        && (args.variant.is_some() || args.contrast.is_some())
    {
        let tpl = if preset_from_cli {
            tr.err.cli.preset_active_conflict_cli
        } else {
            tr.err.cli.preset_active_conflict_config
        };
        return Err(crate::error::TermonetError::Config(render_tpl(
            tpl,
            &[("{preset}", active_preset)],
        )));
    }

    // Isolate transactional persistence so one-shot CLI overrides never leak into config.toml
    let mut persisted_config = config.clone();
    if args.save {
        if let Some(variant) = args.variant {
            persisted_config.scheme_variant = variant;
        }
        if let Some(contrast) = validated_cli_contrast {
            persisted_config.contrast_level = contrast;
        }
        if matches!(args.preset, Some(PresetArg::Clear)) {
            persisted_config.preset = None;
        }
        if args.no_backup {
            persisted_config.create_backups = false;
        } else if args.backup {
            persisted_config.create_backups = true;
        }
        if let Some(lang) = args.lang {
            persisted_config.language = lang;
        }
    }

    let state_path_owned = match custom_state_file {
        Some(p) => p.to_path_buf(),
        None => crate::config::AppPaths::state_file()?,
    };
    let (cache, state_warn) = match AppStateCache::load_with_warning_from_path(&state_path_owned) {
        Ok(res) => res,
        Err(err) => {
            eprintln!(
                "{}",
                render_tpl(
                    tr.cli.run_warn_read_cache,
                    &[("{err}", &err.display_with(tr).to_string())],
                )
            );
            (AppStateCache::default(), None)
        }
    };
    if let Some(warn) = state_warn {
        eprintln!("{} {warn}", tr.cli.run_warn_prefix);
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
                return Err(crate::error::TermonetError::Config(render_tpl(
                    tr.err.cli.invalid_theme_mode,
                    &[("{mode}", other)],
                )));
            }
        };
        persisted_config.tui_theme = if dark {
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
        persisted_config.tui_theme = if new_is_dark {
            crate::config::TuiTheme::Dark
        } else {
            crate::config::TuiTheme::Light
        };
        (new_is_dark, true)
    } else {
        (config.tui_theme.is_dark(), false)
    };

    let should_persist = theme_modified || args.save;

    #[cfg(feature = "images")]
    let mut wallpaper_path_buf: Option<PathBuf> = None;
    let mut preset_cache_meta: Option<(String, String)> = None;
    let fallback_wall_buf: Option<PathBuf> = cache.last_wallpaper_path.as_ref().map(PathBuf::from);
    // Compute cached wallpaper fingerprint lazily only when --toggle-theme / --theme reuses cached seed
    let cached_wallpaper_unchanged = || match (
        fallback_wall_buf.as_deref(),
        cache.last_wallpaper_hash.as_deref(),
    ) {
        (Some(p), Some(saved_hash)) => {
            AppStateCache::compute_hash(p).as_deref() == Some(saved_hash)
        }
        (None, _) => true,
        (Some(_), None) => false,
    };

    // 2. Resolve Palette and CacheSource (checking cache before expensive image decoding)
    let (palette, source, extracted_candidates): (_, _, Option<Vec<crate::core::RgbColor>>) =
        if let Some(ref preset_name) = effective_preset {
            let resolved =
                crate::core::presets::resolve_preset_from(preset_name, effective_presets_dir)?;
            if args.save && matches!(args.preset, Some(PresetArg::Named(_))) {
                persisted_config.preset = Some(resolved.info.id.clone());
            }
            let (preset_id, preset_fp) =
                preset_cache_meta.insert((resolved.info.id, resolved.fingerprint));
            let src = crate::config::CacheSource::Preset {
                name: preset_id.as_str(),
                fingerprint: preset_fp.as_str(),
            };
            if !args.force
                && cache.is_up_to_date_with_options(
                    &src,
                    is_dark,
                    config_fp.as_deref(),
                    palette_options,
                )
            {
                persist_cli_config(should_persist, &persisted_config, custom_config_file)?;
                maybe_print_preset_precedence_note(args, &persisted_config);
                println!(
                    "{}",
                    render_tpl(tr.cli.run_up_to_date_preset, &[("{preset}", preset_id)])
                );
                return Ok(true);
            }
            (resolved.palette, src, None)
        } else if let Some(ref hex_str) = args.color {
            let rgb = crate::core::RgbColor::from_hex(hex_str)?;
            let src = crate::config::CacheSource::Color(rgb);
            if !args.force
                && cache.is_up_to_date_with_options(
                    &src,
                    is_dark,
                    config_fp.as_deref(),
                    palette_options,
                )
            {
                persist_cli_config(should_persist, &persisted_config, custom_config_file)?;
                maybe_print_preset_precedence_note(args, &persisted_config);
                println!("{}", tr.cli.run_up_to_date);
                return Ok(true);
            }
            let palette = crate::core::GeneratedPalette::from_seed_color_with_options(
                rgb.into(),
                palette_options,
            );
            (palette, src, None)
        } else if (args.toggle_theme || args.theme.is_some())
            && args.wallpaper.is_none()
            && cache.last_preset.is_none()
            && let Some(ref cached_hex) = cache.last_seed_color
            && let Ok(rgb) = crate::core::RgbColor::from_hex(cached_hex)
            && cached_wallpaper_unchanged()
        {
            let source = match fallback_wall_buf.as_deref() {
                Some(p) => crate::config::CacheSource::Wallpaper(p),
                None => crate::config::CacheSource::Color(rgb),
            };
            if !args.force
                && cache.is_up_to_date_with_options(
                    &source,
                    is_dark,
                    config_fp.as_deref(),
                    palette_options,
                )
            {
                persist_cli_config(should_persist, &persisted_config, custom_config_file)?;
                maybe_print_preset_precedence_note(args, &persisted_config);
                println!("{}", tr.cli.run_up_to_date);
                return Ok(true);
            }
            let palette = crate::core::GeneratedPalette::from_seed_color_with_options(
                rgb.into(),
                palette_options,
            );
            (palette, source, None)
        } else {
            #[cfg(not(feature = "images"))]
            {
                return Err(crate::error::TermonetError::Config(
                    tr.err.cli.feature_images_extraction_required.to_string(),
                ));
            }
            #[cfg(feature = "images")]
            {
                let wp: PathBuf = if let Some(ref manual) = args.wallpaper {
                    let p = crate::config::paths::AppPaths::resolve_user_path(manual);
                    if !p.exists() {
                        return Err(crate::error::TermonetError::WallpaperNotFound(render_tpl(
                            tr.err.cli.specified_wallpaper_not_found,
                            &[("{path}", &p.display().to_string())],
                        )));
                    }
                    p
                } else {
                    resolve_configured_wallpaper(&config, effective_lang)?
                };

                let wp_path = wallpaper_path_buf.insert(wp).as_path();
                let wp_display = wp_path.display().to_string();
                let source = crate::config::CacheSource::Wallpaper(wp_path);
                if !args.force
                    && cache.is_up_to_date_with_options(
                        &source,
                        is_dark,
                        config_fp.as_deref(),
                        palette_options,
                    )
                {
                    persist_cli_config(should_persist, &persisted_config, custom_config_file)?;
                    maybe_print_preset_precedence_note(args, &persisted_config);
                    println!(
                        "{}",
                        render_tpl(tr.cli.run_up_to_date_wallpaper, &[("{path}", &wp_display)])
                    );
                    return Ok(true);
                }

                println!(
                    "{}",
                    render_tpl(tr.cli.run_generating_palette, &[("{path}", &wp_display)])
                );
                let (palette, candidates) =
                    crate::core::GeneratedPalette::from_image_path_with_candidates(
                        wp_path,
                        palette_options,
                    )?;
                (palette, source, Some(candidates))
            }
        };

    let engine = crate::template::TemplateEngine::new();
    let render_ctx = engine.build_context(&palette, is_dark);
    let default_templates_dir = if custom_templates_dir.is_none() {
        crate::config::AppPaths::templates_dir().ok()
    } else {
        None
    };
    let effective_templates_dir = custom_templates_dir.or(default_templates_dir.as_deref());
    let safety_ctx = crate::template::rules::PathSafetyContext::resolve_with_templates_dir(
        effective_templates_dir,
    )
    .ok();

    // 3. Load rules and apply enabled programs, collecting all failures instead of short-circuiting
    let rules = if let Some(r) = custom_rules {
        r
    } else {
        let (loaded_rules, warnings) = crate::template::ProgramRule::load_all_with_warnings()?;
        for warning in warnings {
            eprintln!("{} {warning}", tr.cli.run_warn_prefix);
        }
        loaded_rules
    };

    let mut applied_count = 0usize;
    let mut rule_errors: Vec<String> = Vec::new();
    let mut seen_hooks: std::collections::HashSet<&str> = std::collections::HashSet::new();
    let mut pending_hooks: Vec<&str> = Vec::new();
    for rule in &rules {
        if rule.matches_enabled_list(&config.enabled_programs) {
            match rule.apply_from_templates_dir_in_batch(
                &engine,
                &render_ctx,
                effective_create_backups,
                effective_templates_dir,
                safety_ctx.as_ref(),
            ) {
                Ok(()) => {
                    applied_count += 1;
                    println!(
                        "{}",
                        render_tpl(tr.cli.run_applied_program, &[("{name}", &rule.name)])
                    );
                    if let Some(cmd) = rule.effective_reload_cmd()
                        && seen_hooks.insert(cmd)
                    {
                        pending_hooks.push(cmd);
                    }
                }
                Err(err) => {
                    eprintln!(
                        "{}",
                        render_tpl(
                            tr.cli.run_failed_program,
                            &[
                                ("{name}", &rule.name),
                                ("{err}", &err.display_with(tr).to_string()),
                            ],
                        )
                    );
                    rule_errors.push(format!("{}: {}", rule.name, err.display_with(tr)));
                }
            }
        }
    }

    // Execute approved reload hooks concurrently while preserving deterministic output order
    if pending_hooks.len() == 1 {
        let cmd = pending_hooks[0];
        if crate::template::ProgramRule::execute_hook_command(cmd) {
            println!(
                "{}",
                render_tpl(tr.cli.run_hook_executed, &[("{cmd}", cmd)])
            );
        } else {
            eprintln!("{}", render_tpl(tr.cli.run_hook_warn, &[("{cmd}", cmd)]));
        }
    } else if pending_hooks.len() > 1 {
        let results: Vec<(&str, bool)> = std::thread::scope(|s| {
            let handles: Vec<_> = pending_hooks
                .iter()
                .map(|&cmd| {
                    (
                        cmd,
                        s.spawn(move || crate::template::ProgramRule::execute_hook_command(cmd)),
                    )
                })
                .collect();
            handles
                .into_iter()
                .map(|(cmd, h)| (cmd, h.join().unwrap_or(false)))
                .collect()
        });
        for (cmd, ok) in results {
            if ok {
                println!(
                    "{}",
                    render_tpl(tr.cli.run_hook_executed, &[("{cmd}", cmd)])
                );
            } else {
                eprintln!("{}", render_tpl(tr.cli.run_hook_warn, &[("{cmd}", cmd)]));
            }
        }
    }

    if !rule_errors.is_empty() {
        return Err(crate::error::TermonetError::Config(rule_errors.join("; ")));
    }

    if applied_count == 0 && !config.enabled_programs.is_empty() {
        let programs = config.enabled_programs.join(", ");
        #[cfg(feature = "registry")]
        eprintln!(
            "{}",
            render_tpl(
                tr.cli.run_warn_no_rules_registry,
                &[("{programs}", &programs)]
            )
        );
        #[cfg(not(feature = "registry"))]
        eprintln!(
            "{}",
            render_tpl(
                tr.cli.run_warn_no_rules_manual,
                &[("{programs}", &programs)]
            )
        );
    }

    // 4. Persist config changes (if --theme / --toggle-theme / --save) and update cache only after apply succeeds
    persist_cli_config(should_persist, &persisted_config, custom_config_file)?;
    maybe_print_preset_precedence_note(args, &persisted_config);

    let _state_lock = crate::config::AppStateCache::lock_for_path(&state_path_owned)?;
    let mut new_cache = AppStateCache::load_from_path(&state_path_owned).unwrap_or_default();
    new_cache.update_source_with_options(
        &source,
        is_dark,
        &palette.seed_color,
        config_fp,
        palette_options,
    );
    if let Some(ref candidates) = extracted_candidates {
        new_cache.set_seed_candidates(candidates);
    }
    new_cache.save_to_path(&state_path_owned)?;

    let mode = if is_dark {
        tr.cli.run_mode_dark
    } else {
        tr.cli.run_mode_light
    };
    let count_str = applied_count.to_string();
    println!(
        "{}",
        render_tpl(
            tr.cli.run_success_summary,
            &[("{mode}", mode), ("{count}", &count_str)]
        )
    );
    Ok(true)
}

#[cfg(test)]
#[path = "mod_test.rs"]
mod tests;
