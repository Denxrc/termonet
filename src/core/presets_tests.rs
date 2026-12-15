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
        ("nord", "Nord", "#2e3440", "#88c0d0", "#eceff4", "#5e81ac"),
        (
            "gruvbox", "Gruvbox", "#282828", "#fabd2f", "#fbf1c7", "#b57614",
        ),
        (
            "tokyo-night",
            "Tokyo Night",
            "#1a1b26",
            "#7aa2f7",
            "#e1e2e7",
            "#2e7de9",
        ),
    ];

    for (id, name, dark_bg, dark_primary, light_bg, light_primary) in expected_builtins {
        let resolved = resolve_preset_from(id, None).expect("builtin preset must resolve");
        assert_eq!(resolved.info.id, id);
        assert_eq!(resolved.info.name, name);
        assert_eq!(resolved.info.origin, PresetOrigin::Builtin);
        assert_eq!(resolved.fingerprint, format!("builtin:{id}:v1"));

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
        ("nord-dark", "nord"),
        ("nord-light", "nord"),
        ("gruvbox-dark", "gruvbox"),
        ("gruvbox-light", "gruvbox"),
        ("tokyonight", "tokyo-night"),
        ("tokyo_night", "tokyo-night"),
        ("tokyo-night-day", "tokyo-night"),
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
        vec!["catppuccin", "gruvbox", "nord", "rose-pine", "tokyo-night"]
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
