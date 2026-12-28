//! Disk rule discovery, template path containment validation, and version header parsing.

use std::fs;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

use crate::config::AppPaths;
use crate::error::{Result, TermonetError};
use crate::i18n::render_tpl;

use super::ProgramRule;
use super::safety::sanitize_rule_id;

/// Validates and resolves `template_name` strictly inside `templates_dir`, rejecting
/// absolute paths, parent traversal (`..`), and symlinks escaping `templates_dir`.
pub(crate) fn resolve_named_template_path_with_canon(
    rule_id: &str,
    template_name: &str,
    templates_dir: &Path,
    precomputed_canon_dir: Option<&Path>,
) -> Result<PathBuf> {
    let te = &crate::i18n::current().err.template;
    let rel = Path::new(template_name);
    if template_name.is_empty() || !rel.components().all(|c| matches!(c, Component::Normal(_))) {
        return Err(TermonetError::Template(render_tpl(
            te.unsafe_template_path,
            &[("{tpl}", template_name), ("{rule}", rule_id)],
        )));
    }

    let file_path = templates_dir.join(rel);
    let meta = fs::symlink_metadata(&file_path).map_err(|e| {
        if e.kind() == ErrorKind::NotFound {
            TermonetError::Template(render_tpl(
                te.template_not_found,
                &[("{tpl}", template_name), ("{rule}", rule_id)],
            ))
        } else {
            TermonetError::Io(e)
        }
    })?;

    if meta.file_type().is_symlink() {
        return Err(TermonetError::Template(render_tpl(
            te.symlink_template_refused,
            &[("{tpl}", template_name), ("{rule}", rule_id)],
        )));
    }
    if !meta.is_file() {
        return Err(TermonetError::Template(render_tpl(
            te.template_not_regular_file,
            &[("{path}", &file_path.display().to_string())],
        )));
    }

    let owned_canon;
    let canon_dir = match precomputed_canon_dir {
        Some(c) => c,
        None => {
            owned_canon = fs::canonicalize(templates_dir)?;
            owned_canon.as_path()
        }
    };
    let canon_file = fs::canonicalize(&file_path)?;
    if !canon_file.starts_with(canon_dir) {
        return Err(TermonetError::Template(render_tpl(
            te.template_escapes_dir,
            &[("{tpl}", template_name)],
        )));
    }

    Ok(canon_file)
}

/// Loads raw template content for `template_name` strictly from `templates_dir`.
pub(crate) fn load_named_template_content_with_canon(
    rule_id: &str,
    template_name: &str,
    templates_dir: Option<&Path>,
    precomputed_canon_dir: Option<&Path>,
) -> Result<String> {
    let Some(dir) = templates_dir else {
        return Err(TermonetError::Template(render_tpl(
            crate::i18n::current().err.template.template_not_found,
            &[("{tpl}", template_name), ("{rule}", rule_id)],
        )));
    };
    let file_path =
        resolve_named_template_path_with_canon(rule_id, template_name, dir, precomputed_canon_dir)?;
    fs::read_to_string(&file_path).map_err(TermonetError::from)
}

impl ProgramRule {
    /// Loads all available program rules from the user rules directory on disk.
    pub fn load_all() -> Result<Vec<Self>> {
        let (rules, _warnings) = Self::load_all_with_warnings()?;
        Ok(rules)
    }

    /// Loads all available program rules and collects non-fatal warnings for any malformed user rule files.
    pub fn load_all_with_warnings() -> Result<(Vec<Self>, Vec<String>)> {
        match AppPaths::rules_dir() {
            Ok(rules_dir) => Self::load_all_with_warnings_from(Some(rules_dir.as_path())),
            Err(e) => Ok((
                Vec::new(),
                vec![render_tpl(
                    crate::i18n::current().err.template.warn_resolve_rules_dir,
                    &[("{err}", &e.display_current().to_string())],
                )],
            )),
        }
    }

