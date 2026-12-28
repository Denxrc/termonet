use super::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

static TEST_DIR_COUNTER: AtomicU64 = AtomicU64::new(0);

fn make_temp_presets_dir(label: &str) -> PathBuf {
    let seq = TEST_DIR_COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "termonet_presets_test_{label}_{}_{seq}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp presets dir");
    dir
}

fn luminance(c: RgbColor) -> f64 {
    0.2126 * f64::from(c.r) + 0.7152 * f64::from(c.g) + 0.0722 * f64::from(c.b)
}

#[test]
fn test_builtin_presets_resolve_with_aliases_and_valid_contrast() {
    let expected_builtins = [
        (
            "catppuccin",
            "Catppuccin",
            "#1e1e2e",
            "#cba6f7",
            "#eff1f5",
            "#8839ef",
        ),
        (
            "dracula", "Dracula", "#282a36", "#bd93f9", "#fffbeb", "#644ac9",
        ),
        (
            "everforest",
            "Everforest",
            "#2d353b",
            "#a7c080",
            "#fdf6e3",
            "#5b7300",
        ),
        (
            "gruvbox", "Gruvbox", "#282828", "#fabd2f", "#fbf1c7", "#b57614",
        ),
        (
            "kanagawa", "Kanagawa", "#1f1f28", "#7e9cd8", "#f2ecbc", "#4d699b",
        ),
        ("nord", "Nord", "#2e3440", "#88c0d0", "#eceff4", "#5e81ac"),
        (
            "one-dark", "One Dark", "#282c34", "#61afef", "#fafafa", "#4078f2",
        ),
        (
            "rose-pine",
            "Rosé Pine",
            "#191724",
            "#c4a7e7",
            "#faf4ed",
            "#785d99",
        ),
        (
            "solarized",
            "Solarized",
            "#002b36",
            "#268bd2",
            "#fdf6e3",
            "#2076b3",
        ),
        (
            "tokyo-night",
            "Tokyo Night",
            "#1a1b26",
            "#7aa2f7",
            "#e1e2e7",
            "#2e7de9",
        ),
        (
            "winter-frost",
            "Winter Frost",
            "#0f1722",
            "#7ce0f7",
            "#f3f8fc",
            "#0b6796",
        ),
        (
            "spruce-gold",
            "Spruce & Gold",
            "#101c18",
            "#f2c566",
            "#f6f4ec",
            "#1e6b45",
        ),
        (
            "midnight-spark",
            "Midnight Spark",
            "#131426",
            "#f5cf7a",
            "#f8f4ee",
            "#4642a8",
        ),
    ];

    for (id, name, dark_bg, dark_primary, light_bg, light_primary) in expected_builtins {
        let resolved = resolve_preset_from(id, None).expect("builtin preset must resolve");
        assert_eq!(resolved.info.id, id);
        assert_eq!(resolved.info.name, name);
        assert_eq!(resolved.info.origin, PresetOrigin::Builtin);
        assert_eq!(resolved.fingerprint, format!("builtin:{id}:v2"));

        assert_eq!(resolved.palette.dark.background.to_hex(), dark_bg);
        assert_eq!(resolved.palette.dark.primary.to_hex(), dark_primary);
        assert_eq!(resolved.palette.light.background.to_hex(), light_bg);
        assert_eq!(resolved.palette.light.primary.to_hex(), light_primary);

        assert_ne!(
            resolved.palette.dark.background,
            resolved.palette.light.background
        );
        assert!(
            luminance(resolved.palette.dark.background)
                < luminance(resolved.palette.dark.on_surface),
            "Dark background must be darker than dark on_surface for '{id}'"
        );
        assert!(
            luminance(resolved.palette.light.background)
                > luminance(resolved.palette.light.on_surface),
            "Light background must be lighter than light on_surface for '{id}'"
        );
    }

    let aliases = [
        ("catppuccin-mocha", "catppuccin"),
        ("catppuccin-latte", "catppuccin"),
        ("mocha", "catppuccin"),
        ("latte", "catppuccin"),
        ("  Catppuccin-Mocha  ", "catppuccin"),
        ("dracula-dark", "dracula"),
        ("alucard", "dracula"),
        ("everforest-dark", "everforest"),
        ("everforest-light", "everforest"),
        ("gruvbox-dark", "gruvbox"),
        ("gruvbox-light", "gruvbox"),
        ("kanagawa-wave", "kanagawa"),
        ("kanagawa-lotus", "kanagawa"),
        ("nord-dark", "nord"),
        ("nord-light", "nord"),
        ("onedark", "one-dark"),
        ("one_dark", "one-dark"),
        ("one-light", "one-dark"),
        ("rosepine", "rose-pine"),
        ("rose_pine", "rose-pine"),
        ("rose-pine-dawn", "rose-pine"),
        ("solarized-dark", "solarized"),
        ("solarized-light", "solarized"),
        ("tokyonight", "tokyo-night"),
        ("tokyo_night", "tokyo-night"),
        ("tokyo-night-day", "tokyo-night"),
        ("frost", "winter-frost"),
        ("winter_frost", "winter-frost"),
        ("winter-frost-dark", "winter-frost"),
        ("winter-frost-light", "winter-frost"),
        ("spruce", "spruce-gold"),
        ("spruce_gold", "spruce-gold"),
        ("evergreen-gold", "spruce-gold"),
        ("new-year", "spruce-gold"),
        ("midnight_spark", "midnight-spark"),
        ("champagne", "midnight-spark"),
        ("nye", "midnight-spark"),
    ];

    for (alias, canonical) in aliases {
        let by_alias = resolve_preset_from(alias, None).expect("alias must resolve");
        let by_id = resolve_preset_from(canonical, None).expect("canonical must resolve");
        assert_eq!(by_alias, by_id, "Alias '{alias}' must match '{canonical}'");
    }

    let err = resolve_preset_from("nonexistent-theme", None).unwrap_err();
    assert!(matches!(err, TermonetError::Config(_)));
    assert!(
        err.to_string().contains("--list-presets"),
        "Error must suggest --list-presets, got: {err}"
    );
}

