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

#[test]
fn test_alpha_and_format_filters() {
    let engine = TemplateEngine::new();
    let palette = GeneratedPalette::from_seed_color_with_options(
        MaterialRgb::new(0x1a, 0x2b, 0x3c),
        crate::core::PaletteOptions::default(),
    );

    let cases = [
        ("{{ seed_color | rgba }}", "rgba(26, 43, 60, 1)"),
        ("{{ seed_color | rgba(0.85) }}", "rgba(26, 43, 60, 0.85)"),
        ("{{ seed_color | rgba(0.5) }}", "rgba(26, 43, 60, 0.5)"),
        ("{{ seed_color | rgba(0) }}", "rgba(26, 43, 60, 0)"),
        ("{{ seed_color | rgba(1.0) }}", "rgba(26, 43, 60, 1)"),
        ("{{ seed_color | rgba(0.125) }}", "rgba(26, 43, 60, 0.125)"),
        ("{{ seed_color | hex_alpha }}", "#1a2b3cff"),
        ("{{ seed_color | hex_alpha('cc') }}", "#1a2b3ccc"),
        ("{{ seed_color | hex_alpha('00') }}", "#1a2b3c00"),
        ("{{ seed_color | hex_alpha('FF') }}", "#1a2b3cff"),
        ("{{ seed_color | hex_alpha(0.0) }}", "#1a2b3c00"),
        ("{{ seed_color | hex_alpha(0.5) }}", "#1a2b3c80"),
        ("{{ seed_color | hex_alpha(0.8) }}", "#1a2b3ccc"),
        ("{{ seed_color | hex_alpha(1.0) }}", "#1a2b3cff"),
        ("{{ seed_color | argb }}", "#ff1a2b3c"),
        ("{{ seed_color | argb('cc') }}", "#cc1a2b3c"),
        ("{{ seed_color | argb('00') }}", "#001a2b3c"),
        ("{{ seed_color | argb('FF') }}", "#ff1a2b3c"),
        ("{{ seed_color | argb(0.0) }}", "#001a2b3c"),
        ("{{ seed_color | argb(0.5) }}", "#801a2b3c"),
        ("{{ seed_color | argb(0.8) }}", "#cc1a2b3c"),
        ("{{ seed_color | argb(1.0) }}", "#ff1a2b3c"),
        ("{{ seed_color | hypr_rgba }}", "rgba(1a2b3cff)"),
        ("{{ seed_color | hypr_rgba('cc') }}", "rgba(1a2b3ccc)"),
        ("{{ seed_color | hypr_rgba('00') }}", "rgba(1a2b3c00)"),
        ("{{ seed_color | hypr_rgba('FF') }}", "rgba(1a2b3cff)"),
        ("{{ seed_color | hypr_rgba(0.0) }}", "rgba(1a2b3c00)"),
        ("{{ seed_color | hypr_rgba(0.5) }}", "rgba(1a2b3c80)"),
        ("{{ seed_color | hypr_rgba(0.8) }}", "rgba(1a2b3ccc)"),
        ("{{ seed_color | hypr_rgba(1.0) }}", "rgba(1a2b3cff)"),
        ("{{ '#1a2b3c' | rgba(0.25) }}", "rgba(26, 43, 60, 0.25)"),
        ("{{ '1a2b3c' | hex_alpha('80') }}", "#1a2b3c80"),
        ("{{ '#abc' | hex }}", "#aabbcc"),
        ("{{ '0x1a2b3c' | strip }}", "1a2b3c"),
        ("{{ '0x1a2b3c' | stripped }}", "1a2b3c"),
    ];

    for (tpl, expected) in cases {
        let actual = render_with_palette(&engine, tpl, &palette, true)
            .unwrap_or_else(|e| panic!("Template '{tpl}' failed: {e}"));
        assert_eq!(actual, expected, "Template '{tpl}' produced wrong output");
    }
}

