//! Termonet binary entry point.

use std::env;
#[cfg(feature = "tui")]
use std::path::PathBuf;
#[cfg(not(feature = "registry"))]
use termonet::cli::apply_backup_flags;
use termonet::cli::{CliAction, parse_cli_args, run_cli_mode_with_context};
#[cfg(feature = "registry")]
use termonet::cli::{
    apply_backup_flags, current_epoch_secs, execute_install_with_io, execute_remove_rule_with_io,
    handle_list_rules, handle_sync_repos, handle_update_rules, should_run_weekly_auto_update,
};
use termonet::config::AppConfig;
#[cfg(feature = "tui")]
use termonet::core::GeneratedPalette;
use termonet::error::Result;
#[cfg(any(
    not(feature = "tui"),
    not(feature = "images"),
    not(feature = "wallpaper"),
    not(feature = "registry")
))]
use termonet::error::TermonetError;
#[cfg(feature = "registry")]
use termonet::registry::{AutoUpdateOutcome, RegistryService};
#[cfg(feature = "tui")]
use termonet::tui::{AppState, run_tui};

#[cfg(feature = "tui")]
fn resolve_tui_wallpaper(state: &mut AppState, cli_wallpaper: Option<&str>) -> Option<PathBuf> {
    if let Some(cli_p) = cli_wallpaper {
        let p = termonet::config::paths::AppPaths::expand_tilde(cli_p);
        if p.exists() {
            return Some(p);
        }
        state.status_message = Some(format!("Specified wallpaper not found: {}", cli_p));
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
            .map(|p| termonet::config::paths::AppPaths::expand_tilde(p))
            .filter(|p| p.exists())
    })
}

#[cfg(feature = "tui")]
fn init_tui_palette_state(
    state: &mut AppState,
    cli_color: Option<&str>,
    cli_wallpaper: Option<&str>,
) -> Result<()> {
    let resolved_wallpaper = if cli_color.is_none() {
        resolve_tui_wallpaper(state, cli_wallpaper)
    } else {
        None
    };

    if let Some(hex_str) = cli_color {
        let color = termonet::core::RgbColor::from_hex(hex_str)?;
        let palette = GeneratedPalette::from_seed_color(color.into());
        state.palette = Some(palette);
        state.custom_seed_color = Some(color);
        state.wallpaper_path = None;
    } else if let Some(path) = resolved_wallpaper {
        #[cfg(feature = "images")]
        match GeneratedPalette::from_image_path(&path) {
            Ok(palette) => {
                state.palette = Some(palette);
                state.wallpaper_path = Some(path.display().to_string());
                state.custom_seed_color = None;
            }
            Err(e) => {
                state.status_message = Some(format!(
                    "Failed to load wallpaper {}: {}",
                    path.display(),
                    e
                ));
            }
        }
        #[cfg(not(feature = "images"))]
        {
            let _ = path;
            let t = termonet::i18n::get_translations(state.config.language);
            state.status_message = Some(t.status_images_disabled.to_string());
            state.status_is_error = true;
        }
    }

    if state.palette.is_none() {
        let default_seed = material_colors::color::Rgb::new(0x38, 0x5e, 0x72);
        let palette = GeneratedPalette::from_seed_color(default_seed);
        state.palette = Some(palette);
        state.wallpaper_path = None;
    }

    Ok(())
}

#[cfg(not(feature = "tui"))]
fn tui_disabled_error() -> TermonetError {
    let hint = if cfg!(feature = "images") {
        "pass -a/--apply with -c/--color <HEX> or -w/--wallpaper <PATH> for headless mode, or --help"
    } else {
        "pass -a/--apply with -c/--color <HEX> for headless mode, or --help"
    };
    TermonetError::Config(format!(
        "Interactive TUI mode requires the 'tui' feature to be enabled ({hint})"
    ))
}

fn dispatch_action(action: CliAction) -> Result<()> {
    let (cli_args, wallpaper_path, force_wizard) = match action {
        CliAction::Exit => return Ok(()),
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
            let _ = service.adopt_legacy_v1_5_assets();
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
                "Registry management commands require the 'registry' feature to be enabled"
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
                    "Wallpaper diagnostics (--debug-wallpaper) require the 'wallpaper' feature to be enabled"
                        .to_string(),
                ));
            }
        }
        CliAction::Run {
            cli_args,
            wallpaper_path,
            force_wizard,
        } => (cli_args, wallpaper_path, force_wizard),
    };

    #[cfg(not(feature = "images"))]
    if wallpaper_path.is_some() || cli_args.wallpaper.is_some() {
        return Err(TermonetError::Config(
            "Wallpaper image support (-w/--wallpaper) requires the 'images' feature to be enabled"
                .to_string(),
        ));
    }

    let is_headless = cli_args.apply || cli_args.toggle_theme || cli_args.theme.is_some();

    #[cfg(not(feature = "tui"))]
    if !is_headless {
        let _ = (wallpaper_path, force_wizard);
        return Err(tui_disabled_error());
    }

    let loaded_config = AppConfig::load()?;
    #[cfg(feature = "tui")]
    let is_first_run = loaded_config.is_none();
    let mut config = loaded_config.unwrap_or_default();
    apply_backup_flags(&mut config, cli_args.no_backup, cli_args.backup);

    // 1. Fast-path check for headless CLI mode (skip registry network checks on --toggle-theme / --theme)
    if is_headless {
        #[cfg(feature = "registry")]
        if should_run_weekly_auto_update(&cli_args)
            && let Ok(service) = RegistryService::from_system_paths()
        {
            let _ = service.ensure_default_repo_config();
            let _ = service.adopt_legacy_v1_5_assets();
            match service.maybe_auto_update(&config, current_epoch_secs()) {
                AutoUpdateOutcome::Completed(report) if !report.updated.is_empty() => {
                    println!(
                        "Weekly registry auto-update updated: {}",
                        report.updated.join(", ")
                    );
                }
                AutoUpdateOutcome::FailedNonFatal(warn) => {
                    eprintln!("Warning: weekly registry check failed ({warn})");
                }
                _ => {}
            }
        }
        run_cli_mode_with_context(&cli_args, config, None, None, None)?;
        return Ok(());
    }

    // 2. Interactive TUI mode
    #[cfg(feature = "tui")]
    {
        let mut state = if force_wizard || is_first_run {
            AppState::new_wizard(config)
        } else {
            AppState::new(config)
        };

        #[cfg(feature = "registry")]
        if let Ok(service) = RegistryService::from_system_paths() {
            let _ = service.ensure_default_repo_config();
            let _ = service.adopt_legacy_v1_5_assets();
            state.set_registry(std::sync::Arc::new(service));
            state.run_startup_auto_update(current_epoch_secs());
            state.refresh_catalog();
        }

        init_tui_palette_state(
            &mut state,
            cli_args.color.as_deref(),
            wallpaper_path.as_deref(),
        )?;

        // Launch interactive TUI (TerminalGuard installs and scopes the panic restore hook)
        run_tui(state)?;
        Ok(())
    }

    #[cfg(not(feature = "tui"))]
    {
        let _ = (wallpaper_path, force_wizard);
        Err(tui_disabled_error())
    }
}

fn run_with_args(args: &[String]) -> Result<()> {
    let action = parse_cli_args(args)?;
    dispatch_action(action)
}

fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();
    run_with_args(&args)
}

#[cfg(test)]
mod tests {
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
}
