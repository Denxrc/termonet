//! Termonet binary entry point.

use std::env;
#[cfg(feature = "tui")]
use std::path::PathBuf;
use termonet::cli::{
    CliAction, CliRunContext, format_version_string, handle_list_presets, parse_cli_args,
    print_help, run_cli_mode_with_options,
};
#[cfg(feature = "tui")]
use termonet::cli::{CliArgs, PresetArg};
#[cfg(feature = "registry")]
use termonet::cli::{
    apply_backup_flags, current_epoch_secs, execute_install_with_io, execute_remove_rule_with_io,
    handle_list_rules, handle_sync_repos, handle_update_rules, should_run_weekly_auto_update,
};
use termonet::config::AppConfig;
#[cfg(feature = "tui")]
use termonet::core::GeneratedPalette;
#[cfg(all(feature = "tui", feature = "images"))]
use termonet::core::PaletteOptions;
use termonet::error::{Result, TermonetError};
#[cfg(feature = "registry")]
use termonet::registry::{AutoUpdateOutcome, RegistryService};
#[cfg(feature = "tui")]
use termonet::tui::{AppState, run_tui};

#[cfg(feature = "tui")]
fn resolve_tui_wallpaper(state: &mut AppState, cli_wallpaper: Option<&str>) -> Option<PathBuf> {
    if let Some(cli_p) = cli_wallpaper {
        let p = termonet::config::paths::AppPaths::resolve_user_path(cli_p);
        if p.exists() {
            return Some(p);
        }
        let t = termonet::i18n::get_translations(state.config.language);
        state.status_message = Some(format!("{}: {}", t.tui.wallpaper_error_not_found, cli_p));
        state.status_is_error = true;
        return None;
    }

    #[cfg(feature = "wallpaper")]
    let wp = if state.config.wallpaper_backend != termonet::config::WallpaperBackend::Manual {
        if let Ok(monitors) = termonet::wallpaper::get_wallpaper_monitors(
            &state.config.wallpaper_backend,
            state.config.manual_wallpaper_path.as_deref(),
        ) {
            if monitors.has_divergent_wallpapers() {
                let sorted = monitors.sorted_outputs();
                state.active_monitors = sorted;
                state.current_monitor_idx = if let Some(ref primary) = state.config.primary_monitor
                {
                    state
                        .active_monitors
                        .iter()
                        .position(|(name, _)| name == primary)
                        .unwrap_or(0)
                } else {
                    0
                };
                state
                    .active_monitors
                    .get(state.current_monitor_idx)
                    .map(|(_, p)| p.clone())
            } else {
                monitors.resolve_primary(state.config.primary_monitor.as_deref())
            }
        } else {
            None
        }
    } else {
        None
    };

    #[cfg(not(feature = "wallpaper"))]
    let wp: Option<PathBuf> = None;

    wp.or_else(|| {
        state
            .config
            .manual_wallpaper_path
            .as_ref()
            .map(|p| termonet::config::paths::AppPaths::resolve_user_path(p))
            .filter(|p| p.exists())
    })
}

#[cfg(all(feature = "tui", feature = "images"))]
fn load_tui_palette_with_cache(
    path: &std::path::Path,
    cache: Option<&termonet::config::AppStateCache>,
    options: PaletteOptions,
) -> Result<(
    GeneratedPalette,
    Option<String>,
    Vec<termonet::core::RgbColor>,
)> {
    let current_hash = termonet::config::AppStateCache::compute_hash(path);
    if let Some(cache) = cache
        && let Some(ref cur_hash) = current_hash
        && let Some(ref saved_hash) = cache.last_wallpaper_hash
        && cur_hash == saved_hash
        && let Some(ref cached_hex) = cache.last_seed_color
        && let Ok(seed_rgb) = termonet::core::RgbColor::from_hex(cached_hex)
    {
        let path_str = path.to_string_lossy();
        let path_matches = cache.last_wallpaper_path.as_deref() == Some(path_str.as_ref())
            || cache.last_wallpaper_path.as_ref().is_some_and(|last| {
                std::fs::canonicalize(path)
                    .ok()
                    .zip(std::fs::canonicalize(last).ok())
                    .is_some_and(|(p1, p2)| p1 == p2)
            });
        if path_matches {
            let mut candidates = cache.cached_seed_candidates();
            if candidates.first().copied() != Some(seed_rgb) {
                candidates.retain(|&c| c != seed_rgb);
                candidates.insert(0, seed_rgb);
                candidates.truncate(5);
            }
            return Ok((
                GeneratedPalette::from_seed_color_with_options(seed_rgb.into(), options),
                current_hash,
                candidates,
            ));
        }
    }
    let (palette, candidates) = GeneratedPalette::from_image_path_with_candidates(path, options)?;
    Ok((palette, current_hash, candidates))
}

