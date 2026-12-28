//! Command-line argument parsing and validation.

use super::{CliArgs, PresetArg};
use crate::config::{AppConfig, Language};
use crate::core::presets::{is_preset_clear_keyword, validate_preset_name};
use crate::core::{PaletteOptions, SchemeVariant};
use crate::error::{Result, TermonetError};
use crate::i18n::{CliErrorStrings, render_tpl};
#[cfg(feature = "registry")]
use std::time::{SystemTime, UNIX_EPOCH};

fn ce() -> &'static CliErrorStrings {
    &crate::i18n::current().err.cli
}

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
            ce().multiple_wallpaper_paths.to_string(),
        ));
    }
    *slot = Some(path.to_string());
    Ok(())
}

/// Pre-scans CLI arguments for a valid `--lang <en|ru>` / `--lang=<en|ru>` override.
///
/// Stops at `--`, skips values of standalone value-taking flags, and applies last-wins semantics.
/// Invalid values are ignored here so [`parse_cli_args`] reports a localized error.
#[must_use]
pub fn extract_cli_lang_override(args: &[String]) -> Option<Language> {
    fn parse_lang_token(raw: &str) -> Option<Language> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "en" => Some(Language::En),
            "ru" => Some(Language::Ru),
            _ => None,
        }
    }

    let mut found = None;
    let mut i = 1;
    while let Some(arg) = args.get(i) {
        let raw = arg.as_str();
        if raw == "--" {
            break;
        }
        if raw == "--lang" {
            if let Some(next) = args.get(i + 1) {
                if let Some(lang) = parse_lang_token(next) {
                    found = Some(lang);
                }
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if let Some(val) = raw.strip_prefix("--lang=") {
            if let Some(lang) = parse_lang_token(val) {
                found = Some(lang);
            }
            i += 1;
            continue;
        }
        if matches!(
            raw,
            "-c" | "--color"
                | "--theme"
                | "-w"
                | "--wallpaper"
                | "--variant"
                | "--contrast"
                | "--preset"
                | "--install"
                | "--remove-rule"
        ) {
            i += 2;
            continue;
        }
        i += 1;
    }
    found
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
                    | "--lang"
            )
        {
            return Err(TermonetError::Config(render_tpl(
                ce().unknown_option,
                &[("{opt}", raw_arg)],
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
                let val = take_option_value(args, &mut i, inline_val, true, ce().missing_color)?;
                cli_args.color = Some(val.to_string());
            }
            "--toggle-theme" => {
                cli_args.toggle_theme = true;
                cli_args.apply = true;
            }
            "--theme" => {
                let val = take_option_value(args, &mut i, inline_val, true, ce().missing_theme)?;
                cli_args.theme = Some(val.to_string());
                cli_args.apply = true;
            }
            "-w" | "--wallpaper" => {
                let val =
                    take_option_value(args, &mut i, inline_val, false, ce().missing_wallpaper)?;
                assign_wallpaper_path(&mut wallpaper_path, val)?;
            }
            "--variant" => {
                let val = take_option_value(args, &mut i, inline_val, true, ce().missing_variant)?;
                cli_args.variant = Some(val.parse::<SchemeVariant>()?);
            }
            "--contrast" => {
                let val =
                    take_option_value(args, &mut i, inline_val, false, ce().missing_contrast)?;
                let parsed: f64 = val.parse().map_err(|_| {
                    TermonetError::Config(render_tpl(ce().invalid_contrast, &[("{val}", val)]))
                })?;
                cli_args.contrast = Some(PaletteOptions::validate_contrast(parsed)?);
            }
            "--preset" => {
                let val = take_option_value(args, &mut i, inline_val, true, ce().missing_preset)?;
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
                            ce().too_many_positional_after_dash.to_string(),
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
            "--lang" => {
                let val = take_option_value(args, &mut i, inline_val, true, ce().missing_lang)?;
                cli_args.lang = Some(val.parse::<Language>()?);
            }
            "--list-rules" => {
                list_rules = true;
            }
            "--sync-repos" => {
                sync_repos = true;
            }
            "--install" => {
                let val =
                    take_option_value(args, &mut i, inline_val, true, ce().missing_install_id)?;
                let mut parsed_any = false;
                for part in val.split(',') {
                    let trimmed = part.trim();
                    if !trimmed.is_empty() {
                        install_specs.push(trimmed.to_string());
                        parsed_any = true;
                    }
                }
                if !parsed_any {
                    return Err(TermonetError::Config(ce().empty_install_id.to_string()));
                }
            }
            "--remove-rule" => {
                let val =
                    take_option_value(args, &mut i, inline_val, true, ce().missing_remove_id)?;
                let trimmed = val.trim();
                if trimmed.is_empty() {
                    return Err(TermonetError::Config(ce().empty_remove_id.to_string()));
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
                return Err(TermonetError::Config(render_tpl(
                    ce().unknown_option,
                    &[("{opt}", unknown)],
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
        return Err(TermonetError::Config(ce().standalone_conflict.to_string()));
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
        return Err(TermonetError::Config(ce().standalone_with_run.to_string()));
    }

    // Category B: Execution triggers & --save
    if cli_args.backup && cli_args.no_backup {
        return Err(TermonetError::Config(ce().backup_conflict.to_string()));
    }

    if cli_args.theme.is_some() && cli_args.toggle_theme {
        return Err(TermonetError::Config(
            ce().theme_toggle_conflict.to_string(),
        ));
    }

    if force_wizard
        && (cli_args.apply || cli_args.toggle_theme || cli_args.theme.is_some() || cli_args.save)
    {
        return Err(TermonetError::Config(ce().wizard_conflict.to_string()));
    }

    let has_saveable_option = cli_args.variant.is_some()
        || cli_args.contrast.is_some()
        || cli_args.preset.is_some()
        || cli_args.backup
        || cli_args.no_backup
        || cli_args.theme.is_some()
        || cli_args.toggle_theme
        || cli_args.lang.is_some();

    if cli_args.save && !has_saveable_option {
        return Err(TermonetError::Config(
            ce().save_requires_setting.to_string(),
        ));
    }

    let is_apply_trigger = cli_args.apply || cli_args.toggle_theme || cli_args.theme.is_some();
    if cli_args.save && !is_apply_trigger && (wallpaper_path.is_some() || cli_args.color.is_some())
    {
        return Err(TermonetError::Config(
            ce().save_with_oneshot_source.to_string(),
        ));
    }

    // Category C: Palette sources
    let palette_source_count = usize::from(wallpaper_path.is_some())
        + usize::from(cli_args.color.is_some())
        + usize::from(cli_args.preset.is_some());

    if palette_source_count > 1 {
        return Err(TermonetError::Config(
            ce().palette_sources_exclusive.to_string(),
        ));
    }

    // Category D: Engine tuning vs named preset
    if matches!(cli_args.preset, Some(PresetArg::Named(_)))
        && (cli_args.variant.is_some() || cli_args.contrast.is_some())
    {
        return Err(TermonetError::Config(
            ce().preset_with_engine_tuning.to_string(),
        ));
    }

    if list_rules || list_presets || sync_repos || debug_wallpaper {
        if cli_args.force || yes || cli_args.backup || cli_args.no_backup {
            return Err(TermonetError::Config(
                ce().modifiers_on_query_actions.to_string(),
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
                ce().modifiers_on_remove_rule.to_string(),
            ));
        }
        return Ok(CliAction::RemoveRule { id, yes });
    }
    if update_rules {
        if yes {
            return Err(TermonetError::Config(ce().yes_on_update_rules.to_string()));
        }
        return Ok(CliAction::UpdateRules {
            force: cli_args.force || reset_rules_alias,
            no_backup: cli_args.no_backup,
            backup: cli_args.backup || (reset_rules_alias && !cli_args.no_backup),
        });
    }

    if yes {
        return Err(TermonetError::Config(ce().yes_unsupported_here.to_string()));
    }
    if cli_args.force && !is_apply_trigger {
        return Err(TermonetError::Config(ce().force_requires_apply.to_string()));
    }

    cli_args.wallpaper = wallpaper_path;

    Ok(CliAction::Run {
        cli_args,
        force_wizard,
    })
}
