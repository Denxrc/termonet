//! Rule rendering, safe target writing, and reload hook execution.

use std::borrow::Cow;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::config::AppPaths;
use crate::core::GeneratedPalette;
use crate::error::{Result, TermonetError};
use crate::template::backup::{ensure_master_backup, safe_write};
use crate::template::engine::TemplateEngine;

use super::inject::inject_import_cow;
use super::loader::load_named_template_content_with_canon;
use super::patch_ini::render_and_patch_ini;
use super::patch_json::render_and_patch_json;
use super::patch_marker::render_and_patch_marker_block;
use super::safety::{HookTrustLevel, PathSafetyContext, classify_reload_cmd};
use super::{CommentStyle, ImportPosition, PatchFormat, ProgramRule, RuleFileTarget, WriteMode};

fn expand_tilde_path(path: &Path) -> PathBuf {
    AppPaths::expand_tilde(&path.to_string_lossy())
}

fn inject_target_import(
    target_path: &Path,
    import_line: &str,
    position: ImportPosition,
    comment_style: CommentStyle,
    create_backups: bool,
) -> Result<()> {
    let (target_existed, original_content) = match fs::symlink_metadata(target_path) {
        Ok(meta) => {
            if meta.is_dir() || fs::metadata(target_path).is_ok_and(|m| m.is_dir()) {
                return Err(TermonetError::Config(format!(
                    "Cannot inject import: destination {} is a directory",
                    target_path.display()
                )));
            }
            ensure_master_backup(target_path, create_backups)?;
            (true, fs::read_to_string(target_path)?)
        }
        Err(e) if e.kind() == ErrorKind::NotFound => (false, String::new()),
        Err(e) => return Err(e.into()),
    };

    let updated_content =
        inject_import_cow(&original_content, import_line, position, comment_style)?;

    // Fast-path: when target already existed and the marker block is byte-identical,
    // skip `safe_write` (avoids redundant lstat/stat and second file read).
    if !(target_existed && matches!(updated_content, Cow::Borrowed(_))) {
        safe_write(target_path, &updated_content, create_backups)?;
    }

    Ok(())
}

fn render_file_target(
    rule_name: &str,
    rule_id: &str,
    file: &RuleFileTarget,
    engine: &TemplateEngine,
    ctx: &minijinja::Value,
    templates_dir: Option<&Path>,
    canon_tpl_dir: Option<&Path>,
) -> Result<String> {
    match (&file.template, &file.content) {
        (Some(tpl_name), None) => {
            let tpl_src = load_named_template_content_with_canon(
                rule_id,
                tpl_name,
                templates_dir,
                canon_tpl_dir,
            )?;
            engine.render_string_with_context(&tpl_src, ctx)
        }
        (None, Some(inline)) => engine.render_string_with_context(inline, ctx),
        _ => Err(TermonetError::Config(format!(
            "Rule '{rule_name}' [[files]] entry for {} must specify either 'template' or 'content'",
            file.output_path.display()
        ))),
    }
}

impl ProgramRule {
    /// Renders the template in memory, writes the output color palette,
    /// and safely injects the import directive into target configuration file.
    /// If `create_backups` is true, creates `.bak` and `.original` files;
    /// if false, updates target files cleanly and directly without backup clutter.
    pub fn apply(
        &self,
        engine: &TemplateEngine,
        palette: &GeneratedPalette,
        is_dark: bool,
        create_backups: bool,
    ) -> Result<()> {
        let templates_dir = AppPaths::templates_dir().ok();
        self.apply_from_templates_dir(
            engine,
            palette,
            is_dark,
            create_backups,
            templates_dir.as_deref(),
        )
    }

    /// Renders and applies the template reading from an explicit templates directory.
    pub fn apply_from_templates_dir(
        &self,
        engine: &TemplateEngine,
        palette: &GeneratedPalette,
        is_dark: bool,
        create_backups: bool,
        templates_dir: Option<&Path>,
    ) -> Result<()> {
        let ctx = engine.build_context(palette, is_dark);
        self.apply_from_templates_dir_with_context(engine, &ctx, create_backups, templates_dir)
    }