#[cfg(feature = "tui")]
fn init_tui_palette_state(
    state: &mut AppState,
    cli_args: &CliArgs,
    cli_wallpaper: Option<&str>,
    presets_dir: Option<&std::path::Path>,
) -> Result<()> {
    state.session_scheme_variant = cli_args.variant;
    state.session_contrast_level = cli_args.contrast;
    state.session_create_backups = if cli_args.no_backup {
        Some(false)
    } else if cli_args.backup {
        Some(true)
    } else {
        None
    };

    let options = state.effective_palette_options();
    let effective_preset: Option<(String, bool)> =
        if cli_args.color.is_some() || cli_wallpaper.is_some() {
            None
        } else {
            match cli_args.preset {
                Some(PresetArg::Named(ref name)) => Some((name.clone(), true)),
                Some(PresetArg::Clear) => None,
                None => state.config.preset.clone().map(|p| (p, false)),
            }
        };

    if let Some((ref preset_name, from_cli)) = effective_preset
        && (cli_args.variant.is_some() || cli_args.contrast.is_some())
    {
        let ce = &termonet::i18n::get_translations(state.config.language)
            .err
            .cli;
        let tpl = if from_cli {
            ce.preset_active_conflict_cli
        } else {
            ce.preset_active_conflict_config
        };
        return Err(TermonetError::Config(termonet::i18n::render_tpl(
            tpl,
            &[("{preset}", preset_name)],
        )));
    }

    if let Some((preset_name, from_cli)) = effective_preset {
        match termonet::core::presets::resolve_preset_from(&preset_name, presets_dir) {
            Ok(resolved) => {
                state.palette = Some(resolved.palette);
                state.active_preset = Some(resolved.info.id);
                state.active_preset_hash = Some(resolved.fingerprint);
                state.wallpaper_path = None;
                state.custom_seed_color = None;
                state.seed_candidates.clear();
                state.selected_seed_idx = 0;
                return Ok(());
            }
            Err(err) if from_cli => return Err(err),
            Err(err) => {
                let t = termonet::i18n::get_translations(state.config.language);
                state.active_preset = None;
                state.active_preset_hash = None;
                state.status_message = Some(format!(
                    "{} '{preset_name}': {}",
                    t.tui.status_error_prefix,
                    err.display_with(t)
                ));
                state.status_is_error = true;
                let default_seed = material_colors::color::Rgb::new(0x38, 0x5e, 0x72);
                state.palette = Some(GeneratedPalette::from_seed_color_with_options(
                    default_seed,
                    options,
                ));
                state.wallpaper_path = None;
                state.custom_seed_color = None;
                state.seed_candidates.clear();
                state.selected_seed_idx = 0;
                return Ok(());
            }
        }
    }

    let resolved_wallpaper = if cli_args.color.is_none() {
        resolve_tui_wallpaper(state, cli_wallpaper)
    } else {
        None
    };

    if let Some(ref hex_str) = cli_args.color {
        let color = termonet::core::RgbColor::from_hex(hex_str)?;
        let palette = GeneratedPalette::from_seed_color_with_options(color.into(), options);
        state.palette = Some(palette);
        state.custom_seed_color = Some(color);
        state.wallpaper_path = None;
        state.seed_candidates.clear();
        state.selected_seed_idx = 0;
    } else if let Some(path) = resolved_wallpaper {
        #[cfg(feature = "images")]
        {
            let state_cache = termonet::config::AppStateCache::load().ok();
            match load_tui_palette_with_cache(&path, state_cache.as_ref(), options) {
                Ok((palette, current_hash, candidates)) => {
                    if let Some(hash) = current_hash {
                        state
                            .monitor_palettes
                            .insert(path.clone(), (hash, palette.clone(), candidates.clone()));
                    }
                    state.palette = Some(palette);
                    state.wallpaper_path = Some(path.display().to_string());
                    state.custom_seed_color = None;
                    state.seed_candidates = candidates;
                    state.selected_seed_idx = 0;
                }
                Err(e) => {
                    let t = termonet::i18n::get_translations(state.config.language);
                    state.status_message = Some(format!(
                        "{} {}: {}",
                        t.tui.wallpaper_error_decode,
                        path.display(),
                        e.display_with(t)
                    ));
                    state.status_is_error = true;
                }
            }
        }
        #[cfg(not(feature = "images"))]
        {
            let _ = path;
            let t = termonet::i18n::get_translations(state.config.language);
            state.status_message = Some(t.tui.status_images_disabled.to_string());
            state.status_is_error = true;
        }
    }

    if state.palette.is_none() {
        let default_seed = material_colors::color::Rgb::new(0x38, 0x5e, 0x72);
        let palette = GeneratedPalette::from_seed_color_with_options(default_seed, options);
        state.palette = Some(palette);
        state.wallpaper_path = None;
        state.seed_candidates.clear();
        state.selected_seed_idx = 0;
    }

    Ok(())
}

