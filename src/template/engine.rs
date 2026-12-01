//! MiniJinja template rendering environment and custom color filters.

use crate::core::{GeneratedPalette, MaterialScheme, RgbColor, TerminalPalette};
use crate::error::{Result, TermonetError};
use minijinja::{Environment, UndefinedBehavior, Value};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::RwLock;

#[derive(Serialize)]
struct RgbColorView {
    r: u8,
    g: u8,
    b: u8,
    hex: String,
    strip: String,
    rgb: String,
}

impl From<RgbColor> for RgbColorView {
    fn from(c: RgbColor) -> Self {
        let hex = c.to_hex();
        let strip = hex[1..].to_string();
        let rgb = format!("{}, {}, {}", c.r, c.g, c.b);
        Self {
            r: c.r,
            g: c.g,
            b: c.b,
            hex,
            strip,
            rgb,
        }
    }
}

#[derive(Serialize)]
struct MaterialSchemeView {
    primary: RgbColorView,
    on_primary: RgbColorView,
    primary_container: RgbColorView,
    on_primary_container: RgbColorView,
    secondary: RgbColorView,
    on_secondary: RgbColorView,
    secondary_container: RgbColorView,
    on_secondary_container: RgbColorView,
    tertiary: RgbColorView,
    on_tertiary: RgbColorView,
    error: RgbColorView,
    on_error: RgbColorView,
    surface: RgbColorView,
    on_surface: RgbColorView,
    surface_variant: RgbColorView,
    on_surface_variant: RgbColorView,
    background: RgbColorView,
    on_background: RgbColorView,
    outline: RgbColorView,
}

impl From<&MaterialScheme> for MaterialSchemeView {
    fn from(s: &MaterialScheme) -> Self {
        Self {
            primary: s.primary.into(),
            on_primary: s.on_primary.into(),
            primary_container: s.primary_container.into(),
            on_primary_container: s.on_primary_container.into(),
            secondary: s.secondary.into(),
            on_secondary: s.on_secondary.into(),
            secondary_container: s.secondary_container.into(),
            on_secondary_container: s.on_secondary_container.into(),
            tertiary: s.tertiary.into(),
            on_tertiary: s.on_tertiary.into(),
            error: s.error.into(),
            on_error: s.on_error.into(),
            surface: s.surface.into(),
            on_surface: s.on_surface.into(),
            surface_variant: s.surface_variant.into(),
            on_surface_variant: s.on_surface_variant.into(),
            background: s.background.into(),
            on_background: s.on_background.into(),
            outline: s.outline.into(),
        }
    }
}

#[derive(Serialize)]
struct TerminalPaletteView {
    color0: RgbColorView,
    color1: RgbColorView,
    color2: RgbColorView,
    color3: RgbColorView,
    color4: RgbColorView,
    color5: RgbColorView,
    color6: RgbColorView,
    color7: RgbColorView,
    color8: RgbColorView,
    color9: RgbColorView,
    color10: RgbColorView,
    color11: RgbColorView,
    color12: RgbColorView,
    color13: RgbColorView,
    color14: RgbColorView,
    color15: RgbColorView,
    background: RgbColorView,
    foreground: RgbColorView,
    cursor: RgbColorView,
}

impl From<&TerminalPalette> for TerminalPaletteView {
    fn from(t: &TerminalPalette) -> Self {
        Self {
            color0: t.color0.into(),
            color1: t.color1.into(),
            color2: t.color2.into(),
            color3: t.color3.into(),
            color4: t.color4.into(),
            color5: t.color5.into(),
            color6: t.color6.into(),
            color7: t.color7.into(),
            color8: t.color8.into(),
            color9: t.color9.into(),
            color10: t.color10.into(),
            color11: t.color11.into(),
            color12: t.color12.into(),
            color13: t.color13.into(),
            color14: t.color14.into(),
            color15: t.color15.into(),
            background: t.background.into(),
            foreground: t.foreground.into(),
            cursor: t.cursor.into(),
        }
    }
}