    /// Renders and applies the template using a pre-built MiniJinja context `Value`
    /// so batch applies avoid rebuilding the context on every program rule.
    pub fn apply_from_templates_dir_with_context(
        &self,
        engine: &TemplateEngine,
        ctx: &minijinja::Value,
        create_backups: bool,
        templates_dir: Option<&Path>,
    ) -> Result<()> {
        self.apply_from_templates_dir_in_batch(engine, ctx, create_backups, templates_dir, None)
    }

    /// Renders and applies the template using a pre-built MiniJinja context and optional
    /// pre-resolved `PathSafetyContext` for batch execution.
    pub fn apply_from_templates_dir_in_batch(
        &self,
        engine: &TemplateEngine,
        ctx: &minijinja::Value,
        create_backups: bool,
        templates_dir: Option<&Path>,
        safety_ctx: Option<&PathSafetyContext>,
    ) -> Result<()> {
        self.validate()?;
        let is_dark = TemplateEngine::context_is_dark(ctx);

        let owned_safety_ctx;
        let effective_safety = match safety_ctx {
            Some(sctx) => sctx,
            None => {
                owned_safety_ctx = PathSafetyContext::resolve_with_templates_dir(templates_dir)?;
                &owned_safety_ctx
            }
        };
        let canon_tpl_dir = effective_safety.canon_templates_dir();

        // Pre-flight path safety check across every active destination before writing any file.
        let primary_output = if self.has_primary_target() {
            let dest = self.resolve_output_path();
            effective_safety.check_target_path(&dest)?;
            let target_cfg = if self.import_line.is_some() {
                let resolved = self.resolve_target_config();
                if let Some(ref cfg_path) = resolved {
                    effective_safety.check_target_path(cfg_path)?;
                }
                resolved
            } else {
                None
            };
            Some((dest, target_cfg))
        } else {
            None
        };

        for file in &self.files {
            if !file.when.matches(is_dark) {
                continue;
            }
            let dest = expand_tilde_path(&file.output_path);
            effective_safety.check_target_path(&dest)?;
            if let (Some(target_cfg), Some(_)) = (&file.target_config, &file.import_line) {
                let target_path = expand_tilde_path(target_cfg);
                effective_safety.check_target_path(&target_path)?;
            }
        }

        for patch in &self.patches {
            if !patch.when.matches(is_dark) {
                continue;
            }
            let dest = expand_tilde_path(&patch.path);
            effective_safety.check_target_path(&dest)?;
        }

        // 1. Primary target (if configured)
        if let Some((output_dest, primary_target_cfg)) = primary_output {
            let template_content =
                self.load_template_content_with_canon(templates_dir, canon_tpl_dir)?;
            let rendered = engine.render_string_with_context(&template_content, ctx)?;
            safe_write(&output_dest, &rendered, false)?;

            if let (Some(target_path), Some(import_line)) =
                (primary_target_cfg.as_deref(), self.import_line.as_deref())
            {
                inject_target_import(
                    target_path,
                    import_line,
                    self.import_position,
                    self.effective_comment_style(),
                    create_backups,
                )?;
            }
        }

        let rule_id = self.effective_id();

        // 2. Additional [[files]] targets matching active dark/light mode
        for file in &self.files {
            if !file.when.matches(is_dark) {
                continue;
            }
            let dest = expand_tilde_path(&file.output_path);
            let should_write = match file.write_mode {
                WriteMode::Overwrite => true,
                WriteMode::CreateIfMissing => match fs::symlink_metadata(&dest) {
                    Ok(meta) => {
                        if meta.is_dir() || fs::metadata(&dest).is_ok_and(|m| m.is_dir()) {
                            return Err(TermonetError::Config(format!(
                                "Cannot write file: destination {} is a directory",
                                dest.display()
                            )));
                        }
                        false
                    }
                    Err(e) if e.kind() == ErrorKind::NotFound => true,
                    Err(e) => return Err(e.into()),
                },
            };

            if should_write {
                let rendered = render_file_target(
                    &self.name,
                    &rule_id,
                    file,
                    engine,
                    ctx,
                    templates_dir,
                    canon_tpl_dir,
                )?;
                safe_write(&dest, &rendered, false)?;
            }

            if let (Some(target_cfg), Some(import_line)) = (&file.target_config, &file.import_line)
            {
                let target_path = expand_tilde_path(target_cfg);
                let comment_style = file
                    .comment_style
                    .unwrap_or_else(|| CommentStyle::from_path(&target_path));
                inject_target_import(
                    &target_path,
                    import_line,
                    file.import_position,
                    comment_style,
                    create_backups,
                )?;
            }
        }

        // 3. Structured and marker-block [[patches]] matching active dark/light mode.
        // Group patches targeting the same destination path so multi-patch rules read,
        // back up (.original/.bak), and write each destination file at most once.
        let mut patch_groups: Vec<(PathBuf, Vec<&super::RulePatch>)> = Vec::new();
        for patch in &self.patches {
            if !patch.when.matches(is_dark) {
                continue;
            }
            let dest = expand_tilde_path(&patch.path);
            if let Some((_, group)) = patch_groups.iter_mut().find(|(p, _)| *p == dest) {
                group.push(patch);
            } else {
                patch_groups.push((dest, vec![patch]));
            }
        }

        for (dest, group) in patch_groups {
            let (existed, original) = match fs::symlink_metadata(&dest) {
                Ok(meta) => {
                    if meta.is_dir() || fs::metadata(&dest).is_ok_and(|m| m.is_dir()) {
                        return Err(TermonetError::Config(format!(
                            "Cannot patch file: destination {} is a directory",
                            dest.display()
                        )));
                    }
                    (true, fs::read_to_string(&dest)?)
                }
                Err(e) if e.kind() == ErrorKind::NotFound => (false, String::new()),
                Err(e) => return Err(e.into()),
            };

            let mut file_available = existed;
            let mut buffer = original;
            let mut modified = false;

            for patch in group {
                if !file_available {
                    if !patch.create_if_missing {
                        continue;
                    }
                    buffer = match patch.format {
                        PatchFormat::Json => "{}\n".to_string(),
                        PatchFormat::Ini | PatchFormat::MarkerBlock => String::new(),
                    };
                    file_available = true;
                    modified = true;
                }

                let updated = match patch.format {
                    PatchFormat::Ini => render_and_patch_ini(&buffer, patch, engine, ctx)?,
                    PatchFormat::Json => render_and_patch_json(&buffer, patch, engine, ctx)?,
                    PatchFormat::MarkerBlock => render_and_patch_marker_block(
                        &buffer,
                        &rule_id,
                        patch,
                        &dest,
                        engine,
                        ctx,
                        templates_dir,
                        canon_tpl_dir,
                    )?,
                };
                if let Cow::Owned(next) = updated {
                    buffer = next;
                    modified = true;
                }
            }

            if file_available && (!existed || modified) {
                if existed {
                    ensure_master_backup(&dest, create_backups)?;
                }
                safe_write(&dest, &buffer, create_backups)?;
            }
        }

        Ok(())
    }

