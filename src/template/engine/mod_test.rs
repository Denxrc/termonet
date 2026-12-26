use super::*;
use material_colors::color::Rgb as MaterialRgb;

fn render_with_palette(
    engine: &TemplateEngine,
    template_source: &str,
    palette: &GeneratedPalette,
    is_dark: bool,
) -> Result<String> {
    let ctx = engine.build_context(palette, is_dark);
    engine.render_string_with_context(template_source, &ctx)
}

#[test]
fn test_template_rendering_direct_fields_and_filters() {
    let seed = MaterialRgb::new(0x21, 0x96, 0xf3);
    let palette = GeneratedPalette::from_seed_color_with_options(
        seed,
        crate::core::PaletteOptions::default(),
    );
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

    let rendered_dark = render_with_palette(&engine, template, &palette, true).unwrap();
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

    let rendered_light = render_with_palette(&engine, template, &palette, false).unwrap();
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
    let palette = GeneratedPalette::from_seed_color_with_options(
        MaterialRgb::new(1, 2, 3),
        crate::core::PaletteOptions::default(),
    );
    let rendered = render_with_palette(&engine, custom_template, &palette, true).unwrap();
    assert_eq!(rendered.trim(), "12, 34, 56");
}

#[test]
fn test_stress_template_engine_garbage_and_fuzzing() {
    let engine = TemplateEngine::new();
    let seed = MaterialRgb::new(128, 64, 32);
    let palette = GeneratedPalette::from_seed_color_with_options(
        seed,
        crate::core::PaletteOptions::default(),
    );

    // Plain text strings without template tags render verbatim
    assert_eq!(
        render_with_palette(&engine, "", &palette, true).unwrap(),
        ""
    );
    assert_eq!(
        render_with_palette(&engine, "}}", &palette, true).unwrap(),
        "}}"
    );

    // Syntax and filter errors must produce typed Template errors without panics
    let malformed_templates = [
        "{{",
        "{% if %}",
        "{{ primary | hex | non_existent_filter }}",
        "{{ primary | rgb | darken(\"not_a_number\") }}",
        "{{ surface | strip_hash | default }}",
    ];

    for tpl in malformed_templates {
        let res_dark = render_with_palette(&engine, tpl, &palette, true);
        let res_light = render_with_palette(&engine, tpl, &palette, false);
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
    let palette = Arc::new(GeneratedPalette::from_seed_color_with_options(
        seed,
        crate::core::PaletteOptions::default(),
    ));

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
                let rendered_dark = render_with_palette(&eng, template_str, &pal, true);
                assert!(rendered_dark.is_ok());
                let rendered_light = render_with_palette(&eng, template_str, &pal, false);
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
    let palette = GeneratedPalette::from_seed_color_with_options(
        seed,
        crate::core::PaletteOptions::default(),
    );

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
    let rendered = render_with_palette(&engine, &massive_template, &palette, true);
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
    let palette = GeneratedPalette::from_seed_color_with_options(
        MaterialRgb::new(0x21, 0x96, 0xf3),
        crate::core::PaletteOptions::default(),
    );

    // Direct field checks that RgbColorView still exposes hex/strip/rgb
    let ok = render_with_palette(
        &engine,
        "{{ dark.primary.hex }} {{ dark.primary.strip }} {{ dark.primary.rgb }}",
        &palette,
        true,
    )
    .unwrap();
    assert!(ok.starts_with('#'));

    // SemiStrict rejects undefined variable output
    assert!(render_with_palette(&engine, "{{ typo_var }}", &palette, true).is_err());
    // SemiStrict allows truthiness check on missing optional keys
    assert_eq!(
        render_with_palette(&engine, "{% if missing_opt %}x{% endif %}", &palette, true).unwrap(),
        ""
    );

    // Invalid hex or alpha values passed to color filters must return errors
    assert!(render_with_palette(&engine, "{{ 'not_hex' | hex }}", &palette, true).is_err());
    assert!(render_with_palette(&engine, "{{ 'not_hex' | hypr_rgb }}", &palette, true).is_err());
    assert!(
        render_with_palette(&engine, "{{ '#112233' | hypr_rgba('zz') }}", &palette, true).is_err()
    );
}

#[test]
fn test_lazy_object_context_reuse_and_enumeration() {
    let engine = TemplateEngine::new();
    let palette = GeneratedPalette::from_seed_color_with_options(
        MaterialRgb::new(0x1a, 0x2b, 0x3c),
        crate::core::PaletteOptions::default(),
    );
    let ctx = engine.build_context(&palette, true);

    let t1 = "{{ seed_color.hex }}|{{ seed_color.strip }}|{{ seed_color.rgb }}|{{ seed_color.r }},{{ seed_color.g }},{{ seed_color.b }}";
    let r1 = engine.render_string_with_context(t1, &ctx).unwrap();
    assert_eq!(r1, "#1a2b3c|1a2b3c|26, 43, 60|26,43,60");

    let t2 = "{{ theme.primary.hex }}=={{ dark.primary.hex }}|{{ terminal.color0.hex }}=={{ terminal_dark.color0.hex }}|{% for k in dark %}{{ k }},{% endfor %}";
    let r2 = engine.render_string_with_context(t2, &ctx).unwrap();
    let expected_p = palette.dark.primary.to_hex();
    let expected_c0 = palette.terminal.color0.to_hex();
    assert!(r2.starts_with(&format!(
        "{expected_p}=={expected_p}|{expected_c0}=={expected_c0}|"
    )));
    assert!(r2.contains("primary,"));
    assert!(r2.contains("outline,"));

    // Repeat render exercises compiled template cache hit path
    let r1_again = engine.render_string_with_context(t1, &ctx).unwrap();
    assert_eq!(r1_again, r1);
}

#[test]
fn test_template_context_exposes_is_dark_and_mode() {
    let engine = TemplateEngine::new();
    let palette = GeneratedPalette::from_seed_color_with_options(
        MaterialRgb::new(0x21, 0x96, 0xf3),
        crate::core::PaletteOptions::default(),
    );
    let tpl = "{% if is_dark %}dark{% else %}light{% endif %}:{{ mode }}";

    let ctx_dark = engine.build_context(&palette, true);
    assert!(TemplateEngine::context_is_dark(&ctx_dark));
    assert_eq!(
        engine.render_string_with_context(tpl, &ctx_dark).unwrap(),
        "dark:dark"
    );

    let ctx_light = engine.build_context(&palette, false);
    assert!(!TemplateEngine::context_is_dark(&ctx_light));
    assert_eq!(
        engine.render_string_with_context(tpl, &ctx_light).unwrap(),
        "light:light"
    );

    // Undefined context defaults to dark (true)
    assert!(TemplateEngine::context_is_dark(
        &minijinja::Value::UNDEFINED
    ));
}