#[test]
fn test_all_builtin_presets_meet_contrast_and_hierarchy_invariants() {
    let (presets, warnings) = list_presets_from(None);
    assert!(warnings.is_empty(), "Unexpected warnings: {warnings:?}");
    assert_eq!(presets.len(), 13, "Expected exactly 13 built-in presets");

    let holiday_ids = ["winter-frost", "spruce-gold", "midnight-spark"];
    for info in &presets {
        if holiday_ids.contains(&info.id.as_str()) {
            assert_eq!(
                info.holiday,
                Some(crate::core::HolidayId::NewYear),
                "Holiday preset '{}' must carry HolidayId::NewYear",
                info.id
            );
        } else {
            assert_eq!(
                info.holiday, None,
                "Standard preset '{}' must not carry a holiday tag",
                info.id
            );
        }
    }

    let mut violations = Vec::new();
    for info in &presets {
        let resolved = resolve_preset_from(&info.id, None).expect("builtin preset must resolve");
        for (mode, scheme, term) in [
            ("dark", &resolved.palette.dark, &resolved.palette.terminal),
            (
                "light",
                &resolved.palette.light,
                &resolved.palette.terminal_light,
            ),
        ] {
            let id = &info.id;
            assert_eq!(
                scheme.surface, scheme.background,
                "[{id}/{mode}] surface must equal background"
            );
            assert_ne!(
                scheme.surface_variant, scheme.surface,
                "[{id}/{mode}] surface_variant must differ from surface"
            );
            assert_ne!(
                scheme.primary_container, scheme.surface,
                "[{id}/{mode}] primary_container must differ from surface"
            );
            assert_ne!(
                scheme.primary_container, scheme.surface_variant,
                "[{id}/{mode}] primary_container must differ from surface_variant"
            );
            assert_ne!(
                scheme.secondary_container, scheme.surface,
                "[{id}/{mode}] secondary_container must differ from surface"
            );
            assert_ne!(
                scheme.secondary_container, scheme.surface_variant,
                "[{id}/{mode}] secondary_container must differ from surface_variant"
            );

            for (label, fg, bg, min_ratio) in [
                ("on_surface/surface", scheme.on_surface, scheme.surface, 4.5),
                (
                    "on_background/background",
                    scheme.on_background,
                    scheme.background,
                    4.5,
                ),
                (
                    "on_primary_container/primary_container",
                    scheme.on_primary_container,
                    scheme.primary_container,
                    4.5,
                ),
                (
                    "on_secondary_container/secondary_container",
                    scheme.on_secondary_container,
                    scheme.secondary_container,
                    4.5,
                ),
                ("on_primary/primary", scheme.on_primary, scheme.primary, 3.8),
                (
                    "on_secondary/secondary",
                    scheme.on_secondary,
                    scheme.secondary,
                    3.8,
                ),
                (
                    "on_tertiary/tertiary",
                    scheme.on_tertiary,
                    scheme.tertiary,
                    3.8,
                ),
                ("on_error/error", scheme.on_error, scheme.error, 3.8),
                ("term fg/bg", term.foreground, term.background, 4.5),
                ("term color8/bg", term.color8, term.background, 2.5),
                ("term color1/bg", term.color1, term.background, 3.0),
                ("term color2/bg", term.color2, term.background, 3.0),
                ("term color3/bg", term.color3, term.background, 3.0),
                ("term color4/bg", term.color4, term.background, 3.0),
            ] {
                let ratio = fg.contrast_ratio(&bg);
                if ratio < min_ratio {
                    violations.push(format!(
                        "[{id}/{mode}] {label} contrast {ratio:.2}:1 < {min_ratio}:1 ({} on {})",
                        fg.to_hex(),
                        bg.to_hex()
                    ));
                }
            }

            assert_ne!(
                term.color0, term.background,
                "[{id}/{mode}] color0 must not equal background"
            );
            assert_ne!(
                term.color15, term.background,
                "[{id}/{mode}] color15 must not equal background"
            );

            for (slot, normal, bright) in [
                (1, term.color1, term.color9),
                (2, term.color2, term.color10),
                (3, term.color3, term.color11),
                (4, term.color4, term.color12),
                (5, term.color5, term.color13),
                (6, term.color6, term.color14),
            ] {
                assert_ne!(
                    normal,
                    bright,
                    "[{id}/{mode}] ANSI color{slot} and color{} must be distinct",
                    slot + 8
                );
            }
        }
    }
    assert!(
        violations.is_empty(),
        "WCAG violations:\n{}",
        violations.join("\n")
    );
}

