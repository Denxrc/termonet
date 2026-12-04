//! Unified catalog assembly merging installed entries, local rules, and remote manifests.

use std::collections::HashMap;

use crate::error::Result;
use crate::template::ProgramRule;

use super::storage::is_entry_locally_modified;
use super::types::{is_version_compatible_parsed, parse_semver};
use super::{
    CatalogEntry, CatalogStatus, CatalogWithRules, InstalledEntry, RegistryProgram,
    RegistryService, RegistryTransport,
};

impl<T: RegistryTransport> RegistryService<T> {
    /// Merges installed state, cached remote indexes, and local custom rules into a catalog.
    pub fn catalog(&self) -> Result<(Vec<CatalogEntry>, Vec<String>)> {
        let (list, _rules, warnings) = self.catalog_with_rules()?;
        Ok((list, warnings))
    }

    /// Merges installed state, cached remote indexes, and local custom rules into a catalog,
    /// returning the loaded local `ProgramRule` map to avoid redundant disk reads by callers.
    pub fn catalog_with_rules(&self) -> Result<CatalogWithRules> {
        let (repos, mut warnings) = self.load_repos()?;
        let (manifests, cache_warnings) = self.load_cached_manifests(&repos);
        warnings.extend(cache_warnings);

        let parsed_current_ver = parse_semver(&self.current_version).ok();

        // Build O(1) first-wins lookup index: (repo_name, program_id) -> &RegistryProgram
        let mut prog_index: HashMap<(&str, &str), &RegistryProgram> = HashMap::new();
        for (repo_name, manifest) in &manifests {
            for p in &manifest.programs {
                prog_index
                    .entry((repo_name.as_str(), p.id.as_str()))
                    .or_insert(p);
            }
        }

        let installed = self.load_reconciled_installed_manifest()?;
        let installed_by_id: HashMap<&str, &InstalledEntry> = installed
            .installed
            .iter()
            .map(|e| (e.id.as_str(), e))
            .collect();

        let (local_rules, rule_warnings) =
            ProgramRule::load_all_with_warnings_from(Some(&self.paths.rules_dir))?;
        warnings.extend(rule_warnings);
        let local_by_id: HashMap<String, ProgramRule> = local_rules
            .into_iter()
            .map(|r| (r.effective_id(), r))
            .collect();

        let mut entries_by_id: HashMap<String, CatalogEntry> = HashMap::new();

        // 1. Add tracked installed entries pinned to their origin repo
        for entry in &installed.installed {
            let upstream = prog_index
                .get(&(entry.repo.as_str(), entry.id.as_str()))
                .copied();

            let locally_modified = is_entry_locally_modified(&self.paths, entry);
            let update_available = upstream.and_then(|u| {
                let compat = parsed_current_ver
                    .as_ref()
                    .and_then(|cur| is_version_compatible_parsed(&u.min_termonet_version, cur).ok())
                    .unwrap_or(false);
                if compat
                    && (u.rule_version > entry.rule_version
                        || u.template_version > entry.template_version)
                {
                    Some((u.rule_version, u.template_version))
                } else {
                    None
                }
            });

            let local_rule = local_by_id.get(&entry.id);
            let name = local_rule
                .map(|r| r.name.clone())
                .or_else(|| upstream.map(|u| u.name.clone()))
                .unwrap_or_else(|| entry.id.clone());

            entries_by_id.insert(
                entry.id.clone(),
                CatalogEntry {
                    id: entry.id.clone(),
                    name,
                    category: upstream.map(|u| u.category.clone()).unwrap_or_default(),
                    description: upstream.map(|u| u.description.clone()).unwrap_or_default(),
                    description_ru: upstream
                        .map(|u| u.description_ru.clone())
                        .unwrap_or_default(),
                    status: CatalogStatus::Installed {
                        repo: entry.repo.clone(),
                        update_available,
                        locally_modified,
                    },
                    output_path: local_rule.map(|r| r.output_path.to_string_lossy().to_string()),
                    target_config: local_rule
                        .and_then(|r| r.target_config.as_ref())
                        .map(|p| p.to_string_lossy().to_string()),
                    reload_cmd: local_rule.and_then(|r| r.reload_cmd.clone()),
                    min_termonet_version: upstream.map(|u| u.min_termonet_version.clone()),
                },
            );
        }

        // 2. Add untracked local custom rules
        for (id, rule) in &local_by_id {
            if installed_by_id.contains_key(id.as_str()) {
                continue;
            }
            entries_by_id.insert(
                id.clone(),
                CatalogEntry {
                    id: id.clone(),
                    name: rule.name.clone(),
                    category: "local".to_string(),
                    description: "Custom local rule".to_string(),
                    description_ru: "Пользовательское локальное правило".to_string(),
                    status: CatalogStatus::LocalCustom,
                    output_path: Some(rule.output_path.to_string_lossy().to_string()),
                    target_config: rule
                        .target_config
                        .as_ref()
                        .map(|p| p.to_string_lossy().to_string()),
                    reload_cmd: rule.reload_cmd.clone(),
                    min_termonet_version: None,
                },
            );
        }

        // 3. Add available uninstalled programs deduplicated by repo priority order
        for repo in repos.iter().filter(|r| r.enabled) {
            let Some(manifest) = manifests.get(&repo.name) else {
                continue;
            };
            for prog in &manifest.programs {
                if entries_by_id.contains_key(&prog.id) {
                    continue;
                }
                let compatible = parsed_current_ver
                    .as_ref()
                    .and_then(|cur| {
                        is_version_compatible_parsed(&prog.min_termonet_version, cur).ok()
                    })
                    .unwrap_or(false);
                entries_by_id.insert(
                    prog.id.clone(),
                    CatalogEntry {
                        id: prog.id.clone(),
                        name: prog.name.clone(),
                        category: prog.category.clone(),
                        description: prog.description.clone(),
                        description_ru: prog.description_ru.clone(),
                        status: CatalogStatus::Available {
                            repo: repo.name.clone(),
                            compatible,
                        },
                        output_path: None,
                        target_config: None,
                        reload_cmd: None,
                        min_termonet_version: Some(prog.min_termonet_version.clone()),
                    },
                );
            }
        }

        let mut list: Vec<CatalogEntry> = entries_by_id.into_values().collect();
        list.sort_by(|a, b| a.name.cmp(&b.name).then_with(|| a.id.cmp(&b.id)));
        Ok((list, local_by_id, warnings))
    }
}