#[test]
fn test_color_transform_filters_and_chaining() {
    use material_colors::hct::Hct;

    let engine = TemplateEngine::new();
    let base_rgb = MaterialRgb::new(0x3a, 0x6b, 0x9c);
    let base = crate::core::RgbColor::from(base_rgb);
    let palette = GeneratedPalette::from_seed_color_with_options(
        base_rgb,
        crate::core::PaletteOptions::default(),
    );

    // Identity (0.0) avoids HCT round-trip drift
    for tpl in [
        "{{ seed_color | lighten(0) }}",
        "{{ seed_color | darken(0) }}",
        "{{ seed_color | saturate(0) }}",
        "{{ seed_color | desaturate(0) }}",
    ] {
        let actual = render_with_palette(&engine, tpl, &palette, true).unwrap();
        assert_eq!(actual, base.to_hex(), "Identity failed for {tpl}");
    }

    // Lighten/darken move relative luminance monotonically and clamp cleanly at boundaries
    let lightened = crate::core::RgbColor::from_hex(
        &render_with_palette(&engine, "{{ seed_color | lighten(20) }}", &palette, true).unwrap(),
    )
    .unwrap();
    let darkened = crate::core::RgbColor::from_hex(
        &render_with_palette(&engine, "{{ seed_color | darken(20) }}", &palette, true).unwrap(),
    )
    .unwrap();
    assert!(lightened.relative_luminance() > base.relative_luminance());
    assert!(darkened.relative_luminance() < base.relative_luminance());
    assert_eq!(
        render_with_palette(&engine, "{{ seed_color | lighten(100) }}", &palette, true).unwrap(),
        "#ffffff"
    );
    assert_eq!(
        render_with_palette(&engine, "{{ seed_color | darken(100) }}", &palette, true).unwrap(),
        "#000000"
    );

    // Saturate/desaturate adjust HCT chroma cleanly
    let base_hct = Hct::new(base_rgb);
    let saturated = crate::core::RgbColor::from_hex(
        &render_with_palette(&engine, "{{ seed_color | saturate(20) }}", &palette, true).unwrap(),
    )
    .unwrap();
    let desaturated = crate::core::RgbColor::from_hex(
        &render_with_palette(&engine, "{{ seed_color | desaturate(20) }}", &palette, true).unwrap(),
    )
    .unwrap();
    let sat_hct = Hct::new(MaterialRgb::from(saturated));
    let desat_hct = Hct::new(MaterialRgb::from(desaturated));
    assert!(sat_hct.get_chroma() > base_hct.get_chroma());
    assert!(desat_hct.get_chroma() < base_hct.get_chroma());

    let gray = crate::core::RgbColor::from_hex(
        &render_with_palette(
            &engine,
            "{{ seed_color | desaturate(150) }}",
            &palette,
            true,
        )
        .unwrap(),
    )
    .unwrap();
    assert!(gray.r.abs_diff(gray.g) <= 1 && gray.g.abs_diff(gray.b) <= 1);

    // mix: default 0.5, endpoints 0.0 / 1.0, and mixed object/string inputs
    assert_eq!(
        render_with_palette(&engine, "{{ '#000000' | mix('#ffffff') }}", &palette, true).unwrap(),
        "#808080"
    );
    assert_eq!(
        render_with_palette(
            &engine,
            "{{ seed_color | mix('#ffffff', 0.0) }}",
            &palette,
            true
        )
        .unwrap(),
        base.to_hex()
    );
    assert_eq!(
        render_with_palette(
            &engine,
            "{{ seed_color | mix(active.primary, 1.0) }}",
            &palette,
            true
        )
        .unwrap(),
        palette.dark.primary.to_hex()
    );

    // auto_fg: defaults and custom light/dark candidates
    assert_eq!(
        render_with_palette(&engine, "{{ '#101010' | auto_fg }}", &palette, true).unwrap(),
        "#ffffff"
    );
    assert_eq!(
        render_with_palette(&engine, "{{ '#f0f0f0' | auto_fg }}", &palette, true).unwrap(),
        "#000000"
    );
    assert_eq!(
        render_with_palette(
            &engine,
            "{{ '#101010' | auto_fg('#eeeeee', '#111111') }}",
            &palette,
            true
        )
        .unwrap(),
        "#eeeeee"
    );
    assert_eq!(
        render_with_palette(
            &engine,
            "{{ '#f0f0f0' | auto_fg('#eeeeee', '#111111') }}",
            &palette,
            true
        )
        .unwrap(),
        "#111111"
    );
    // 1-arg auto_fg keeps default dark candidate (#000000)
    assert_eq!(
        render_with_palette(
            &engine,
            "{{ '#101010' | auto_fg('#e0e0e0') }}",
            &palette,
            true
        )
        .unwrap(),
        "#e0e0e0"
    );
    assert_eq!(
        render_with_palette(
            &engine,
            "{{ '#f0f0f0' | auto_fg('#dddddd') }}",
            &palette,
            true
        )
        .unwrap(),
        "#000000"
    );
    // Equal-contrast tie-breaking prefers the first candidate (`>=`)
    assert_eq!(
        render_with_palette(
            &engine,
            "{{ '#808080' | auto_fg('#808080', '#808080') }}",
            &palette,
            true
        )
        .unwrap(),
        "#808080"
    );

    // Direct rendering, attribute access, and multi-stage pipelines
    let direct = render_with_palette(
        &engine,
        "{{ active.primary | lighten(10) }}",
        &palette,
        true,
    )
    .unwrap();
    assert!(direct.starts_with('#') && direct.len() == 7);

    let attr_strip = render_with_palette(
        &engine,
        "{{ (active.surface | darken(8)).strip }}",
        &palette,
        true,
    )
    .unwrap();
    assert_eq!(attr_strip.len(), 6);
    assert!(!attr_strip.starts_with('#'));
    assert!(attr_strip.bytes().all(|b| b.is_ascii_hexdigit()));

    let pipeline = render_with_palette(
        &engine,
        "{{ active.surface | lighten(8) | mix(active.primary, 0.2) | rgba(0.85) }}",
        &palette,
        true,
    )
    .unwrap();
    assert!(pipeline.starts_with("rgba(") && pipeline.ends_with(", 0.85)"));

    // Color object renders directly as #rrggbb without attribute suffix
    let raw_obj = render_with_palette(&engine, "{{ seed_color }}", &palette, true).unwrap();
    assert_eq!(raw_obj, base.to_hex());
}

