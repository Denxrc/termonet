//! Command-line argument parsing and validation.

use super::{CliArgs, PresetArg};
use crate::config::AppConfig;
use crate::core::presets::{is_preset_clear_keyword, validate_preset_name};
use crate::core::{PaletteOptions, SchemeVariant};
use crate::error::{Result, TermonetError};
#[cfg(feature = "registry")]
use std::time::{SystemTime, UNIX_EPOCH};

pub use super::help::{format_help_string, format_version_string, print_help};

#[derive(Debug, PartialEq)]
pub enum CliAction {
    Help,
    Version,
    ListRules,
    ListPresets,
    SyncRepos,
    Install {
        specs: Vec<String>,
        yes: bool,
        force: bool,
        no_backup: bool,
        backup: bool,
    },
    RemoveRule {
        id: String,
        yes: bool,
    },
    UpdateRules {
        force: bool,
        no_backup: bool,
        backup: bool,
    },
    DebugWallpaper,
    Run {
        cli_args: CliArgs,
        wallpaper_path: Option<String>,
        force_wizard: bool,
    },
}

#[cfg(any(feature = "registry", test))]
#[must_use]
pub fn should_run_weekly_auto_update(cli_args: &CliArgs) -> bool {
    cli_args.apply && !cli_args.toggle_theme && cli_args.theme.is_none()
}

#[cfg(feature = "registry")]
pub fn current_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn apply_backup_flags(cfg: &mut AppConfig, no_backup: bool, backup: bool) {
    if no_backup {
        cfg.create_backups = false;
    } else if backup {
        cfg.create_backups = true;
    }
}

/// Extracts the value for an option supporting both `--flag value` and `--flag=value`.
fn take_option_value<'a>(
    args: &'a [String],
    index: &mut usize,
    inline: Option<&'a str>,
    reject_leading_dash: bool,
    missing_err: &str,
) -> Result<&'a str> {
    if let Some(val) = inline {
        if val.is_empty() || (reject_leading_dash && val.starts_with('-')) {
            return Err(TermonetError::Config(missing_err.to_string()));
        }
        return Ok(val);
    }

    if *index + 1 < args.len() && (!reject_leading_dash || !args[*index + 1].starts_with('-')) {
        *index += 1;
        return Ok(args[*index].as_str());
    }

    Err(TermonetError::Config(missing_err.to_string()))
}

fn assign_wallpaper_path(slot: &mut Option<String>, path: &str) -> Result<()> {
    if slot.is_some() {
        return Err(TermonetError::Config(
            "Multiple wallpaper paths specified; provide at most one wallpaper path".into(),
        ));
    }
    *slot = Some(path.to_string());
    Ok(())
}