#[derive(Serialize)]
struct TemplateContext {
    seed_color: Value,
    light: Value,
    dark: Value,
    active: Value,
    theme: Value,
    terminal: Value,
    terminal_dark: Value,
    terminal_light: Value,
}

fn is_valid_hex_len(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit())
}

fn extract_stripped(val: &Value) -> std::result::Result<String, minijinja::Error> {
    if val.is_undefined() {
        return Err(minijinja::Error::new(
            minijinja::ErrorKind::UndefinedError,
            "Color filter cannot be applied to an undefined value",
        ));
    }
    if let Ok(strip_str) = val.get_attr("strip")
        && !strip_str.is_undefined()
    {
        let s = strip_str.to_string();
        if is_valid_hex_len(&s, 6) {
            return Ok(s);
        }
        return Err(minijinja::Error::new(
            minijinja::ErrorKind::InvalidOperation,
            format!("Invalid 6-digit hex color in 'strip': '{s}'"),
        ));
    }
    let raw = val.to_string();
    let trimmed = raw.trim();
    let candidate = trimmed.strip_prefix('#').unwrap_or(trimmed);
    if !is_valid_hex_len(candidate, 6) {
        return Err(minijinja::Error::new(
            minijinja::ErrorKind::InvalidOperation,
            format!("Expected 6-digit hex color, got '{raw}'"),
        ));
    }
    Ok(candidate.to_string())
}

fn strip_filter(val: &Value) -> std::result::Result<String, minijinja::Error> {
    extract_stripped(val)
}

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

        // Filter: hex (ensures `#rrggbb`)
        env.add_filter(
            "hex",
            |val: &Value| -> std::result::Result<String, minijinja::Error> {
                if val.is_undefined() {
                    return Err(minijinja::Error::new(
                        minijinja::ErrorKind::UndefinedError,
                        "hex filter cannot be applied to an undefined value",
                    ));
                }
                if let Ok(hex_str) = val.get_attr("hex")
                    && !hex_str.is_undefined()
                {
                    let s = hex_str.to_string();
                    if let Some(rest) = s.strip_prefix('#')
                        && is_valid_hex_len(rest, 6)
                    {
                        return Ok(s);
                    }
                    return Err(minijinja::Error::new(
                        minijinja::ErrorKind::InvalidOperation,
                        format!("Invalid 6-digit hex color in 'hex': '{s}'"),
                    ));
                }
                let stripped = extract_stripped(val)?;
                Ok(format!("#{stripped}"))
            },
        );

        // Filter: strip and stripped (removes leading `#`)
        env.add_filter("strip", strip_filter);
        env.add_filter("stripped", strip_filter);

        // Filter: rgb (returns "r, g, b")
        env.add_filter(
            "rgb",
            |val: &Value| -> std::result::Result<String, minijinja::Error> {
                if val.is_undefined() {
                    return Err(minijinja::Error::new(
                        minijinja::ErrorKind::UndefinedError,
                        "rgb filter cannot be applied to an undefined value",
                    ));
                }
                if let Ok(rgb_str) = val.get_attr("rgb")
                    && !rgb_str.is_undefined()
                {
                    return Ok(rgb_str.to_string());
                }
                if let (Ok(r), Ok(g), Ok(b)) =
                    (val.get_attr("r"), val.get_attr("g"), val.get_attr("b"))
                    && !r.is_undefined()
                    && !g.is_undefined()
                    && !b.is_undefined()
                {
                    return Ok(format!("{r}, {g}, {b}"));
                }
                Err(minijinja::Error::new(
                    minijinja::ErrorKind::InvalidOperation,
                    format!("Expected color object with rgb or r/g/b fields, got '{val}'"),
                ))
            },
        );

        // Filter: hypr_rgb (returns "rgb(stripped)")
        env.add_filter(
            "hypr_rgb",
            |val: &Value| -> std::result::Result<String, minijinja::Error> {
                let stripped = extract_stripped(val)?;
                Ok(format!("rgb({stripped})"))
            },
        );

        // Filter: hypr_rgba (returns "rgba(stripped<alpha>)")
        env.add_filter(
            "hypr_rgba",
            |val: &Value, alpha: Option<&str>| -> std::result::Result<String, minijinja::Error> {
                let stripped = extract_stripped(val)?;
                let a = alpha.unwrap_or("ff").trim();
                if !is_valid_hex_len(a, 2) {
                    return Err(minijinja::Error::new(
                        minijinja::ErrorKind::InvalidOperation,
                        format!("Expected 2-digit hex alpha for hypr_rgba, got '{a}'"),
                    ));
                }
                Ok(format!("rgba({stripped}{a})"))
            },
        );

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

