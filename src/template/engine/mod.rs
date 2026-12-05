//! MiniJinja template rendering environment and custom color filters.

mod filters;
#[cfg(test)]
mod tests;
mod views;

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::RwLock;

use minijinja::{Environment, UndefinedBehavior, Value};

use crate::core::GeneratedPalette;
use crate::error::{Result, TermonetError};

use filters::register_filters;
use views::PaletteContextObject;

const MAX_CACHED_TEMPLATES: usize = 512;

fn hash_template_source(source: &str) -> u64 {
    let mut hasher = DefaultHasher::new();
    source.len().hash(&mut hasher);
    source.hash(&mut hasher);
    hasher.finish()
}

struct TemplateCache {
    env: Environment<'static>,
    /// Maps `(source_hash)` -> cached template IDs stored inside `env`, avoiding a duplicate
    /// copy of the full template source string while verifying exact equality via `tmpl.source()`.
    buckets: HashMap<u64, Vec<String>>,
    cached_count: usize,
    next_id: u64,
}

impl TemplateCache {
    fn find_compiled(&self, hash: u64, source: &str) -> Option<minijinja::Template<'_, '_>> {
        let keys = self.buckets.get(&hash)?;
        for key in keys {
            if let Ok(tmpl) = self.env.get_template(key)
                && tmpl.source() == source
            {
                return Some(tmpl);
            }
        }
        None
    }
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
                buckets: HashMap::new(),
                cached_count: 0,
                next_id: 0,
            }),
        }
    }

    /// Builds a reusable lazy MiniJinja context `Value` for a `(palette, is_dark)` pair.
    /// Build once per apply batch and share across all program templates.
    #[must_use]
    pub fn build_context(&self, palette: &GeneratedPalette, is_dark: bool) -> Value {
        PaletteContextObject::from_palette(palette, is_dark)
    }

    /// Reads the `is_dark` flag from a MiniJinja context `Value`, defaulting to `true` only if undefined.
    #[cfg_attr(not(test), allow(dead_code))]
    #[must_use]
    pub(crate) fn context_is_dark(ctx: &Value) -> bool {
        match ctx.get_attr("is_dark") {
            Ok(val) if !val.is_undefined() => val.is_true(),
            _ => true,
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

    /// Renders a template string in-memory using a pre-built MiniJinja context `Value`.
    ///
    /// # Errors
    /// Returns `TermonetError::Template` if rendering or template parsing fails.
    pub fn render_string_with_context(&self, template_source: &str, ctx: &Value) -> Result<String> {
        let source_hash = hash_template_source(template_source);

        // Fast read path when template is already compiled and cached
        if let Ok(read_guard) = self.cache.read()
            && let Some(tmpl) = read_guard.find_compiled(source_hash, template_source)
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
        if let Some(tmpl) = write_guard.find_compiled(source_hash, template_source) {
            return tmpl
                .render(ctx)
                .map_err(|e| TermonetError::Template(e.to_string()));
        }

        if write_guard.cached_count >= MAX_CACHED_TEMPLATES {
            write_guard.buckets.clear();
            write_guard.env.clear_templates();
            write_guard.cached_count = 0;
        }
        let key = format!("t_{}", write_guard.next_id);
        write_guard.next_id += 1;
        write_guard
            .env
            .add_template_owned(key.clone(), template_source.to_string())
            .map_err(|e| TermonetError::Template(e.to_string()))?;
        write_guard
            .buckets
            .entry(source_hash)
            .or_default()
            .push(key.clone());
        write_guard.cached_count += 1;

        let tmpl = write_guard
            .env
            .get_template(&key)
            .map_err(|e| TermonetError::Template(e.to_string()))?;
        tmpl.render(ctx)
            .map_err(|e| TermonetError::Template(e.to_string()))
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
        let ctx = self.build_context(palette, is_dark);
        self.render_string_with_context(template_source, &ctx)
    }
}

impl Default for TemplateEngine {
    fn default() -> Self {
        Self::new()
    }
}
