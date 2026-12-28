//! CLI subcommand handlers for registry management (`--list-rules`, `--install`, `--remove-rule`, `--update-rules`).

use super::parser::apply_backup_flags;
use crate::config::{AppConfig, Language};
use crate::error::{Result, TermonetError};
use crate::i18n::{active_language, get_translations, render_tpl};
use crate::registry::{CatalogStatus, RegistryService, RegistryTransport};
use crate::template::HookTrustLevel;
use std::io::{BufRead, Write};
use std::path::Path;

pub fn handle_list_rules() -> Result<()> {
    let service = RegistryService::from_system_paths()?;
    service.ensure_default_repo_config()?;
    let lang = active_language();
    let tr = get_translations(lang);

    if let Err(err) = service.sync_indexes_if_empty() {
        eprintln!(
            "{}",
            render_tpl(
                tr.cli.reg_warn_fetch_index,
                &[("{err}", &err.display_with(tr).to_string())],
            )
        );
    }

    let (catalog, warnings) = service.catalog()?;
    for warn in warnings {
        eprintln!("{} {}", tr.cli.reg_warn_prefix, warn);
    }

    if catalog.is_empty() {
        println!("{}", tr.cli.reg_no_programs);
        return Ok(());
    }

    for entry in catalog {
        let badge = match &entry.status {
            CatalogStatus::Installed {
                repo,
                update_available: Some((rv, tv)),
                locally_modified: true,
            } => {
                let installed = render_tpl(tr.cli.reg_badge_installed, &[("{repo}", repo)]);
                let update = if *tv == 0 {
                    render_tpl(tr.cli.reg_badge_update_rule, &[("{rv}", &rv.to_string())])
                } else {
                    render_tpl(
                        tr.cli.reg_badge_update_rule_tpl,
                        &[("{rv}", &rv.to_string()), ("{tv}", &tv.to_string())],
                    )
                };
                format!("{installed} {update} {}", tr.cli.reg_badge_modified)
            }
            CatalogStatus::Installed {
                repo,
                update_available: Some((rv, tv)),
                locally_modified: false,
            } => {
                let installed = render_tpl(tr.cli.reg_badge_installed, &[("{repo}", repo)]);
                let update = if *tv == 0 {
                    render_tpl(tr.cli.reg_badge_update_rule, &[("{rv}", &rv.to_string())])
                } else {
                    render_tpl(
                        tr.cli.reg_badge_update_rule_tpl,
                        &[("{rv}", &rv.to_string()), ("{tv}", &tv.to_string())],
                    )
                };
                format!("{installed} {update}")
            }
            CatalogStatus::Installed {
                repo,
                update_available: None,
                locally_modified: true,
            } => format!(
                "{} {}",
                render_tpl(tr.cli.reg_badge_installed, &[("{repo}", repo)]),
                tr.cli.reg_badge_modified
            ),
            CatalogStatus::Installed {
                repo,
                update_available: None,
                locally_modified: false,
            } => render_tpl(tr.cli.reg_badge_installed, &[("{repo}", repo)]),
            CatalogStatus::Available {
                repo,
                compatible: true,
            } => render_tpl(tr.cli.reg_badge_available, &[("{repo}", repo)]),
            CatalogStatus::Available {
                repo,
                compatible: false,
            } => {
                let req = entry
                    .min_termonet_version
                    .as_deref()
                    .unwrap_or(tr.cli.reg_badge_newer);
                format!(
                    "{} {}",
                    render_tpl(tr.cli.reg_badge_available, &[("{repo}", repo)]),
                    render_tpl(tr.cli.reg_badge_requires, &[("{ver}", req)])
                )
            }
            CatalogStatus::LocalCustom => tr.cli.reg_badge_local.to_string(),
        };

        let raw_desc = if lang == Language::Ru && !entry.description_ru.is_empty() {
            &entry.description_ru
        } else {
            &entry.description
        };
        let desc = if raw_desc.is_empty() {
            String::new()
        } else {
            format!(" - {raw_desc}")
        };
        println!("  {:<16} {:<20} {}{}", entry.id, entry.name, badge, desc);
    }

    Ok(())
}