#[cfg(not(feature = "tui"))]
fn tui_disabled_error() -> TermonetError {
    let ce = &termonet::i18n::current().err.cli;
    let msg = if cfg!(feature = "images") {
        ce.feature_tui_required_images
    } else {
        ce.feature_tui_required_no_images
    };
    TermonetError::Config(msg.to_string())
}

fn dispatch_action(action: CliAction) -> Result<()> {
    let (cli_args, force_wizard) = match action {
        CliAction::Help => {
            print_help();
            return Ok(());
        }
        CliAction::Version => {
            println!("{}", format_version_string());
            return Ok(());
        }
        CliAction::ListPresets => {
            handle_list_presets()?;
            return Ok(());
        }
        #[cfg(feature = "registry")]
        CliAction::ListRules => {
            handle_list_rules()?;
            return Ok(());
        }
        #[cfg(feature = "registry")]
        CliAction::SyncRepos => {
            handle_sync_repos()?;
            return Ok(());
        }
        #[cfg(feature = "registry")]
        CliAction::Install {
            specs,
            yes,
            force,
            no_backup,
            backup,
        } => {
            let service = RegistryService::from_system_paths()?;
            service.ensure_default_repo_config()?;
            let mut cfg = AppConfig::load()?.unwrap_or_default();
            apply_backup_flags(&mut cfg, no_backup, backup);
            let cfg_file = termonet::config::AppPaths::config_file()?;
            let stdin = std::io::stdin();
            let stdout = std::io::stdout();
            let mut reader = stdin.lock();
            let mut writer = stdout.lock();
            execute_install_with_io(
                &service,
                &specs,
                yes,
                force,
                &mut cfg,
                &cfg_file,
                &mut reader,
                &mut writer,
            )?;
            return Ok(());
        }
        #[cfg(feature = "registry")]
        CliAction::RemoveRule { id, yes } => {
            let service = RegistryService::from_system_paths()?;
            let mut cfg = AppConfig::load()?.unwrap_or_default();
            let cfg_file = termonet::config::AppPaths::config_file()?;
            let stdin = std::io::stdin();
            let stdout = std::io::stdout();
            let mut reader = stdin.lock();
            let mut writer = stdout.lock();
            execute_remove_rule_with_io(
                &service,
                &id,
                yes,
                &mut cfg,
                &cfg_file,
                &mut reader,
                &mut writer,
            )?;
            return Ok(());
        }
        #[cfg(feature = "registry")]
        CliAction::UpdateRules {
            force,
            no_backup,
            backup,
        } => {
            handle_update_rules(force, no_backup, backup)?;
            return Ok(());
        }
        #[cfg(not(feature = "registry"))]
        CliAction::ListRules
        | CliAction::SyncRepos
        | CliAction::Install { .. }
        | CliAction::RemoveRule { .. }
        | CliAction::UpdateRules { .. } => {
            return Err(TermonetError::Config(
                termonet::i18n::current()
                    .err
                    .cli
                    .feature_registry_required
                    .to_string(),
            ));
        }
        CliAction::DebugWallpaper => {
            #[cfg(feature = "wallpaper")]
            {
                let report = termonet::wallpaper::provider::run_all_diagnostics();
                println!("{report}");
                return Ok(());
            }
            #[cfg(not(feature = "wallpaper"))]
            {
                return Err(TermonetError::Config(
                    termonet::i18n::current()
                        .err
                        .cli
                        .feature_debug_wallpaper_required
                        .to_string(),
                ));
            }
        }
        CliAction::Run {
            cli_args,
            force_wizard,
        } => (cli_args, force_wizard),
    };

    #[cfg(not(feature = "images"))]
    if cli_args.wallpaper.is_some() {
        return Err(TermonetError::Config(
            termonet::i18n::current()
                .err
                .cli
                .feature_images_flag_required
                .to_string(),
        ));
    }

    let is_headless =
        cli_args.apply || cli_args.toggle_theme || cli_args.theme.is_some() || cli_args.save;

    #[cfg(not(feature = "tui"))]
    if !is_headless {
        let _ = force_wizard;
        return Err(tui_disabled_error());
    }

    let loaded_config = AppConfig::load()?;
    #[cfg(feature = "tui")]
    let is_first_run = loaded_config.is_none();
    let config = loaded_config.unwrap_or_default();
    let effective_lang = cli_args.lang.unwrap_or(config.language);
    termonet::i18n::set_active_language(effective_lang);

    // 1. Fast-path check for headless CLI mode (skip registry network checks on --toggle-theme / --theme)
    if is_headless {
        #[cfg(feature = "registry")]
        if should_run_weekly_auto_update(&cli_args)
            && let Ok(service) = RegistryService::from_system_paths()
        {
            let _ = service.ensure_default_repo_config();
            match service.maybe_auto_update(&config, current_epoch_secs()) {
                AutoUpdateOutcome::Completed(report) if !report.updated.is_empty() => {
                    let tr = termonet::i18n::current();
                    println!(
                        "{}",
                        termonet::i18n::render_tpl(
                            tr.cli.run_weekly_updated,
                            &[("{items}", &report.updated.join(", "))]
                        )
                    );
                }
                AutoUpdateOutcome::FailedNonFatal(warn) => {
                    let tr = termonet::i18n::current();
                    eprintln!(
                        "{}",
                        termonet::i18n::render_tpl(tr.cli.run_weekly_warn, &[("{err}", &warn)])
                    );
                }
                _ => {}
            }
        }
        run_cli_mode_with_options(&cli_args, config, CliRunContext::default())?;
        return Ok(());
    }

    // 2. Interactive TUI mode
    #[cfg(feature = "tui")]
    {
        let mut config = config;
        if let Some(lang) = cli_args.lang {
            config.language = lang;
        }
        let start_wizard = force_wizard || is_first_run;
        #[cfg(feature = "registry")]
        let mut state = {
            let mut s = AppState::new_deferred(config, start_wizard);
            if let Ok(service) = RegistryService::from_system_paths() {
                let _ = service.ensure_default_repo_config();
                s.set_registry(std::sync::Arc::new(service));
                s.schedule_startup_auto_update(current_epoch_secs());
            }
            s.refresh_catalog();
            s
        };
        #[cfg(not(feature = "registry"))]
        let mut state = if start_wizard {
            AppState::new_wizard(config)
        } else {
            AppState::new(config)
        };

        let presets_dir = termonet::config::AppPaths::presets_dir().ok();
        init_tui_palette_state(
            &mut state,
            &cli_args,
            cli_args.wallpaper.as_deref(),
            presets_dir.as_deref(),
        )?;

        // Launch interactive TUI (TerminalGuard installs and scopes the panic restore hook)
        run_tui(state)?;
        Ok(())
    }

    #[cfg(not(feature = "tui"))]
    {
        let _ = force_wizard;
        Err(tui_disabled_error())
    }
}

fn run_with_args(args: &[String]) -> Result<()> {
    let action = parse_cli_args(args)?;
    dispatch_action(action)
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = env::args().collect();
    let initial_lang = termonet::cli::extract_cli_lang_override(&args)
        .unwrap_or_else(termonet::i18n::resolve_language);
    termonet::i18n::set_active_language(initial_lang);
    match run_with_args(&args) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(err) => {
            let lang = termonet::i18n::active_language();
            eprintln!("{}", err.localized(lang));
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
#[path = "main_test.rs"]
mod tests;
