use super::*;

#[test]
fn test_validate_program_id_accepts_valid_and_rejects_traversal() {
    assert!(validate_program_id("kitty").is_ok());
    assert!(validate_program_id("gtk-4").is_ok());
    assert!(validate_program_id("my_app2").is_ok());

    for bad in [
        "", "-bad", "_bad", "Kitty", "../kitty", "a/b", r"a\b", "a..b",
    ] {
        assert!(
            validate_program_id(bad).is_err(),
            "Expected invalid id '{bad}' to be rejected"
        );
    }
}

#[test]
fn test_sanitize_relative_repo_path_rejects_parent_and_absolute() {
    assert_eq!(
        sanitize_relative_repo_path("rules/kitty.toml").unwrap(),
        "rules/kitty.toml"
    );
    for bad in [
        "",
        "/etc/passwd",
        "../secret",
        "rules/../kitty.toml",
        r"rules\kitty.toml",
    ] {
        assert!(
            sanitize_relative_repo_path(bad).is_err(),
            "Expected unsafe path '{bad}' to be rejected"
        );
    }
}

#[test]
fn test_semver_compatibility_gating() {
    assert!(is_version_compatible("1.6.0", "1.6.0").unwrap());
    assert!(is_version_compatible("1.5.2", "1.6.0").unwrap());
    assert!(is_version_compatible("1.6.0", "2.0.0").unwrap());
    assert!(!is_version_compatible("1.7.0", "1.6.0").unwrap());
    assert!(!is_version_compatible("1.6.1", "1.6.0").unwrap());
    assert!(is_version_compatible("bad-ver", "1.6.0").is_err());
    assert!(is_version_compatible("1.6", "1.6.0").is_err());
}

#[test]
fn test_sha256_hex_known_vector() {
    assert_eq!(
        sha256_hex(b"hello world"),
        "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
    );
}

#[test]
fn test_stress_path_traversal_and_semver_boundaries() {
    let long_64 = "a".repeat(64);
    let long_65 = "a".repeat(65);
    assert!(validate_program_id(&long_64).is_ok());
    assert!(validate_program_id(&long_65).is_err());

    for bad_id in [
        "",
        " ",
        "../kitty",
        "..\\kitty",
        "a/b",
        "a\\b",
        "a..b",
        "kitty\0",
        "kitty\n",
        "-kitty",
        "_kitty",
        "Kitty",
        "китти",
        "kitty.toml",
    ] {
        assert!(
            validate_program_id(bad_id).is_err(),
            "ID '{bad_id:?}' must be rejected"
        );
    }

    for bad_rel in [
        "",
        "/",
        "/etc/passwd",
        "..",
        ".",
        "../rules/kitty.toml",
        "rules/./kitty.toml",
        "rules/../kitty.toml",
        "rules//kitty.toml",
        "rules/kitty.toml/",
        "rules\\kitty.toml",
        "rules/..\\kitty.toml",
    ] {
        assert!(
            sanitize_relative_repo_path(bad_rel).is_err(),
            "Path '{bad_rel:?}' must be rejected"
        );
    }

    assert!(is_version_compatible("0.0.0", "0.0.0").unwrap());
    assert!(is_version_compatible("1.6.0", "v1.6.0").unwrap());
    assert!(is_version_compatible("v1.6.0", "1.6.1").unwrap());
    assert!(!is_version_compatible("1.6.1", "1.6.0").unwrap());
    assert!(!is_version_compatible("2.0.0", "1.999.999").unwrap());
    assert!(
        is_version_compatible(&format!("{}.0.0", u64::MAX), &format!("{}.0.0", u64::MAX)).unwrap()
    );

    for bad_ver in [
        "",
        "1.6",
        "1.6.0.0",
        "1.6.0-",
        "1.6.0+",
        "-1.0.0",
        "1.a.0",
        "999999999999999999999999.0.0",
    ] {
        assert!(
            is_version_compatible(bad_ver, "1.6.0").is_err(),
            "Invalid semver '{bad_ver}' must error"
        );
    }
}

#[test]
fn test_sanitize_repo_path_blocks_query_fragment_percent_control() {
    for bad in [
        "rules/kitty.toml?token=1",
        "rules/kitty.toml#frag",
        "rules/%2e%2e/secret.toml",
        "rules/kitty\n.toml",
        "rules/kitty\0.toml",
    ] {
        assert!(
            sanitize_relative_repo_path(bad).is_err(),
            "Expected unsafe repo path '{bad:?}' to be rejected"
        );
    }
    assert!(sanitize_single_filename("kitty\n.toml").is_err());
    assert!(sanitize_single_filename("kitty\r.toml").is_err());
}

#[test]
fn test_parse_semver_handles_uppercase_v_and_prerelease() {
    assert!(is_version_compatible("V1.7.0", "v1.7.0").unwrap());
    assert!(is_version_compatible("1.7.0-rc.1", "1.7.0").unwrap());
    assert!(!is_version_compatible("1.7.0", "1.7.0-rc.1").unwrap());
    assert!(is_version_compatible("1.7.0-rc.1", "1.7.0-rc.2").unwrap());
    assert!(is_version_compatible("1.7.0+build.1", "1.7.0").unwrap());
}

