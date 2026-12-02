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