#[test]
fn test_validate_preset_name_rejects_traversal_and_reserved() {
    assert!(is_preset_clear_keyword("none"));
    assert!(is_preset_clear_keyword("NONE"));
    assert!(is_preset_clear_keyword(" off "));
    assert!(is_preset_clear_keyword("Off"));
    assert!(!is_preset_clear_keyword(""));
    assert!(!is_preset_clear_keyword("nord"));
    assert!(!is_preset_clear_keyword("none-theme"));

    let long_name = "a".repeat(65);
    let invalid = [
        "",
        "   ",
        "none",
        "NONE",
        "off",
        "Off",
        "../evil",
        "..",
        "a/b",
        "a\\b",
        "has space",
        "my.theme",
        "theme!",
        long_name.as_str(),
    ];

    for raw in invalid {
        let err = validate_preset_name(raw).unwrap_err();
        assert!(
            matches!(err, TermonetError::Config(_)),
            "Expected TermonetError::Config for '{raw}', got {err:?}"
        );
    }

    assert_eq!(validate_preset_name("rose-pine").unwrap(), "rose-pine");
    assert_eq!(validate_preset_name("  My_Theme1  ").unwrap(), "my_theme1");
    let max_len = "z".repeat(64);
    assert_eq!(validate_preset_name(&max_len).unwrap(), max_len);
}