#[test]
fn test_registry_v2_manifest_parses_extra_templates_and_optional_primary() {
    let sha_a = "a".repeat(64);
    let sha_b = "b".repeat(64);
    let sha_c = "c".repeat(64);

    // v2 manifest with optional primary template omitted + multiple extra_templates
    let v2_toml = format!(
        r#"
schema_version = 2

[[programs]]
id = "kvantum"
name = "Kvantum"
category = "desktop"
description = "Kvantum SVG theme"
rule = "rules/kvantum.toml"
rule_version = 3
min_termonet_version = "1.8.0"
rule_sha256 = "{sha_a}"

[[programs.extra_templates]]
path = "templates/kvantum/svg.tmpl"
filename = "kvantum-svg.tmpl"
version = 2
sha256 = "{sha_b}"

[[programs.extra_templates]]
path = "templates/kvantum/kvantum-cfg.tmpl"
version = 1
sha256 = "{sha_c}"
"#
    );

    let v2_manifest: RegistryManifest = toml::from_str(&v2_toml).unwrap();
    assert_eq!(v2_manifest.schema_version, 2);
    assert_eq!(v2_manifest.programs.len(), 1);
    let prog = &v2_manifest.programs[0];
    assert_eq!(prog.template, "");
    assert_eq!(prog.template_version, 0);
    assert_eq!(prog.template_sha256, "");
    assert_eq!(prog.extra_templates.len(), 2);
    assert_eq!(
        prog.extra_templates[0].local_filename().unwrap(),
        "kvantum-svg.tmpl"
    );
    assert_eq!(
        prog.extra_templates[1].local_filename().unwrap(),
        "kvantum-cfg.tmpl"
    );

    // Unsafe explicit filename must be rejected
    let bad_asset = RegistryTemplateAsset {
        path: "templates/kvantum/svg.tmpl".into(),
        filename: Some("../escape.tmpl".into()),
        version: 1,
        sha256: sha_b.clone(),
    };
    assert!(bad_asset.local_filename().is_err());

    // v1 backward compatibility without extra_templates
    let v1_toml = format!(
        r#"
schema_version = 1

[[programs]]
id = "kitty"
name = "Kitty"
rule = "rules/kitty.toml"
template = "templates/kitty.tmpl"
rule_version = 1
template_version = 1
min_termonet_version = "1.6.0"
rule_sha256 = "{sha_a}"
template_sha256 = "{sha_b}"
"#
    );
    let v1_manifest: RegistryManifest = toml::from_str(&v1_toml).unwrap();
    assert_eq!(v1_manifest.schema_version, 1);
    assert!(v1_manifest.programs[0].extra_templates.is_empty());

    // InstalledManifest backward compat (v1 without extra_templates) & v2 (no primary template)
    let installed_toml = format!(
        r#"
schema_version = 1

[[installed]]
id = "kitty"
repo = "official"
rule_file = "kitty.toml"
template_file = "kitty.tmpl"
rule_version = 1
template_version = 1
rule_sha256 = "{sha_a}"
template_sha256 = "{sha_b}"

[[installed]]
id = "kvantum"
repo = "official"
rule_file = "kvantum.toml"
rule_version = 3
rule_sha256 = "{sha_a}"

[[installed.extra_templates]]
file = "kvantum-svg.tmpl"
version = 2
sha256 = "{sha_c}"
"#
    );
    let installed: InstalledManifest = toml::from_str(&installed_toml).unwrap();
    assert_eq!(installed.installed.len(), 2);
    assert!(installed.installed[0].extra_templates.is_empty());
    assert_eq!(installed.installed[1].template_file, "");
    assert_eq!(installed.installed[1].extra_templates.len(), 1);
    assert_eq!(
        installed.installed[1].extra_templates[0].file,
        "kvantum-svg.tmpl"
    );
}

#[test]
fn test_registry_type_errors_localize_in_ru_and_en() {
    crate::i18n::with_language(crate::config::Language::Ru, || {
        let id_err = validate_program_id("").expect_err("Expected empty id error");
        assert!(
            id_err.to_string().contains("Некорректный ID программы"),
            "Expected Russian program id error, got: {id_err}"
        );

        let file_err =
            sanitize_single_filename("../etc").expect_err("Expected unsafe filename error");
        assert!(
            file_err.to_string().contains("Небезопасное локальное имя"),
            "Expected Russian unsafe filename error, got: {file_err}"
        );

        let ver_err = parse_semver("1.2").expect_err("Expected invalid semver error");
        assert!(
            ver_err.to_string().contains("Некорректная версия semver"),
            "Expected Russian semver error, got: {ver_err}"
        );
    });

    crate::i18n::with_language(crate::config::Language::En, || {
        let id_err = validate_program_id("").expect_err("Expected empty id error");
        assert!(
            id_err.to_string().contains("Invalid program id"),
            "Expected English program id error, got: {id_err}"
        );

        let file_err =
            sanitize_single_filename("../etc").expect_err("Expected unsafe filename error");
        assert!(
            file_err.to_string().contains("Unsafe local filename"),
            "Expected English unsafe filename error, got: {file_err}"
        );

        let ver_err = parse_semver("1.2").expect_err("Expected invalid semver error");
        assert!(
            ver_err.to_string().contains("Invalid semver version"),
            "Expected English semver error, got: {ver_err}"
        );
    });
}