    /// Returns the non-empty trimmed reload command if configured.
    #[must_use]
    pub fn effective_reload_cmd(&self) -> Option<&str> {
        self.reload_cmd
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
    }

    /// Safely executes an arbitrary shell reload command in its own process group with a 2-second timeout.
    /// Rejects `HookTrustLevel::Red` commands unconditionally before spawning `sh`.
    /// Returns `true` if the process spawned and completed with a successful exit status.
    pub fn execute_hook_command(cmd: &str) -> bool {
        let trimmed = cmd.trim();
        if trimmed.is_empty() || classify_reload_cmd(trimmed) == HookTrustLevel::Red {
            return false;
        }
        crate::process::run_shell_in_process_group(trimmed, std::time::Duration::from_secs(2))
    }

    /// Spawns a reload command in its own process group and reaps it on a bounded background thread.
    /// Rejects `HookTrustLevel::Red` commands unconditionally before spawning `sh`.
    /// Returns `true` if the command was non-empty and successfully spawned.
    pub fn spawn_hook_detached(cmd: &str) -> bool {
        let trimmed = cmd.trim();
        if trimmed.is_empty() || classify_reload_cmd(trimmed) == HookTrustLevel::Red {
            return false;
        }
        crate::process::spawn_shell_detached_bounded(trimmed, std::time::Duration::from_secs(2))
    }