#[test]
fn test_local_preset_partial_override_seed_fallback_and_terminal_sync() {
    let dir = make_temp_presets_dir("partial_override");
    let preset_path = dir.join("rose-pine.toml");
    let toml_content = r##"
version = 1
id = "rose-pine"
name = "Rosé Pine"
description = "All natural pine, faux fur and a bit of soho vibes"
seed = "#c4a7e7"

[dark]
background = "#191724"
on_surface = "#e0def4"
primary = "#c4a7e7"

[light]
background = "#faf4ed"
on_surface = "#575279"
primary = "#907aa9"

[terminal]
color1 = "#eb6f92"
cursor = "#f6c177"

[terminal_light]
color1 = "#b4637a"
"##;
    std::fs::write(&preset_path, toml_content).expect("write rose-pine.toml");

    let resolved = resolve_preset_from("rose-pine", Some(&dir)).expect("resolve local preset");
    assert_eq!(resolved.info.id, "rose-pine");
    assert_eq!(resolved.info.name, "Rosé Pine");
    assert_eq!(resolved.info.origin, PresetOrigin::Local(preset_path));

    let seed = RgbColor::from_hex("#c4a7e7").unwrap();
    let base =
        GeneratedPalette::from_seed_color_with_options(seed.into(), PaletteOptions::default());

    assert_eq!(resolved.palette.seed_color, seed);
    // Overridden dark fields
    assert_eq!(resolved.palette.dark.background.to_hex(), "#191724");
    assert_eq!(resolved.palette.dark.on_surface.to_hex(), "#e0def4");
    assert_eq!(resolved.palette.dark.primary.to_hex(), "#c4a7e7");
    // Unspecified dark fields fall back to seed-generated base
    assert_eq!(resolved.palette.dark.secondary, base.dark.secondary);
    assert_eq!(resolved.palette.dark.outline, base.dark.outline);

    // Terminal synced from [dark] overrides, with explicit [terminal] taking precedence
    assert_eq!(resolved.palette.terminal.background.to_hex(), "#191724");
    assert_eq!(resolved.palette.terminal.foreground.to_hex(), "#e0def4");
    assert_eq!(resolved.palette.terminal.cursor.to_hex(), "#f6c177");
    assert_eq!(resolved.palette.terminal.color1.to_hex(), "#eb6f92");
    assert_eq!(resolved.palette.terminal.color2, base.terminal.color2);

    // Light terminal synced from [light] overrides, with explicit [terminal_light] taking precedence
    assert_eq!(
        resolved.palette.terminal_light.background.to_hex(),
        "#faf4ed"
    );
    assert_eq!(
        resolved.palette.terminal_light.foreground.to_hex(),
        "#575279"
    );
    assert_eq!(resolved.palette.terminal_light.cursor.to_hex(), "#907aa9");
    assert_eq!(resolved.palette.terminal_light.color1.to_hex(), "#b4637a");
    assert_eq!(
        resolved.palette.terminal_light.color2,
        base.terminal_light.color2
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_local_preset_overrides_builtin_and_updates_fingerprint_on_edit() {
    let dir = make_temp_presets_dir("override_builtin");
    let nord_path = dir.join("nord.toml");

    std::fs::write(
        &nord_path,
        r##"
version = 1
name = "Custom Nord"
description = "My tweaked Nord"
seed = "#88c0d0"
"##,
    )
    .expect("write nord.toml");

    let first = resolve_preset_from("nord", Some(&dir)).expect("resolve overridden nord");
    assert_eq!(first.info.id, "nord");
    assert_eq!(first.info.name, "Custom Nord");
    assert_eq!(first.info.origin, PresetOrigin::Local(nord_path.clone()));
    assert!(first.fingerprint.starts_with("local:nord:"));
    assert_eq!(first.fingerprint.len(), "local:nord:".len() + 16);

    // Alias also resolves to the local canonical override when <alias>.toml doesn't exist
    let via_alias = resolve_preset_from("nord-dark", Some(&dir)).expect("resolve nord-dark");
    assert_eq!(via_alias, first);

    // Editing file content changes the FNV-1a fingerprint
    std::fs::write(
        &nord_path,
        r##"
version = 1
name = "Custom Nord v2"
description = "Updated Nord"
seed = "#5e81ac"
"##,
    )
    .expect("rewrite nord.toml");

    let second = resolve_preset_from("nord", Some(&dir)).expect("resolve edited nord");
    assert_ne!(
        second.fingerprint, first.fingerprint,
        "Fingerprint must change when local preset file bytes change"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_local_preset_rejects_unknown_fields_bad_version_id_mismatch_and_bad_hex() {
    let dir = make_temp_presets_dir("validation_errors");

    let cases = [
        (
            "unknown-top",
            r##"
version = 1
name = "Bad"
seed = "#112233"
unexpected_key = true
"##,
        ),
        (
            "unknown-dark",
            r##"
version = 1
name = "Bad Dark"
seed = "#112233"
[dark]
not_a_role = "#ffffff"
"##,
        ),
        (
            "unknown-term",
            r##"
version = 1
name = "Bad Term"
seed = "#112233"
[terminal]
color99 = "#ffffff"
"##,
        ),
        (
            "bad-version",
            r##"
version = 2
name = "Wrong Version"
seed = "#112233"
"##,
        ),
        (
            "id-mismatch",
            r##"
version = 1
id = "other-id"
name = "Mismatched ID"
seed = "#112233"
"##,
        ),
        (
            "empty-name",
            r##"
version = 1
name = "   "
seed = "#112233"
"##,
        ),
        (
            "bad-seed-hex",
            r##"
version = 1
name = "Bad Seed"
seed = "not-a-hex"
"##,
        ),
        (
            "bad-override-hex",
            r##"
version = 1
name = "Bad Override Hex"
seed = "#112233"
[dark]
primary = "#zzzzzz"
"##,
        ),
        (
            "bad-contrast",
            r##"
version = 1
name = "Bad Contrast"
seed = "#112233"
contrast = 1.5
"##,
        ),
    ];

    for (stem, content) in cases {
        std::fs::write(dir.join(format!("{stem}.toml")), content).expect("write bad preset");
        let err = resolve_preset_from(stem, Some(&dir)).unwrap_err();
        assert!(
            matches!(err, TermonetError::Config(_)),
            "Expected TermonetError::Config for '{stem}', got {err:?}"
        );
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_list_presets_collects_warnings_for_malformed_local_files() {
    let dir = make_temp_presets_dir("list_warnings");

    std::fs::write(
        dir.join("rose-pine.toml"),
        r##"
version = 1
name = "Rosé Pine"
description = "Soho vibes"
seed = "#c4a7e7"
"##,
    )
    .expect("write rose-pine.toml");

    std::fs::write(
        dir.join("nord.toml"),
        r##"
version = 1
name = "Local Nord"
seed = "#88c0d0"
"##,
    )
    .expect("write nord.toml");

    std::fs::write(dir.join("broken.toml"), "this is = [not valid toml")
        .expect("write broken.toml");
    std::fs::write(
        dir.join("bad-version.toml"),
        r##"
version = 99
name = "Future"
seed = "#112233"
"##,
    )
    .expect("write bad-version.toml");
    std::fs::write(dir.join("README.txt"), "ignored non-toml file").expect("write README.txt");

    let (presets, warnings) = list_presets_from(Some(&dir));
    let ids: Vec<&str> = presets.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(
        ids,
        vec![
            "catppuccin",
            "dracula",
            "everforest",
            "gruvbox",
            "kanagawa",
            "midnight-spark",
            "nord",
            "one-dark",
            "rose-pine",
            "solarized",
            "spruce-gold",
            "tokyo-night",
            "winter-frost"
        ]
    );

    let nord = presets.iter().find(|p| p.id == "nord").unwrap();
    assert!(matches!(nord.origin, PresetOrigin::Local(_)));
    assert_eq!(nord.name, "Local Nord");

    let rose_pine = presets.iter().find(|p| p.id == "rose-pine").unwrap();
    assert!(matches!(rose_pine.origin, PresetOrigin::Local(_)));

    assert_eq!(
        warnings.len(),
        2,
        "Expected 2 warnings for malformed local files, got: {warnings:?}"
    );

    let formatted = format_preset_list(&presets, &warnings);
    assert!(formatted.contains("[built-in]"));
    assert!(formatted.contains("[local]"));
    assert!(formatted.contains("catppuccin"));
    assert!(formatted.contains("rose-pine"));
    assert!(formatted.contains("mocha"));
    assert!(formatted.contains("broken.toml") || formatted.contains("bad-version.toml"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_local_preset_case_insensitive_filename_and_size_cap() {
    let dir = make_temp_presets_dir("case_and_cap");
    let mixed_path = dir.join("MyTheme.TOML");
    std::fs::write(
        &mixed_path,
        r##"
version = 1
name = "My Theme"
seed = "#4477aa"
"##,
    )
    .expect("write mixed-case preset");

    let (presets, warnings) = list_presets_from(Some(&dir));
    assert!(
        warnings.is_empty(),
        "Unexpected warnings for mixed-case preset: {warnings:?}"
    );
    assert!(
        presets.iter().any(|p| p.id == "mytheme"),
        "Mixed-case preset must be listed as 'mytheme'"
    );

    let lower = resolve_preset_from("mytheme", Some(&dir)).expect("lowercase lookup must resolve");
    let upper = resolve_preset_from("MYTHEME", Some(&dir)).expect("uppercase lookup must resolve");
    assert_eq!(lower.info.id, "mytheme");
    assert_eq!(lower.info.origin, PresetOrigin::Local(mixed_path));
    assert_eq!(lower, upper);

    // Oversized local preset (> 512 KiB) must be rejected deterministically
    let big_path = dir.join("oversized.toml");
    let mut big_content = String::from("version = 1\nname = \"Too Big\"\nseed = \"#112233\"\n# ");
    big_content.push_str(&"x".repeat((MAX_LOCAL_PRESET_BYTES as usize) + 128));
    std::fs::write(&big_path, big_content).expect("write oversized preset");

    let err = resolve_preset_from("oversized", Some(&dir)).unwrap_err();
    assert!(matches!(err, TermonetError::Config(_)));
    assert!(
        err.to_string().contains("too large") || err.to_string().contains("exceeds"),
        "Unexpected size cap error: {err}"
    );

    let (_presets2, warnings2) = list_presets_from(Some(&dir));
    assert_eq!(warnings2.len(), 1, "Expected 1 warning for oversized file");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_local_preset_shadowing_builtin_holiday_preset_clears_holiday_tag() {
    let dir = make_temp_presets_dir("shadow_holiday");
    let shadow_path = dir.join("winter-frost.toml");
    std::fs::write(
        &shadow_path,
        r##"
version = 1
name = "My Winter Frost"
seed = "#5588cc"
"##,
    )
    .expect("write local override");

    let (presets, warnings) = list_presets_from(Some(&dir));
    assert!(warnings.is_empty(), "Unexpected warnings: {warnings:?}");
    assert_eq!(presets.len(), 13, "Shadowing must not create duplicates");

    let listed = presets
        .iter()
        .find(|p| p.id == "winter-frost")
        .expect("winter-frost listed");
    assert_eq!(listed.origin, PresetOrigin::Local(shadow_path.clone()));
    assert_eq!(listed.holiday, None);

    let resolved = resolve_preset_from("winter-frost", Some(&dir)).expect("must resolve");
    assert_eq!(resolved.info.origin, PresetOrigin::Local(shadow_path));
    assert_eq!(resolved.info.holiday, None);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_list_resolved_presets_from_single_pass_and_metadata_validation() {
    let dir = make_temp_presets_dir("single_pass_resolved");
    let valid_path = dir.join("nord.toml");
    std::fs::write(
        &valid_path,
        r##"
version = 1
name = "Custom Nord"
description = "Shadowed"
seed = "#5e81ac"
[dark]
primary = "#88c0d0"
"##,
    )
    .unwrap();
    // Invalid override hex must still produce a warning in metadata-only `list_presets_from`.
    std::fs::write(
        dir.join("broken-override.toml"),
        r##"
version = 1
name = "Broken Override"
seed = "#112233"
[terminal]
color1 = "#zzzzzz"
"##,
    )
    .unwrap();

    let (listed, list_warnings) = list_presets_from(Some(&dir));
    assert_eq!(list_warnings.len(), 1);
    assert!(list_warnings[0].contains("broken-override"));
    assert_eq!(listed.len(), 13);

    let (resolved, res_warnings) = list_resolved_presets_from(Some(&dir));
    assert_eq!(res_warnings.len(), 1);
    assert_eq!(resolved.len(), 13);

    let nord = resolved.iter().find(|p| p.info.id == "nord").unwrap();
    assert_eq!(nord.info.name, "Custom Nord");
    assert_eq!(nord.info.origin, PresetOrigin::Local(valid_path));
    assert_eq!(nord.palette.dark.primary, RgbColor::new(0x88, 0xc0, 0xd0));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_core_color_palette_and_preset_errors_localize_in_ru_and_en() {
    crate::i18n::with_language(crate::config::Language::Ru, || {
        let hex_err = RgbColor::from_hex("zzz").expect_err("Expected invalid hex error");
        assert!(
            hex_err.to_string().contains("Некорректный HEX-цвет"),
            "Expected Russian hex error, got: {hex_err}"
        );

        let var_err = "bad"
            .parse::<SchemeVariant>()
            .expect_err("Expected invalid variant error");
        assert!(
            var_err.to_string().contains("Некорректный вариант схемы"),
            "Expected Russian variant error, got: {var_err}"
        );

        let preset_err = validate_preset_name("").expect_err("Expected empty preset name error");
        assert!(
            preset_err.to_string().contains("не может быть пустым"),
            "Expected Russian empty preset error, got: {preset_err}"
        );
    });

    crate::i18n::with_language(crate::config::Language::En, || {
        let hex_err = RgbColor::from_hex("zzz").expect_err("Expected invalid hex error");
        assert!(
            hex_err.to_string().contains("Invalid hex color"),
            "Expected English hex error, got: {hex_err}"
        );

        let var_err = "bad"
            .parse::<SchemeVariant>()
            .expect_err("Expected invalid variant error");
        assert!(
            var_err.to_string().contains("Invalid scheme variant"),
            "Expected English variant error, got: {var_err}"
        );

        let preset_err = validate_preset_name("").expect_err("Expected empty preset name error");
        assert!(
            preset_err.to_string().contains("cannot be empty"),
            "Expected English empty preset error, got: {preset_err}"
        );
    });
}
