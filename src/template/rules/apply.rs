//! Rule rendering, safe target writing, and reload hook execution.

use std::borrow::Cow;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use crate::config::AppPaths;
use crate::core::GeneratedPalette;
use crate::error::Result;
use crate::template::backup::{ensure_master_backup, safe_write};
use crate::template::engine::TemplateEngine;

use super::ProgramRule;
use super::inject::inject_import_cow;
use super::safety::{
    HookTrustLevel, PathSafetyContext, check_target_path_safety, classify_reload_cmd,
};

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
        let canon_tpl_dir = safety_ctx.and_then(PathSafetyContext::canon_templates_dir);
        let template_content =
            self.load_template_content_with_canon(templates_dir, canon_tpl_dir)?;
        let rendered = engine.render_string_with_context(&template_content, ctx)?;

        let check_path = |p: &Path| -> Result<()> {
            if let Some(sctx) = safety_ctx {
                sctx.check_target_path(p)
            } else {
                check_target_path_safety(p)
            }
        };

        // 1. Write the rendered palette file (ephemeral generated target, no backup clutter needed)
        let output_dest = self.resolve_output_path();
        check_path(&output_dest)?;
        safe_write(&output_dest, &rendered, false)?;

        // 2. Inject import line into target config if configured
        if let (Some(target_path), Some(import_line)) =
            (self.resolve_target_config(), &self.import_line)
        {
            check_path(&target_path)?;
            let comment_style = self.effective_comment_style();

            let (target_existed, original_content) = match fs::symlink_metadata(&target_path) {
                Ok(_) => {
                    ensure_master_backup(&target_path, create_backups)?;
                    (true, fs::read_to_string(&target_path)?)
                }
                Err(e) if e.kind() == ErrorKind::NotFound => (false, String::new()),
                Err(e) => return Err(e.into()),
            };

            let updated_content = inject_import_cow(
                &original_content,
                import_line,
                self.import_position,
                comment_style,
            )?;

            // Fast-path: when target already existed and the marker block is byte-identical,
            // skip `safe_write` (avoids redundant lstat/stat and second file read).
            if !(target_existed && matches!(updated_content, Cow::Borrowed(_))) {
                safe_write(&target_path, &updated_content, create_backups)?;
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
