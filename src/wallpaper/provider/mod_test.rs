use super::*;

#[test]
fn test_all_providers_matches_compiled_features() {
    let providers = all_providers();
    let expected_count = if cfg!(feature = "wayland") { 5 } else { 0 }
        + if cfg!(feature = "de") { 2 } else { 0 }
        + if cfg!(feature = "x11") { 2 } else { 0 };
    assert_eq!(providers.len(), expected_count);

    let mut ids = std::collections::HashSet::new();
    for p in &providers {
        assert!(ids.insert(p.id()), "Duplicate provider id: {}", p.id());
    }

    let report = run_all_diagnostics();
    assert!(report.contains("Termonet Wallpaper Diagnostics"));
}

#[test]
fn test_all_providers_have_unique_ids() {
    let providers = all_providers();
    let expected_count = if cfg!(feature = "wayland") { 5 } else { 0 }
        + if cfg!(feature = "de") { 2 } else { 0 }
        + if cfg!(feature = "x11") { 2 } else { 0 };
    assert_eq!(providers.len(), expected_count);
    let mut ids = std::collections::HashSet::new();
    for p in &providers {
        assert!(ids.insert(p.id()), "Duplicate provider id: {}", p.id());
    }
}

#[test]
fn test_run_all_diagnostics_produces_report() {
    let report = run_all_diagnostics();
    assert!(report.contains("Termonet Wallpaper Diagnostics"));
    #[cfg(feature = "wayland")]
    {
        assert!(report.contains("awww / swww"));
        assert!(report.contains("hyprpaper"));
        assert!(report.contains("swaybg"));
        assert!(report.contains("mpvpaper"));
    }
    #[cfg(all(not(feature = "wayland"), not(feature = "de"), not(feature = "x11")))]
    {
        assert!(report.contains("No wallpaper backend providers are compiled"));
    }
}

#[cfg(feature = "x11")]
#[test]
fn test_parse_fehbg_with_shebang_quotes_and_spaces() {
    let temp_dir = std::env::temp_dir().join(format!("termonet_test_fehbg_{}", std::process::id()));
    let wall_dir = temp_dir.join("My Pictures");
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&wall_dir).unwrap();
    let wall_file = wall_dir.join("sunset view.png");
    std::fs::write(&wall_file, b"fake").unwrap();

    let fehbg = format!(
        "#!/bin/sh\nfeh --no-fehbg --bg-fill '{}'\n",
        wall_file.display()
    );
    assert_eq!(parse_fehbg_content(&fehbg), Some(wall_file.clone()));

    let fehbg_double_quoted = format!("#!/bin/sh\nfeh --bg-scale \"{}\"\n", wall_file.display());
    assert_eq!(parse_fehbg_content(&fehbg_double_quoted), Some(wall_file));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(feature = "x11")]
#[test]
fn test_parse_nitrogen_cfg() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_nitrogen_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();
    let wall = temp_dir.join("wall.png");
    std::fs::write(&wall, b"fake").unwrap();

    let cfg = format!(
        "[xin_0]\nfile={}\nmode=4\nbgcolor=#000000\n",
        wall.display()
    );
    let parsed = parse_nitrogen_cfg(&cfg);
    assert_eq!(parsed.get("xin_0"), Some(&wall));

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[cfg(all(unix, any(feature = "wayland", feature = "de")))]
#[test]
fn test_which_requires_executable_bit() {
    use std::os::unix::fs::PermissionsExt;

    let temp_dir = std::env::temp_dir().join(format!("termonet_test_which_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);
    std::fs::create_dir_all(&temp_dir).unwrap();

    let bin_path = temp_dir.join("dummy_tool");
    std::fs::write(&bin_path, b"#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&bin_path, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(!which_in_paths("dummy_tool", temp_dir.as_os_str()));

    std::fs::set_permissions(&bin_path, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(which_in_paths("dummy_tool", temp_dir.as_os_str()));

    let _ = std::fs::remove_dir_all(&temp_dir);
}