pub fn handle_sync_repos() -> Result<()> {
    let service = RegistryService::from_system_paths()?;
    service.ensure_default_repo_config()?;
    let warnings = service.sync_indexes()?;
    let lang = active_language();
    let tr = get_translations(lang);
    println!("{}", tr.cli.reg_repos_synced);
    for warn in warnings {
        eprintln!("{} {}", tr.cli.reg_warn_prefix, warn);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn execute_install_with_io<T: RegistryTransport, R: BufRead, W: Write>(
    service: &RegistryService<T>,
    specs: &[String],
    yes: bool,
    force: bool,
    config: &mut AppConfig,
    config_file: &Path,
    reader: &mut R,
    writer: &mut W,
) -> Result<bool> {
    let prepared = service.prepare_install(specs, force)?;
    if prepared.is_empty() {
        return Ok(false);
    }
    let tr = get_translations(active_language());

    writeln!(writer, "{}", tr.cli.reg_install_header)?;
    for item in &prepared {
        let p = &item.preview;
        if p.template_version == 0 {
            writeln!(
                writer,
                "{}",
                render_tpl(
                    tr.cli.reg_install_item_rule,
                    &[
                        ("{id}", &p.id),
                        ("{name}", &p.name),
                        ("{repo}", &p.repo),
                        ("{rv}", &p.rule_version.to_string()),
                    ],
                )
            )?;
        } else {
            writeln!(
                writer,
                "{}",
                render_tpl(
                    tr.cli.reg_install_item_rule_tpl,
                    &[
                        ("{id}", &p.id),
                        ("{name}", &p.name),
                        ("{repo}", &p.repo),
                        ("{rv}", &p.rule_version.to_string()),
                        ("{tv}", &p.template_version.to_string()),
                    ],
                )
            )?;
        }
        if let Some(ref out) = p.output_path {
            writeln!(writer, "      output_path:   {out}")?;
        }
        if let Some(ref target) = p.target_config {
            writeln!(writer, "      target_config: {target}")?;
        }
        for file in &p.extra_files {
            writeln!(writer, "      extra_file:    {}", file.display_summary())?;
            if let Some(ref target) = file.target_config {
                writeln!(writer, "        target_config: {target}")?;
            }
        }
        for patch_summary in crate::registry::grouped_patch_summaries(&p.patches) {
            writeln!(writer, "      patch:         {patch_summary}")?;
        }
        if let Some(ref cmd) = p.reload_cmd {
            if p.reload_trust == HookTrustLevel::Yellow {
                writeln!(
                    writer,
                    "{}",
                    render_tpl(tr.cli.reg_install_warn_hook_yellow, &[("{cmd}", cmd)])
                )?;
            } else {
                writeln!(
                    writer,
                    "{}",
                    render_tpl(tr.cli.reg_install_warn_hook, &[("{cmd}", cmd)])
                )?;
            }
        }
        if p.has_local_conflict {
            writeln!(writer, "{}", tr.cli.reg_install_warn_conflict)?;
        }
    }

    if !yes {
        write!(writer, "{}", tr.cli.reg_install_prompt)?;
        writer.flush()?;
        let mut answer = String::new();
        reader.read_line(&mut answer)?;
        let confirmed = matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes");
        if !confirmed {
            writeln!(writer, "{}", tr.cli.reg_install_cancelled)?;
            return Ok(false);
        }
    }
    let prev_enabled = config.enabled_programs.clone();
    let previously_installed = service.installed_program_ids()?;
    let installed_ids = service.commit_install(&prepared, force, config.create_backups)?;
    let newly_installed_ids: Vec<String> = installed_ids
        .iter()
        .filter(|id| !previously_installed.contains(id.as_str()))
        .cloned()
        .collect();
    for id in &installed_ids {
        if !config
            .enabled_programs
            .iter()
            .any(|p| p.eq_ignore_ascii_case(id))
        {
            config.enabled_programs.push(id.clone());
        }
    }
    if let Err(err) = config.save_to_path(config_file) {
        config.enabled_programs = prev_enabled;
        for id in &newly_installed_ids {
            let _ = service.remove_program(id);
        }
        let rules_dbg = format!("{newly_installed_ids:?}");
        return Err(TermonetError::Config(render_tpl(
            tr.err.cli.install_save_rollback_failed,
            &[
                ("{path}", &config_file.display().to_string()),
                ("{rules}", &rules_dbg),
                ("{err}", &err.display_with(tr).to_string()),
            ],
        )));
    }

    for id in &installed_ids {
        writeln!(
            writer,
            "{}",
            render_tpl(tr.cli.reg_install_ok, &[("{id}", id)])
        )?;
    }
    Ok(true)
}

pub fn execute_remove_rule_with_io<T: RegistryTransport, R: BufRead, W: Write>(
    service: &RegistryService<T>,
    id: &str,
    yes: bool,
    config: &mut AppConfig,
    config_file: &Path,
    reader: &mut R,
    writer: &mut W,
) -> Result<bool> {
    crate::registry::validate_program_id(id)?;
    let tr = get_translations(active_language());

    if !yes {
        write!(
            writer,
            "{}",
            render_tpl(tr.cli.reg_remove_prompt, &[("{id}", id)])
        )?;
        writer.flush()?;
        let mut answer = String::new();
        reader.read_line(&mut answer)?;
        let confirmed = matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes");
        if !confirmed {
            writeln!(writer, "{}", tr.cli.reg_remove_cancelled)?;
            return Ok(false);
        }
    }

    service.remove_program(id)?;
    config
        .enabled_programs
        .retain(|p| !p.eq_ignore_ascii_case(id));
    config.save_to_path(config_file)?;
    writeln!(
        writer,
        "{}",
        render_tpl(tr.cli.reg_remove_ok, &[("{id}", id)])
    )?;
    Ok(true)
}

pub fn handle_update_rules(force: bool, no_backup: bool, backup: bool) -> Result<()> {
    let mut cfg = AppConfig::load()?.unwrap_or_default();
    apply_backup_flags(&mut cfg, no_backup, backup);
    let tr = get_translations(active_language());
    let service = RegistryService::from_system_paths()?;
    service.ensure_default_repo_config()?;

    let report = service.update_installed(force, cfg.create_backups)?;
    println!("{}", tr.cli.reg_update_header);
    for item in &report.updated {
        println!("{}", render_tpl(tr.cli.reg_update_ok, &[("{item}", item)]));
    }
    for item in &report.skipped_modified {
        eprintln!(
            "{}",
            render_tpl(tr.cli.reg_update_skip_modified, &[("{item}", item)])
        );
    }
    for item in &report.skipped_hook_changed {
        eprintln!(
            "{}",
            render_tpl(tr.cli.reg_update_skip_hook, &[("{item}", item)])
        );
    }
    for item in &report.skipped_incompatible {
        eprintln!(
            "{}",
            render_tpl(tr.cli.reg_update_skip_incompat, &[("{item}", item)])
        );
    }
    for err in &report.errors {
        eprintln!("  ! {} {err}", tr.cli.reg_warn_prefix);
    }
    if report.updated.is_empty()
        && report.skipped_modified.is_empty()
        && report.skipped_hook_changed.is_empty()
        && report.skipped_incompatible.is_empty()
    {
        println!("{}", tr.cli.reg_update_all_up_to_date);
    }
    Ok(())
}