#[test]
fn test_new_filters_reject_invalid_inputs() {
    let engine = TemplateEngine::new();
    let palette = GeneratedPalette::from_seed_color_with_options(
        MaterialRgb::new(0x21, 0x96, 0xf3),
        crate::core::PaletteOptions::default(),
    );

    let invalid_cases = [
        // Undefined primary and optional args
        "{{ missing | rgba(0.5) }}",
        "{{ active.primary | hypr_rgba(missing) }}",
        "{{ active.primary | rgba(missing) }}",
        "{{ active.primary | mix(active.primary, missing) }}",
        "{{ active.primary | auto_fg(missing) }}",
        "{{ active.primary | auto_fg('#ffffff', missing) }}",
        "{{ active.primary | hex_alpha(missing) }}",
        "{{ active.primary | argb(missing) }}",
        // Bool must not coerce to 1.0/0.0
        "{{ active.primary | lighten(true) }}",
        "{{ active.primary | rgba(false) }}",
        "{{ active.primary | mix(active.primary, true) }}",
        "{{ active.primary | hypr_rgba(true) }}",
        "{{ active.primary | hex_alpha(false) }}",
        "{{ active.primary | argb(true) }}",
        // Out-of-range numbers
        "{{ active.primary | rgba(-0.1) }}",
        "{{ active.primary | rgba(1.1) }}",
        "{{ active.primary | hex_alpha(2.0) }}",
        "{{ active.primary | argb(-1) }}",
        "{{ active.primary | hypr_rgba(1.5) }}",
        "{{ active.primary | lighten(-1) }}",
        "{{ active.primary | lighten(101) }}",
        "{{ active.primary | darken(-5) }}",
        "{{ active.primary | darken(101) }}",
        "{{ active.primary | saturate(-1) }}",
        "{{ active.primary | saturate(151) }}",
        "{{ active.primary | desaturate(-1) }}",
        "{{ active.primary | desaturate(151) }}",
        "{{ active.primary | mix(active.primary, -0.1) }}",
        "{{ active.primary | mix(active.primary, 1.1) }}",
        // Non-numeric / invalid strings
        "{{ active.primary | lighten('10') }}",
        "{{ active.primary | darken('not_a_number') }}",
        "{{ active.primary | rgba('0.5') }}",
        "{{ active.primary | hex_alpha('zz') }}",
        "{{ active.primary | hex_alpha('fff') }}",
        "{{ active.primary | argb('1') }}",
        "{{ active.primary | hypr_rgba('0.5') }}",
        // Invalid map channel values
        "{{ {'r': 256, 'g': 0, 'b': 0} | hex }}",
        "{{ {'r': -1, 'g': 0, 'b': 0} | rgb }}",
        "{{ {'r': 12.5, 'g': 0, 'b': 0} | rgb }}",
        // Invalid map hex/strip attributes and non-color values
        "{{ {'hex': 'bad'} | hex }}",
        "{{ {'hex': '112233'} | hex }}",
        "{{ {'strip': '#112233'} | hex }}",
        "{{ {'strip': 'zzzzzz'} | hex }}",
        "{{ none | hex }}",
        "{{ [1, 2, 3] | hex }}",
        // Too many optional arguments
        "{{ active.primary | rgba(0.5, 0.2) }}",
        "{{ active.primary | hex_alpha('cc', 'dd') }}",
        "{{ active.primary | argb('cc', 'dd') }}",
        "{{ active.primary | hypr_rgba('cc', 'dd') }}",
        "{{ active.primary | mix('#ffffff', 0.5, 0.2) }}",
        "{{ active.primary | auto_fg('#ffffff', '#000000', '#111111') }}",
    ];

    for tpl in invalid_cases {
        let err = render_with_palette(&engine, tpl, &palette, true)
            .expect_err(&format!("Expected error for invalid template: {tpl}"));
        assert!(
            matches!(err, TermonetError::Template(_)),
            "Expected TermonetError::Template for '{tpl}', got {err:?}"
        );
    }

    // Non-finite floats (NaN / Inf) injected directly via context
    let ctx = minijinja::context! {
        c => "#112233",
        nan => f64::NAN,
        inf => f64::INFINITY,
    };
    for tpl in [
        "{{ c | lighten(nan) }}",
        "{{ c | rgba(inf) }}",
        "{{ c | mix('#ffffff', nan) }}",
        "{{ c | hex_alpha(inf) }}",
    ] {
        let err = engine
            .render_string_with_context(tpl, &ctx)
            .expect_err(&format!("Expected error for non-finite template: {tpl}"));
        assert!(
            matches!(err, TermonetError::Template(_)),
            "Expected TermonetError::Template for '{tpl}', got {err:?}"
        );
    }
}