pub fn parse_cli_args(args: &[String]) -> Result<CliAction> {
    let mut wallpaper_path: Option<String> = None;
    let mut force_wizard = false;
    let mut list_rules = false;
    let mut list_presets = false;
    let mut sync_repos = false;
    let mut install_specs: Vec<String> = Vec::new();
    let mut remove_rule: Option<String> = None;
    let mut update_rules = false;
    let mut reset_rules_alias = false;
    let mut yes = false;
    let mut debug_wallpaper = false;
    let mut cli_args = CliArgs::default();

    let mut i = 1;
    while i < args.len() {
        let raw_arg = args[i].as_str();
        let (opt, inline_val) = if raw_arg.starts_with("--") && raw_arg != "--" {
            match raw_arg.split_once('=') {
                Some((flag, val)) => (flag, Some(val)),
                None => (raw_arg, None),
            }
        } else {
            (raw_arg, None)
        };

        if inline_val.is_some()
            && !matches!(
                opt,
                "--color"
                    | "--theme"
                    | "--wallpaper"
                    | "--variant"
                    | "--contrast"
                    | "--preset"
                    | "--install"
                    | "--remove-rule"
            )
        {
            return Err(TermonetError::Config(format!(
                "Unknown option: '{raw_arg}'. Run 'termonet --help' for usage."
            )));
        }

        match opt {
            "-V" | "--version" => {
                return Ok(CliAction::Version);
            }
            "-h" | "--help" => {
                return Ok(CliAction::Help);
            }
            "-a" | "--apply" => {
                cli_args.apply = true;
            }
            "-f" | "--force" => {
                cli_args.force = true;
            }
            "-y" | "--yes" => {
                yes = true;
            }
            "-c" | "--color" => {
                let val = take_option_value(
                    args,
                    &mut i,
                    inline_val,
                    true,
                    "Option '-c/--color' requires a valid HEX color argument (e.g. '#385e72')",
                )?;
                cli_args.color = Some(val.to_string());
            }
            "--toggle-theme" => {
                cli_args.toggle_theme = true;
                cli_args.apply = true;
            }
            "--theme" => {
                let val = take_option_value(
                    args,
                    &mut i,
                    inline_val,
                    true,
                    "Option '--theme' requires a mode argument ('dark' or 'light')",
                )?;
                cli_args.theme = Some(val.to_string());
                cli_args.apply = true;
            }
            "-w" | "--wallpaper" => {
                let val = take_option_value(
                    args,
                    &mut i,
                    inline_val,
                    false,
                    "Option '-w/--wallpaper' requires a valid file path argument",
                )?;
                assign_wallpaper_path(&mut wallpaper_path, val)?;
            }
            "--variant" => {
                let val = take_option_value(
                    args,
                    &mut i,
                    inline_val,
                    true,
                    "Option '--variant' requires a scheme variant (e.g. 'content', 'vibrant', 'tonal-spot')",
                )?;
                cli_args.variant = Some(val.parse::<SchemeVariant>()?);
            }
            "--contrast" => {
                let val = take_option_value(
                    args,
                    &mut i,
                    inline_val,
                    false,
                    "Option '--contrast' requires a numeric level in [-1.0, 1.0] (e.g. '-0.5', '0.0', '0.5')",
                )?;
                let parsed: f64 = val.parse().map_err(|_| {
                    TermonetError::Config(format!(
                        "Invalid contrast level '{val}': expected a finite number in [-1.0, 1.0]"
                    ))
                })?;
                cli_args.contrast = Some(PaletteOptions::validate_contrast(parsed)?);
            }
            "--preset" => {
                let val = take_option_value(
                    args,
                    &mut i,
                    inline_val,
                    true,
                    "Option '--preset' requires a preset name or 'none'/'off'",
                )?;
                cli_args.preset = if is_preset_clear_keyword(val) {
                    Some(PresetArg::Clear)
                } else {
                    Some(PresetArg::Named(validate_preset_name(val)?))
                };
            }
            "--list-presets" => {
                list_presets = true;
            }
            "--save" => {
                cli_args.save = true;
            }
            "--" => {
                if i + 1 < args.len() {
                    if i + 2 < args.len() {
                        return Err(TermonetError::Config(
                            "Too many positional arguments after '--'".into(),
                        ));
                    }
                    assign_wallpaper_path(&mut wallpaper_path, args[i + 1].as_str())?;
                }
                break;
            }
            "-i" | "--wizard" | "--init" => {
                force_wizard = true;
            }
            "--no-backup" => {
                cli_args.no_backup = true;
            }
            "--backup" => {
                cli_args.backup = true;
            }
            "--list-rules" => {
                list_rules = true;
            }
            "--sync-repos" => {
                sync_repos = true;
            }
            "--install" => {
                let val = take_option_value(
                    args,
                    &mut i,
                    inline_val,
                    true,
                    "Option '--install' requires a program ID (e.g. 'kitty' or 'official/kitty')",
                )?;
                let mut parsed_any = false;
                for part in val.split(',') {
                    let trimmed = part.trim();
                    if !trimmed.is_empty() {
                        install_specs.push(trimmed.to_string());
                        parsed_any = true;
                    }
                }
                if !parsed_any {
                    return Err(TermonetError::Config(
                        "Option '--install' requires at least one non-empty program ID".into(),
                    ));
                }
            }
            "--remove-rule" => {
                let val = take_option_value(
                    args,
                    &mut i,
                    inline_val,
                    true,
                    "Option '--remove-rule' requires a program ID",
                )?;
                let trimmed = val.trim();
                if trimmed.is_empty() {
                    return Err(TermonetError::Config(
                        "Option '--remove-rule' requires a non-empty program ID".into(),
                    ));
                }
                remove_rule = Some(trimmed.to_string());
            }
            "--update-rules" => {
                update_rules = true;
            }
            "--reset-rules" => {
                update_rules = true;
                reset_rules_alias = true;
            }
            "--debug-wallpaper" => {
                debug_wallpaper = true;
            }
            arg if !arg.starts_with('-') => {
                assign_wallpaper_path(&mut wallpaper_path, arg)?;
            }
            unknown => {
                return Err(TermonetError::Config(format!(
                    "Unknown option: '{unknown}'. Run 'termonet --help' for usage."
                )));
            }
        }
        i += 1;
    }

    // Category A: Standalone actions
    let standalone_count = usize::from(list_rules)
        + usize::from(sync_repos)
        + usize::from(!install_specs.is_empty())
        + usize::from(remove_rule.is_some())
        + usize::from(update_rules)
        + usize::from(debug_wallpaper)
        + usize::from(list_presets);

    if standalone_count > 1 {
        return Err(TermonetError::Config(
            "Standalone actions (--list-rules, --sync-repos, --install, --remove-rule, --update-rules/--reset-rules, --debug-wallpaper, --list-presets) cannot be combined with each other"
                .into(),
        ));
    }

    let has_run_or_config_flags = cli_args.apply
        || cli_args.toggle_theme
        || cli_args.theme.is_some()
        || cli_args.color.is_some()
        || wallpaper_path.is_some()
        || cli_args.preset.is_some()
        || cli_args.variant.is_some()
        || cli_args.contrast.is_some()
        || cli_args.save
        || force_wizard;

    if standalone_count > 0 && has_run_or_config_flags {
        return Err(TermonetError::Config(
            "Standalone actions cannot be combined with run, palette, color engine, --save, or --wizard options"
                .into(),
        ));
    }

    // Category B: Execution triggers & --save
    if cli_args.backup && cli_args.no_backup {
        return Err(TermonetError::Config(
            "Options '--backup' and '--no-backup' cannot be combined".into(),
        ));
    }

    if cli_args.theme.is_some() && cli_args.toggle_theme {
        return Err(TermonetError::Config(
            "Options '--theme' and '--toggle-theme' cannot be combined".into(),
        ));
    }

    if force_wizard
        && (cli_args.apply || cli_args.toggle_theme || cli_args.theme.is_some() || cli_args.save)
    {
        return Err(TermonetError::Config(
            "Option '-i/--wizard/--init' cannot be combined with '--apply', '--theme', '--toggle-theme', or '--save'"
                .into(),
        ));
    }

    let has_saveable_option = cli_args.variant.is_some()
        || cli_args.contrast.is_some()
        || cli_args.preset.is_some()
        || cli_args.backup
        || cli_args.no_backup
        || cli_args.theme.is_some()
        || cli_args.toggle_theme;

    if cli_args.save && !has_saveable_option {
        return Err(TermonetError::Config(
            "Option '--save' requires at least one persistent setting (--variant, --contrast, --preset, --backup, --no-backup, --theme, or --toggle-theme)"
                .into(),
        ));
    }

    let is_apply_trigger = cli_args.apply || cli_args.toggle_theme || cli_args.theme.is_some();
    if cli_args.save && !is_apply_trigger && (wallpaper_path.is_some() || cli_args.color.is_some())
    {
        return Err(TermonetError::Config(
            "Config-only '--save' cannot be combined with one-shot '-w/--wallpaper' or '-c/--color' (add '-a/--apply' to apply and save simultaneously)"
                .into(),
        ));
    }

    // Category C: Palette sources
    let palette_source_count = usize::from(wallpaper_path.is_some())
        + usize::from(cli_args.color.is_some())
        + usize::from(cli_args.preset.is_some());

    if palette_source_count > 1 {
        return Err(TermonetError::Config(
            "Palette sources (-w/--wallpaper, -c/--color, --preset) are mutually exclusive; specify at most one"
                .into(),
        ));
    }

    // Category D: Engine tuning vs named preset
    if matches!(cli_args.preset, Some(PresetArg::Named(_)))
        && (cli_args.variant.is_some() || cli_args.contrast.is_some())
    {
        return Err(TermonetError::Config(
            "Options '--variant' and '--contrast' cannot be combined with a named '--preset' (use '--preset none' to clear the preset and re-enable dynamic engine tuning)"
                .into(),
        ));
    }

    if list_rules || list_presets || sync_repos || debug_wallpaper {
        if cli_args.force || yes || cli_args.backup || cli_args.no_backup {
            return Err(TermonetError::Config(
                "Options '-f/--force', '-y/--yes', '--backup', and '--no-backup' are not supported with '--list-rules', '--list-presets', '--sync-repos', or '--debug-wallpaper'"
                    .into(),
            ));
        }
        if list_rules {
            return Ok(CliAction::ListRules);
        }
        if list_presets {
            return Ok(CliAction::ListPresets);
        }
        if sync_repos {
            return Ok(CliAction::SyncRepos);
        }
        return Ok(CliAction::DebugWallpaper);
    }
    if !install_specs.is_empty() {
        return Ok(CliAction::Install {
            specs: install_specs,
            yes,
            force: cli_args.force,
            no_backup: cli_args.no_backup,
            backup: cli_args.backup,
        });
    }
    if let Some(id) = remove_rule {
        if cli_args.force || cli_args.backup || cli_args.no_backup {
            return Err(TermonetError::Config(
                "Options '-f/--force', '--backup', and '--no-backup' are not supported with '--remove-rule'"
                    .into(),
            ));
        }
        return Ok(CliAction::RemoveRule { id, yes });
    }
    if update_rules {
        if yes {
            return Err(TermonetError::Config(
                "Option '-y/--yes' is not supported with '--update-rules' or '--reset-rules'"
                    .into(),
            ));
        }
        return Ok(CliAction::UpdateRules {
            force: cli_args.force || reset_rules_alias,
            no_backup: cli_args.no_backup,
            backup: cli_args.backup || (reset_rules_alias && !cli_args.no_backup),
        });
    }

    if yes {
        return Err(TermonetError::Config(
            "Option '-y/--yes' is only supported with '--install' or '--remove-rule'".into(),
        ));
    }
    if cli_args.force && !is_apply_trigger {
        return Err(TermonetError::Config(
            "Option '-f/--force' in run mode requires an apply trigger ('-a/--apply', '--theme', or '--toggle-theme')"
                .into(),
        ));
    }

    cli_args.wallpaper = wallpaper_path.clone();

    Ok(CliAction::Run {
        cli_args,
        wallpaper_path,
        force_wizard,
    })
}