#[cfg(test)]
mod tests {
    use super::*;
    use material_colors::color::Rgb as MaterialRgb;

    #[test]
    fn test_template_rendering_direct_fields_and_filters() {
        let seed = MaterialRgb::new(0x21, 0x96, 0xf3);
        let palette = GeneratedPalette::from_seed_color(seed);
        let engine = TemplateEngine::new();

        let template = r#"
hex_field: {{ dark.primary.hex }}
strip_field: {{ dark.primary.strip }}
rgb_field: {{ dark.primary.rgb }}
hex_filter: {{ dark.primary | hex }}
strip_filter: {{ dark.primary | strip }}
hypr_rgb: {{ dark.primary | hypr_rgb }}
hypr_rgba: {{ dark.primary | hypr_rgba("cc") }}
terminal_bg: {{ terminal.background.hex }}
active_primary: {{ active.primary.hex }}
"#;

        let rendered_dark = engine.render_string(template, &palette, true).unwrap();
        assert!(rendered_dark.contains("hex_field: #"));
        assert!(rendered_dark.contains("strip_field: "));
        assert!(!rendered_dark.contains("strip_field: #"));
        assert!(rendered_dark.contains("hypr_rgb: rgb("));
        assert!(rendered_dark.contains("hypr_rgba: rgba("));
        assert!(rendered_dark.contains("cc)"));
        assert!(rendered_dark.contains("terminal_bg: #"));
        assert!(rendered_dark.contains(&format!(
            "active_primary: {}",
            palette.dark.primary.to_hex()
        )));

        let rendered_light = engine.render_string(template, &palette, false).unwrap();
        assert!(rendered_light.contains(&format!(
            "active_primary: {}",
            palette.light.primary.to_hex()
        )));
        assert!(rendered_light.contains(&format!(
            "terminal_bg: {}",
            palette.terminal_light.background.to_hex()
        )));
    }

    #[test]
    fn test_rgb_filter_fallback_extracts_g_correctly() {
        let engine = TemplateEngine::new();
        // Test rendering a template with custom context having distinct r, g, b without precomputed `rgb` string
        let custom_template = "{{ {'r': 12, 'g': 34, 'b': 56} | rgb }}";
        let palette = GeneratedPalette::from_seed_color(MaterialRgb::new(1, 2, 3));
        let rendered = engine
            .render_string(custom_template, &palette, true)
            .unwrap();
        assert_eq!(rendered.trim(), "12, 34, 56");
    }

    #[test]
    fn test_stress_template_engine_garbage_and_fuzzing() {
        let engine = TemplateEngine::new();
        let seed = MaterialRgb::new(128, 64, 32);
        let palette = GeneratedPalette::from_seed_color(seed);

        // Plain text strings without template tags render verbatim
        assert_eq!(engine.render_string("", &palette, true).unwrap(), "");
        assert_eq!(engine.render_string("}}", &palette, true).unwrap(), "}}");

        // Syntax and filter errors must produce typed Template errors without panics
        let malformed_templates = [
            "{{",
            "{% if %}",
            "{{ primary | hex | non_existent_filter }}",
            "{{ primary | rgb | darken(\"not_a_number\") }}",
            "{{ surface | strip_hash | default }}",
        ];

        for tpl in malformed_templates {
            let res_dark = engine.render_string(tpl, &palette, true);
            let res_light = engine.render_string(tpl, &palette, false);
            assert!(
                res_dark.is_err(),
                "Malformed template must return Err: {tpl}"
            );
            assert!(
                res_light.is_err(),
                "Malformed template must return Err: {tpl}"
            );
        }
    }