    /// Loads rules from an explicit user rules directory on disk,
    /// returning non-fatal warnings for any malformed `.toml` files or directory read errors.
    pub fn load_all_with_warnings_from(
        rules_dir: Option<&Path>,
    ) -> Result<(Vec<Self>, Vec<String>)> {
        let mut rules_map: std::collections::HashMap<String, Self> =
            std::collections::HashMap::new();
        let mut warnings = Vec::new();

        // Scan user's rules directory
        if let Some(rules_dir) = rules_dir {
            match fs::read_dir(rules_dir) {
                Ok(entries) => {
                    let mut paths = Vec::new();
                    for entry_res in entries {
                        match entry_res {
                            Ok(entry) => {
                                let p = entry.path();
                                if p.extension().is_some_and(|ext| ext == "toml") {
                                    paths.push(p);
                                }
                            }
                            Err(e) => warnings.push(render_tpl(
                                crate::i18n::current().err.template.warn_inspect_entry,
                                &[
                                    ("{dir}", &rules_dir.display().to_string()),
                                    ("{err}", &e.to_string()),
                                ],
                            )),
                        }
                    }
                    paths.sort();

                    for path in paths {
                        let stem_id = path
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .map(sanitize_rule_id)
                            .unwrap_or_default();
                        match fs::read_to_string(&path) {
                            Ok(content) => match Self::from_toml(&content) {
                                Ok(mut user_rule) => {
                                    if !stem_id.is_empty() {
                                        user_rule.id = stem_id;
                                    }
                                    let key = user_rule.effective_id();
                                    if rules_map.contains_key(&key) {
                                        warnings.push(render_tpl(
                                            crate::i18n::current().err.template.warn_rule_collision,
                                            &[
                                                ("{id}", &key),
                                                ("{path}", &path.display().to_string()),
                                            ],
                                        ));
                                    }
                                    rules_map.insert(key, user_rule);
                                }
                                Err(e) => warnings.push(render_tpl(
                                    crate::i18n::current().err.template.warn_parse_rule,
                                    &[
                                        ("{path}", &path.display().to_string()),
                                        ("{err}", &e.display_current().to_string()),
                                    ],
                                )),
                            },
                            Err(e) => warnings.push(render_tpl(
                                crate::i18n::current().err.template.warn_read_rule,
                                &[
                                    ("{path}", &path.display().to_string()),
                                    ("{err}", &e.to_string()),
                                ],
                            )),
                        }
                    }
                }
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => warnings.push(render_tpl(
                    crate::i18n::current().err.template.warn_read_rules_dir,
                    &[
                        ("{dir}", &rules_dir.display().to_string()),
                        ("{err}", &e.to_string()),
                    ],
                )),
            }
        }

        let mut rules: Vec<_> = rules_map.into_values().collect();
        rules.sort_by(|a, b| {
            a.name
                .cmp(&b.name)
                .then_with(|| a.effective_id().cmp(&b.effective_id()))
        });
        Ok((rules, warnings))
    }

    /// Validates and resolves `self.template` strictly inside `templates_dir`, rejecting
    /// absolute paths, parent traversal (`..`), and symlinks escaping `templates_dir`.
    pub fn resolve_template_path_in(&self, templates_dir: &Path) -> Result<PathBuf> {
        self.resolve_template_path_with_canon(templates_dir, None)
    }

    /// Validates and resolves `self.template` strictly inside `templates_dir`, optionally reusing
    /// a pre-canonicalized `canon_dir` across a batch of rules.
    pub(crate) fn resolve_template_path_with_canon(
        &self,
        templates_dir: &Path,
        precomputed_canon_dir: Option<&Path>,
    ) -> Result<PathBuf> {
        resolve_named_template_path_with_canon(
            &self.effective_id(),
            &self.template,
            templates_dir,
            precomputed_canon_dir,
        )
    }

    /// Retrieves the raw template content for this rule from the user templates directory.
    pub fn load_template_content(&self) -> Result<String> {
        let templates_dir = AppPaths::templates_dir().ok();
        self.load_template_content_from(templates_dir.as_deref())
    }

    /// Retrieves template content strictly from an explicit templates directory on disk.
    pub fn load_template_content_from(&self, templates_dir: Option<&Path>) -> Result<String> {
        self.load_template_content_with_canon(templates_dir, None)
    }

    pub(crate) fn load_template_content_with_canon(
        &self,
        templates_dir: Option<&Path>,
        precomputed_canon_dir: Option<&Path>,
    ) -> Result<String> {
        load_named_template_content_with_canon(
            &self.effective_id(),
            &self.template,
            templates_dir,
            precomputed_canon_dir,
        )
    }
}