    /// Safely executes this rule's reload hook command synchronously if defined.
    /// Returns `true` if the hook command was executed successfully.
    pub fn execute_reload_hook(&self) -> bool {
        if let Some(cmd) = self.effective_reload_cmd() {
            Self::execute_hook_command(cmd)
        } else {
            false
        }
    }

    /// Spawns this rule's reload hook command without blocking the UI thread.
    /// Returns `true` if a non-empty hook command was spawned.
    pub fn spawn_reload_hook_detached(&self) -> bool {
        if let Some(cmd) = self.effective_reload_cmd() {
            Self::spawn_hook_detached(cmd)
        } else {
            false
        }
    }

    /// Renders the template, writes output files, updates target dotfiles,
    /// and optionally triggers the configured reload hook synchronously.
    /// Returns `Ok(true)` if the hook was executed successfully, or `Ok(false)` otherwise.
    pub fn apply_with_hook(
        &self,
        engine: &TemplateEngine,
        palette: &GeneratedPalette,
        is_dark: bool,
        create_backups: bool,
        run_hook: bool,
    ) -> Result<bool> {
        self.apply(engine, palette, is_dark, create_backups)?;
        if run_hook {
            Ok(self.execute_reload_hook())
        } else {
            Ok(false)
        }
    }

    /// Renders the template, writes output files, updates target dotfiles,
    /// and optionally triggers the reload hook asynchronously without blocking the TUI.
    pub fn apply_with_hook_detached(
        &self,
        engine: &TemplateEngine,
        palette: &GeneratedPalette,
        is_dark: bool,
        create_backups: bool,
        run_hook: bool,
    ) -> Result<bool> {
        let templates_dir = AppPaths::templates_dir().ok();
        self.apply_with_hook_detached_from(
            engine,
            palette,
            is_dark,
            create_backups,
            run_hook,
            templates_dir.as_deref(),
        )
    }

    /// Renders and applies the template from an explicit templates directory,
    /// optionally spawning the reload hook asynchronously.
    pub fn apply_with_hook_detached_from(
        &self,
        engine: &TemplateEngine,
        palette: &GeneratedPalette,
        is_dark: bool,
        create_backups: bool,
        run_hook: bool,
        templates_dir: Option<&Path>,
    ) -> Result<bool> {
        let ctx = engine.build_context(palette, is_dark);
        self.apply_with_hook_detached_with_context(
            engine,
            &ctx,
            create_backups,
            run_hook,
            templates_dir,
            None,
        )
    }

    /// Renders and applies the template using a pre-built MiniJinja context `Value`,
    /// optionally spawning the reload hook asynchronously.
    pub fn apply_with_hook_detached_with_context(
        &self,
        engine: &TemplateEngine,
        ctx: &minijinja::Value,
        create_backups: bool,
        run_hook: bool,
        templates_dir: Option<&Path>,
        safety_ctx: Option<&PathSafetyContext>,
    ) -> Result<bool> {
        self.apply_from_templates_dir_in_batch(
            engine,
            ctx,
            create_backups,
            templates_dir,
            safety_ctx,
        )?;
        if run_hook {
            Ok(self.spawn_reload_hook_detached())
        } else {
            Ok(false)
        }
    }
}
