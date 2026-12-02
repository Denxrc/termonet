//! Command-line argument parsing and validation.

use super::CliArgs;
use crate::config::AppConfig;
use crate::error::{Result, TermonetError};
#[cfg(feature = "registry")]
use std::time::{SystemTime, UNIX_EPOCH};

pub use super::help::{format_help_string, format_version_string, print_help};

#[derive(Debug, PartialEq, Eq)]
pub enum CliAction {
    Exit,
    ListRules,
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

pub fn parse_cli_args(args: &[String]) -> Result<CliAction> {
    let mut wallpaper_path: Option<String> = None;
    let mut force_wizard = false;
    let mut list_rules = false;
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
        match args[i].as_str() {
            "-V" | "--version" => {
                println!("{}", format_version_string());
                return Ok(CliAction::Exit);
            }
            "-h" | "--help" => {
                print_help();
                return Ok(CliAction::Exit);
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
                if i + 1 < args.len() && !args[i + 1].starts_with('-') {
                    cli_args.color = Some(args[i + 1].clone());
                    i += 1;
                } else {
                    return Err(TermonetError::Config(
                        "Option '-c/--color' requires a valid HEX color argument (e.g. '#385e72')"
                            .into(),
                    ));
                }
            }
            "--toggle-theme" => {
                cli_args.toggle_theme = true;
                cli_args.apply = true;
            }
            "--theme" => {
                if i + 1 < args.len() && !args[i + 1].starts_with('-') {
                    cli_args.theme = Some(args[i + 1].clone());
                    cli_args.apply = true;
                    i += 1;
                } else {
                    return Err(TermonetError::Config(
                        "Option '--theme' requires a mode argument ('dark' or 'light')".into(),
                    ));
                }
            }
            "-w" | "--wallpaper" => {
                if i + 1 < args.len() {
                    wallpaper_path = Some(args[i + 1].clone());
                    i += 1;
                } else {
                    return Err(TermonetError::Config(
                        "Option '-w/--wallpaper' requires a valid file path argument".into(),
                    ));
                }
            }
            "--" => {
                if i + 1 < args.len() {
                    if i + 2 < args.len() {
                        return Err(TermonetError::Config(
                            "Too many positional arguments after '--'".into(),
                        ));
                    }
                    wallpaper_path = Some(args[i + 1].clone());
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
                if i + 1 < args.len() && !args[i + 1].starts_with('-') {
                    let mut parsed_any = false;
                    for part in args[i + 1].split(',') {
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
                    i += 1;
                } else {
                    return Err(TermonetError::Config(
                        "Option '--install' requires a program ID (e.g. 'kitty' or 'official/kitty')"
                            .into(),
                    ));
                }
            }
            "--remove-rule" => {
                if i + 1 < args.len() && !args[i + 1].starts_with('-') {
                    remove_rule = Some(args[i + 1].trim().to_string());
                    i += 1;
                } else {
                    return Err(TermonetError::Config(
                        "Option '--remove-rule' requires a program ID".into(),
                    ));
                }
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
                wallpaper_path = Some(arg.to_string());
            }
            unknown => {
                return Err(TermonetError::Config(format!(
                    "Unknown option: '{unknown}'. Run 'termonet --help' for usage."
                )));
            }
        }
        i += 1;
    }

    if cli_args.backup && cli_args.no_backup {
        return Err(TermonetError::Config(
            "Options '--backup' and '--no-backup' cannot be combined".into(),
        ));
    }

    let registry_action_count = usize::from(list_rules)
        + usize::from(sync_repos)
        + usize::from(!install_specs.is_empty())
        + usize::from(remove_rule.is_some())
        + usize::from(update_rules);

    if registry_action_count > 1 {
        return Err(TermonetError::Config(
            "Registry options (--list-rules, --sync-repos, --install, --remove-rule, --update-rules/--reset-rules) cannot be combined with each other"
                .into(),
        ));
    }

    let has_run_mode_flags = cli_args.apply
        || cli_args.toggle_theme
        || cli_args.theme.is_some()
        || cli_args.color.is_some()
        || wallpaper_path.is_some()
        || force_wizard
        || debug_wallpaper;

    if registry_action_count > 0 && has_run_mode_flags {
        return Err(TermonetError::Config(
            "Registry management options cannot be combined with --apply, --theme, --toggle-theme, --wallpaper, --wizard, or --debug-wallpaper"
                .into(),
        ));
    }

    if list_rules {
        return Ok(CliAction::ListRules);
    }
    if sync_repos {
        return Ok(CliAction::SyncRepos);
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
        return Ok(CliAction::RemoveRule { id, yes });
    }
    if update_rules {
        return Ok(CliAction::UpdateRules {
            force: cli_args.force || reset_rules_alias,
            no_backup: cli_args.no_backup,
            backup: cli_args.backup || (reset_rules_alias && !cli_args.no_backup),
        });
    }
    if debug_wallpaper {
        return Ok(CliAction::DebugWallpaper);
    }

    cli_args.wallpaper = wallpaper_path.clone();

    Ok(CliAction::Run {
        cli_args,
        wallpaper_path,
        force_wizard,
    })
}