#[test]
fn test_filter_errors_localize_with_active_language() {
    let engine = TemplateEngine::new();
    let palette = GeneratedPalette::from_seed_color_with_options(
        MaterialRgb::new(0x21, 0x96, 0xf3),
        crate::core::PaletteOptions::default(),
    );

    crate::i18n::with_language(crate::config::Language::Ru, || {
        let cases = [
            (
                "{{ missing | hex }}",
                "Цветовой фильтр нельзя применить к неопределённому значению",
            ),
            (
                "{{ {'r': 300, 'g': 0, 'b': 0} | hex }}",
                "Ожидалось целое значение канала 'r'",
            ),
            (
                "{{ {'hex': 'bad'} | hex }}",
                "Некорректный 6-значный HEX-цвет в 'hex'",
            ),
            (
                "{{ [1, 2, 3] | hex }}",
                "Ожидался объект цвета или HEX-строка",
            ),
            (
                "{{ active.primary | lighten(missing) }}",
                "Аргумент фильтра lighten не определён",
            ),
            (
                "{{ active.primary | rgba(2.0) }}",
                "Ожидалось конечное число",
            ),
            (
                "{{ active.primary | hypr_rgba(missing) }}",
                "Аргумент прозрачности фильтра hypr_rgba не определён",
            ),
            (
                "{{ active.primary | hex_alpha('zz') }}",
                "Ожидалась 2-значная HEX-прозрачность для hex_alpha",
            ),
            (
                "{{ active.primary | argb(true) }}",
                "Ожидалась 2-значная HEX-строка или число",
            ),
            (
                "{{ active.primary | rgba(0.5, 0.2) }}",
                "Фильтр rgba принимает не более 1",
            ),
        ];
        for (tpl, expected) in cases {
            let err = render_with_palette(&engine, tpl, &palette, true)
                .expect_err(&format!("Expected error for {tpl}"));
            let msg = err.to_string();
            assert!(
                msg.contains(expected),
                "Expected RU '{expected}' for '{tpl}', got: {msg}"
            );
        }

        let nested_hex_err = render_with_palette(&engine, "{{ 'zzz' | hex }}", &palette, true)
            .expect_err("Expected invalid hex error");
        let nested_msg = nested_hex_err.to_string();
        assert!(
            nested_msg.contains("Ошибка конфигурации:"),
            "Expected localized RU nested prefix, got: {nested_msg}"
        );
        assert!(
            !nested_msg.contains("Configuration error:"),
            "Unexpected EN nested prefix in RU error: {nested_msg}"
        );
    });

    crate::i18n::with_language(crate::config::Language::En, || {
        let cases = [
            (
                "{{ missing | hex }}",
                "Color filter cannot be applied to an undefined value",
            ),
            (
                "{{ {'r': 300, 'g': 0, 'b': 0} | hex }}",
                "Expected integer channel 'r'",
            ),
            (
                "{{ {'hex': 'bad'} | hex }}",
                "Invalid 6-digit hex color in 'hex'",
            ),
            (
                "{{ [1, 2, 3] | hex }}",
                "Expected color object or HEX string",
            ),
            (
                "{{ active.primary | lighten(missing) }}",
                "lighten filter argument is undefined",
            ),
            ("{{ active.primary | rgba(2.0) }}", "Expected finite number"),
            (
                "{{ active.primary | hypr_rgba(missing) }}",
                "hypr_rgba alpha argument is undefined",
            ),
            (
                "{{ active.primary | hex_alpha('zz') }}",
                "Expected 2-digit hex alpha for hex_alpha",
            ),
            (
                "{{ active.primary | argb(true) }}",
                "Expected 2-digit hex string or float",
            ),
            (
                "{{ active.primary | rgba(0.5, 0.2) }}",
                "rgba filter accepts at most 1",
            ),
        ];
        for (tpl, expected) in cases {
            let err = render_with_palette(&engine, tpl, &palette, true)
                .expect_err(&format!("Expected error for {tpl}"));
            let msg = err.to_string();
            assert!(
                msg.contains(expected),
                "Expected EN '{expected}' for '{tpl}', got: {msg}"
            );
        }

        let nested_hex_err = render_with_palette(&engine, "{{ 'zzz' | hex }}", &palette, true)
            .expect_err("Expected invalid hex error");
        assert!(
            nested_hex_err.to_string().contains("Configuration error:"),
            "Expected EN nested prefix, got: {nested_hex_err}"
        );
    });
}
