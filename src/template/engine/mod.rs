//! MiniJinja template rendering environment and custom color filters.

mod filters;
#[cfg(test)]
mod tests;
mod views;

use std::collections::HashMap;
use std::sync::RwLock;

use minijinja::{Environment, UndefinedBehavior, Value};

use crate::core::GeneratedPalette;
use crate::error::{Result, TermonetError};

use filters::register_filters;
use views::{MaterialSchemeView, RgbColorView, TemplateContext, TerminalPaletteView};

const MAX_CACHED_TEMPLATES: usize = 512;

struct TemplateCache {
    env: Environment<'static>,
    keys: HashMap<String, String>,
    next_id: u64,
}

/// Thread-safe wrapper around `minijinja::Environment` configured with Termonet helpers.
pub struct TemplateEngine {
    cache: RwLock<TemplateCache>,
}

impl TemplateEngine {
    /// Initializes a new template engine with custom formatting filters and SemiStrict mode.
    #[must_use]
    pub fn new() -> Self {
        let mut env = Environment::new();
        env.set_undefined_behavior(UndefinedBehavior::SemiStrict);
        register_filters(&mut env);

        Self {
            cache: RwLock::new(TemplateCache {
                env,
                keys: HashMap::new(),
                next_id: 0,
            }),
        }
    }

    /// Validates MiniJinja template syntax without rendering it.
    ///
    /// # Errors
    /// Returns `TermonetError::Template` if template parsing fails.
    pub fn validate_syntax(&self, template_source: &str) -> Result<()> {
        let guard = self
            .cache
            .read()
            .map_err(|e| TermonetError::Template(format!("Template cache lock poisoned: {e}")))?;
        let _ = guard
            .env
            .template_from_str(template_source)
            .map_err(|e| TermonetError::Template(e.to_string()))?;
        Ok(())
    }

    /// Renders a template string in-memory using the provided palette and active theme mode.
    ///
    /// # Errors
    /// Returns `TermonetError::Template` if rendering or template parsing fails.
    pub fn render_string(
        &self,
        template_source: &str,
        palette: &GeneratedPalette,
        is_dark: bool,
    ) -> Result<String> {
        let light_val = Value::from(minijinja::value::Serde(MaterialSchemeView::from(
            &palette.light,
        )));
        let dark_val = Value::from(minijinja::value::Serde(MaterialSchemeView::from(
            &palette.dark,
        )));
        let active_val = if is_dark {
            dark_val.clone()
        } else {
            light_val.clone()
        };

        let term_dark_val = Value::from(minijinja::value::Serde(TerminalPaletteView::from(
            &palette.terminal,
        )));
        let term_light_val = Value::from(minijinja::value::Serde(TerminalPaletteView::from(
            &palette.terminal_light,
        )));
        let active_term_val = if is_dark {
            term_dark_val.clone()
        } else {
            term_light_val.clone()
        };

        let ctx = Value::from(minijinja::value::Serde(TemplateContext {
            seed_color: Value::from(minijinja::value::Serde(RgbColorView::from(
                palette.seed_color,
            ))),
            light: light_val,
            dark: dark_val,
            active: active_val.clone(),
            theme: active_val,
            terminal: active_term_val,
            terminal_dark: term_dark_val,
            terminal_light: term_light_val,
        }));

        // Fast read path when template is already compiled and cached
        if let Ok(read_guard) = self.cache.read()
            && let Some(key) = read_guard.keys.get(template_source)
            && let Ok(tmpl) = read_guard.env.get_template(key)
        {
            return tmpl
                .render(ctx)
                .map_err(|e| TermonetError::Template(e.to_string()));
        }

        // Cache miss: compile and store template under write lock
        let mut write_guard = self
            .cache
            .write()
            .map_err(|e| TermonetError::Template(format!("Template cache lock poisoned: {e}")))?;
        if !write_guard.keys.contains_key(template_source) {
            if write_guard.keys.len() >= MAX_CACHED_TEMPLATES {
                write_guard.keys.clear();
                write_guard.env.clear_templates();
            }
            let key = format!("t_{}", write_guard.next_id);
            write_guard.next_id += 1;
            write_guard
                .env
                .add_template_owned(key.clone(), template_source.to_string())
                .map_err(|e| TermonetError::Template(e.to_string()))?;
            write_guard.keys.insert(template_source.to_string(), key);
        }
        let key = &write_guard.keys[template_source];
        let tmpl = write_guard
            .env
            .get_template(key)
            .map_err(|e| TermonetError::Template(e.to_string()))?;
        tmpl.render(ctx)
            .map_err(|e| TermonetError::Template(e.to_string()))
    }
}

impl Default for TemplateEngine {
    fn default() -> Self {
        Self::new()
    }
}