    #[test]
    fn test_stress_concurrent_template_rendering() {
        use std::sync::Arc;
        use std::thread;

        let engine = Arc::new(TemplateEngine::new());
        let seed = MaterialRgb::new(0x42, 0x85, 0xF4);
        let palette = Arc::new(GeneratedPalette::from_seed_color(seed));

        let template_str = "
            Primary: {{ active.primary | hex }}
            Secondary: {{ active.secondary | strip }}
            Background: {{ active.background | rgb }}
            HyprRgb: {{ active.surface | hypr_rgb }}
            HyprRgba: {{ active.on_primary | hypr_rgba(\"cc\") }}
        ";

        let mut handles = Vec::new();
        for _ in 0..50 {
            let eng = Arc::clone(&engine);
            let pal = Arc::clone(&palette);
            let h = thread::spawn(move || {
                for _ in 0..200 {
                    let rendered_dark = eng.render_string(template_str, &pal, true);
                    assert!(rendered_dark.is_ok());
                    let rendered_light = eng.render_string(template_str, &pal, false);
                    assert!(rendered_light.is_ok());
                }
            });
            handles.push(h);
        }

        for h in handles {
            h.join()
                .expect("Concurrent template rendering thread panicked!");
        }
    }

    #[test]
    fn test_stress_massive_template_rendering_throughput() {
        let engine = TemplateEngine::new();
        let seed = MaterialRgb::new(0x10, 0x20, 0x30);
        let palette = GeneratedPalette::from_seed_color(seed);

        let mut massive_template = String::with_capacity(100_000);
        for i in 0..1_000 {
            massive_template.push_str(&format!(
                "line_{}: active={}, strip={}, hypr={}\n",
                i,
                "{{ active.primary | hex }}",
                "{{ active.secondary | strip }}",
                "{{ active.surface | hypr_rgb }}"
            ));
        }

        let start = std::time::Instant::now();
        let rendered = engine.render_string(&massive_template, &palette, true);
        let elapsed = start.elapsed();

        assert!(
            rendered.is_ok(),
            "Massive template must render without error"
        );
        assert!(
            elapsed.as_millis() < 500,
            "100k char template must render in < 500ms"
        );
        assert!(rendered.unwrap().len() > 50_000);
    }

    #[test]
    fn test_engine_rejects_undefined_var_and_invalid_hex_filter() {
        let engine = TemplateEngine::new();
        let palette = GeneratedPalette::from_seed_color(MaterialRgb::new(0x21, 0x96, 0xf3));

        // Direct field checks that RgbColorView still exposes hex/strip/rgb
        let ok = engine
            .render_string(
                "{{ dark.primary.hex }} {{ dark.primary.strip }} {{ dark.primary.rgb }}",
                &palette,
                true,
            )
            .unwrap();
        assert!(ok.starts_with('#'));

        // SemiStrict rejects undefined variable output
        assert!(
            engine
                .render_string("{{ typo_var }}", &palette, true)
                .is_err()
        );
        // SemiStrict allows truthiness check on missing optional keys
        assert_eq!(
            engine
                .render_string("{% if missing_opt %}x{% endif %}", &palette, true)
                .unwrap(),
            ""
        );

        // Invalid hex or alpha values passed to color filters must return errors
        assert!(
            engine
                .render_string("{{ 'not_hex' | hex }}", &palette, true)
                .is_err()
        );
        assert!(
            engine
                .render_string("{{ 'not_hex' | hypr_rgb }}", &palette, true)
                .is_err()
        );
        assert!(
            engine
                .render_string("{{ '#112233' | hypr_rgba('zz') }}", &palette, true)
                .is_err()
        );
    }
}
