use super::*;

#[test]
fn test_state_cache_roundtrip() -> Result<()> {
    let temp_dir = std::env::temp_dir().join(format!("termonet_test_state_{}", std::process::id()));
    let _ = fs::create_dir_all(&temp_dir);
    let file = temp_dir.join("state.toml");
    let wall_file = temp_dir.join("wall.png");
    fs::write(&wall_file, b"test_wallpaper_content")?;

    let hash = AppStateCache::compute_hash(&wall_file);
    let cache = AppStateCache {
        last_wallpaper_path: Some(wall_file.display().to_string()),
        last_wallpaper_hash: hash,
        last_seed_color: Some("#385e72".into()),
        last_is_dark: Some(true),
        last_config_fingerprint: None,
        last_registry_sync_at: None,
        ..Default::default()
    };

    cache.save_to_path(&file)?;

    let loaded = AppStateCache::load_from_path(&file)?;
    assert_eq!(loaded, cache);
    assert!(loaded.is_up_to_date_with_options(
        &CacheSource::Wallpaper(&wall_file),
        true,
        None,
        PaletteOptions::default(),
    ));
    assert!(!loaded.is_up_to_date_with_options(
        &CacheSource::Wallpaper(Path::new("/home/user/other.png")),
        true,
        None,
        PaletteOptions::default(),
    ));

    let _ = fs::remove_file(&file);
    let _ = fs::remove_file(&wall_file);
    let _ = fs::remove_dir(&temp_dir);
    Ok(())
}

#[test]
fn test_state_cache_mtime_invalidation() -> Result<()> {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_state_mtime_{}", std::process::id()));
    let _ = fs::create_dir_all(&temp_dir);
    let img_file = temp_dir.join("current_wall.png");
    fs::write(&img_file, b"initial wallpaper content")?;

    let mut cache = AppStateCache::default();
    let source = CacheSource::Wallpaper(&img_file);
    cache.update_source_with_options(
        &source,
        true,
        &RgbColor::new(0, 0, 0),
        None,
        PaletteOptions::default(),
    );
    assert!(cache.is_up_to_date_with_options(&source, true, None, PaletteOptions::default()));

    // Overwrite file with different size
    fs::write(
        &img_file,
        b"modified new wallpaper content with different size and data",
    )?;
    assert!(!cache.is_up_to_date_with_options(&source, true, None, PaletteOptions::default()));

    // Update cache -> now up to date again
    cache.update_source_with_options(
        &source,
        true,
        &RgbColor::new(0, 0, 0),
        None,
        PaletteOptions::default(),
    );
    assert!(cache.is_up_to_date_with_options(&source, true, None, PaletteOptions::default()));

    let _ = fs::remove_file(&img_file);
    let _ = fs::remove_dir(&temp_dir);
    Ok(())
}

#[test]
fn test_cache_invalidation_on_theme_mode_switch() {
    let mut cache = AppStateCache::default();
    let wall = std::env::temp_dir().join(format!("termonet_test_wall_{}.png", std::process::id()));
    fs::write(&wall, b"fake_png_data").unwrap();

    let source = CacheSource::Wallpaper(&wall);
    cache.update_source_with_options(
        &source,
        true,
        &crate::core::RgbColor::new(0x38, 0x5e, 0x72),
        None,
        PaletteOptions::default(),
    );

    assert!(cache.is_up_to_date_with_options(&source, true, None, PaletteOptions::default()));
    // Toggling to light mode (is_dark = false) must invalidate cache!
    assert!(!cache.is_up_to_date_with_options(&source, false, None, PaletteOptions::default()));

    // Deleting the file on disk must also invalidate cache
    let _ = fs::remove_file(&wall);
    assert!(!cache.is_up_to_date_with_options(&source, true, None, PaletteOptions::default()));
}

#[test]
fn test_cache_source_switching_from_wallpaper_to_color() {
    let mut cache = AppStateCache::default();
    let wall = std::env::temp_dir().join(format!("termonet_wall2_{}.png", std::process::id()));
    fs::write(&wall, b"data").unwrap();

    let wall_source = CacheSource::Wallpaper(&wall);
    let color = crate::core::RgbColor::new(0x11, 0x22, 0x33);
    cache.update_source_with_options(&wall_source, true, &color, None, PaletteOptions::default());

    // Switching to explicit standalone color must invalidate wallpaper cache
    let color_source = CacheSource::Color(color);
    assert!(!cache.is_up_to_date_with_options(
        &color_source,
        true,
        None,
        PaletteOptions::default()
    ));

    // Update with color source
    cache.update_source_with_options(&color_source, true, &color, None, PaletteOptions::default());
    assert!(cache.is_up_to_date_with_options(&color_source, true, None, PaletteOptions::default()));
    assert_eq!(cache.last_wallpaper_path, None);
    assert_eq!(cache.last_wallpaper_hash, None);
    assert_eq!(cache.last_seed_color.as_deref(), Some("#112233"));

    let _ = fs::remove_file(&wall);
}

#[test]
fn test_cache_invalidates_when_hash_missing_or_config_changes() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_state_fp_{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_dir);
    let rules_dir = temp_dir.join("rules");
    let tpl_dir = temp_dir.join("templates");
    fs::create_dir_all(&rules_dir).unwrap();
    fs::create_dir_all(&tpl_dir).unwrap();

    let wall = temp_dir.join("wall.png");
    fs::write(&wall, b"img").unwrap();
    let source = CacheSource::Wallpaper(&wall);
    let color = RgbColor::new(0x11, 0x22, 0x33);

    // Missing last_wallpaper_hash must NOT count as up-to-date
    let partial_cache = AppStateCache {
        last_wallpaper_path: Some(wall.display().to_string()),
        last_wallpaper_hash: None,
        last_seed_color: Some("#112233".into()),
        last_is_dark: Some(true),
        last_config_fingerprint: None,
        last_registry_sync_at: None,
        ..Default::default()
    };
    assert!(!partial_cache.is_up_to_date_with_options(
        &source,
        true,
        None,
        PaletteOptions::default()
    ));

    let fp1 = AppStateCache::compute_config_fingerprint(
        &["kitty".into()],
        Some(&rules_dir),
        Some(&tpl_dir),
    );
    let mut cache = AppStateCache::default();
    cache.update_source_with_options(
        &source,
        true,
        &color,
        Some(fp1.clone()),
        PaletteOptions::default(),
    );
    assert!(cache.is_up_to_date_with_options(&source, true, Some(&fp1), PaletteOptions::default()));

    // Adding a program invalidates fingerprint
    let fp2 = AppStateCache::compute_config_fingerprint(
        &["kitty".into(), "waybar".into()],
        Some(&rules_dir),
        Some(&tpl_dir),
    );
    assert_ne!(fp1, fp2);
    assert!(!cache.is_up_to_date_with_options(
        &source,
        true,
        Some(&fp2),
        PaletteOptions::default()
    ));

    // Modifying a template file invalidates fingerprint
    fs::write(tpl_dir.join("kitty.tmpl"), "background #000000").unwrap();
    let fp3 = AppStateCache::compute_config_fingerprint(
        &["kitty".into()],
        Some(&rules_dir),
        Some(&tpl_dir),
    );
    assert_ne!(fp1, fp3);
    assert!(!cache.is_up_to_date_with_options(
        &source,
        true,
        Some(&fp3),
        PaletteOptions::default()
    ));

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_state_cache_roundtrip_with_last_registry_sync_at() -> Result<()> {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_state_sync_{}", std::process::id()));
    let _ = fs::create_dir_all(&temp_dir);
    let file = temp_dir.join("state.toml");

    let cache = AppStateCache {
        last_registry_sync_at: Some(1_764_250_000),
        ..Default::default()
    };
    cache.save_to_path(&file)?;
    let loaded = AppStateCache::load_from_path(&file)?;
    assert_eq!(loaded.last_registry_sync_at, Some(1_764_250_000));

    let _ = fs::remove_dir_all(&temp_dir);
    Ok(())
}

#[test]
fn test_compute_hash_changes_when_inode_changes() -> Result<()> {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_state_ino_{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_dir);
    fs::create_dir_all(&temp_dir)?;

    let file_a = temp_dir.join("a.png");
    let file_b = temp_dir.join("b.png");
    fs::write(&file_a, b"same-size-bytes")?;
    fs::write(&file_b, b"different-bytes")?;

    // Force identical mtime on both files so only inode differs
    let fixed_time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    fs::OpenOptions::new()
        .write(true)
        .open(&file_a)?
        .set_modified(fixed_time)?;
    fs::OpenOptions::new()
        .write(true)
        .open(&file_b)?
        .set_modified(fixed_time)?;

    let h_a = AppStateCache::compute_hash(&file_a).unwrap();
    let h_b = AppStateCache::compute_hash(&file_b).unwrap();
    assert_ne!(h_a, h_b, "Distinct inodes must produce distinct hashes");

    let _ = fs::remove_dir_all(&temp_dir);
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_config_fingerprint_handles_subdirs_and_non_utf8_names() -> Result<()> {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_state_sub_{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_dir);
    let rules_dir = temp_dir.join("rules");
    let sub_dir = temp_dir.join("templates").join("nested");
    fs::create_dir_all(&rules_dir)?;
    fs::create_dir_all(&sub_dir)?;

    let fp_empty = AppStateCache::compute_config_fingerprint(
        &[],
        Some(&rules_dir),
        Some(&temp_dir.join("templates")),
    );

    let sub_file = sub_dir.join("partial.tmpl");
    fs::write(&sub_file, b"ok")?;
    let fp_nested = AppStateCache::compute_config_fingerprint(
        &[],
        Some(&rules_dir),
        Some(&temp_dir.join("templates")),
    );
    assert_ne!(fp_empty, fp_nested);

    let non_utf8_name = OsStr::from_bytes(b"bad_\xff_rule.toml");
    fs::write(rules_dir.join(non_utf8_name), b"version = 1")?;
    let fp_non_utf8 = AppStateCache::compute_config_fingerprint(
        &[],
        Some(&rules_dir),
        Some(&temp_dir.join("templates")),
    );
    assert_ne!(fp_nested, fp_non_utf8);

    let _ = fs::remove_dir_all(&temp_dir);
    Ok(())
}

#[test]
fn test_load_corrupt_state_returns_warning() -> Result<()> {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_state_warn_{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_dir);
    fs::create_dir_all(&temp_dir)?;
    let file = temp_dir.join("state.toml");
    fs::write(&file, "not valid = [toml")?;

    let (cache, warning) = AppStateCache::load_with_warning_from_path(&file)?;
    assert_eq!(cache, AppStateCache::default());
    assert!(warning.is_some());

    let _ = fs::remove_dir_all(&temp_dir);
    Ok(())
}

#[test]
fn test_state_cache_invalidates_on_variant_contrast_and_preset_fingerprint() -> Result<()> {
    use crate::core::{PaletteOptions, SchemeVariant};

    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_state_opts_{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_dir);
    fs::create_dir_all(&temp_dir)?;
    let wall = temp_dir.join("wall.png");
    fs::write(&wall, b"wallpaper-bytes")?;

    let wall_source = CacheSource::Wallpaper(&wall);
    let color = RgbColor::new(0x38, 0x5e, 0x72);
    let vibrant_opts = PaletteOptions {
        variant: SchemeVariant::Vibrant,
        contrast_level: 0.25,
    };

    let mut cache = AppStateCache::default();
    cache.update_source_with_options(&wall_source, true, &color, Some("fp1".into()), vibrant_opts);
    assert!(cache.is_up_to_date_with_options(&wall_source, true, Some("fp1"), vibrant_opts));
    assert!(!cache.is_up_to_date_with_options(
        &wall_source,
        true,
        Some("fp1"),
        PaletteOptions {
            variant: SchemeVariant::Content,
            contrast_level: 0.25,
        }
    ));
    assert!(!cache.is_up_to_date_with_options(
        &wall_source,
        true,
        Some("fp1"),
        PaletteOptions {
            variant: SchemeVariant::Vibrant,
            contrast_level: 0.5,
        }
    ));
    assert!(!cache.is_up_to_date_with_options(
        &CacheSource::Preset {
            name: "nord",
            fingerprint: "builtin:nord:v1",
        },
        true,
        Some("fp1"),
        vibrant_opts
    ));

    // Normalize -0.0 contrast on update
    cache.update_source_with_options(
        &wall_source,
        true,
        &color,
        Some("fp1".into()),
        PaletteOptions {
            variant: SchemeVariant::Content,
            contrast_level: -0.0,
        },
    );
    assert_eq!(cache.last_contrast_level, Some(0.0));
    assert!(!cache.last_contrast_level.unwrap().is_sign_negative());

    // Switch to Preset source
    let preset_src = CacheSource::Preset {
        name: "nord",
        fingerprint: "local:nord:0000000000000001",
    };
    cache.update_source_with_options(&preset_src, true, &color, Some("fp1".into()), vibrant_opts);
    assert_eq!(cache.last_wallpaper_path, None);
    assert_eq!(cache.last_wallpaper_hash, None);
    assert_eq!(cache.last_scheme_variant, None);
    assert_eq!(cache.last_contrast_level, None);
    assert_eq!(cache.last_preset.as_deref(), Some("nord"));
    assert_eq!(
        cache.last_preset_fingerprint.as_deref(),
        Some("local:nord:0000000000000001")
    );
    assert!(cache.is_up_to_date_with_options(
        &preset_src,
        true,
        Some("fp1"),
        PaletteOptions::default()
    ));
    // Fingerprint edit invalidates preset cache
    assert!(!cache.is_up_to_date_with_options(
        &CacheSource::Preset {
            name: "nord",
            fingerprint: "local:nord:0000000000000002",
        },
        true,
        Some("fp1"),
        PaletteOptions::default()
    ));
    // Preset name change invalidates cache
    assert!(!cache.is_up_to_date_with_options(
        &CacheSource::Preset {
            name: "catppuccin",
            fingerprint: "local:nord:0000000000000001",
        },
        true,
        Some("fp1"),
        PaletteOptions::default()
    ));
    // Switching back to Wallpaper or Color invalidates preset cache
    assert!(!cache.is_up_to_date_with_options(
        &wall_source,
        true,
        Some("fp1"),
        PaletteOptions::default()
    ));
    assert!(!cache.is_up_to_date_with_options(
        &CacheSource::Color(color),
        true,
        Some("fp1"),
        PaletteOptions::default()
    ));

    // Legacy v1.7.3 state.toml (without variant/contrast/preset fields)
    let legacy_hash = AppStateCache::compute_hash(&wall).unwrap();
    let legacy_toml = format!(
        "last_wallpaper_path = {}\nlast_wallpaper_hash = \"{}\"\nlast_seed_color = \"#385e72\"\nlast_is_dark = true\n",
        toml::Value::String(wall.display().to_string()),
        legacy_hash
    );
    let legacy_file = temp_dir.join("legacy_state.toml");
    fs::write(&legacy_file, legacy_toml)?;
    let legacy = AppStateCache::load_from_path(&legacy_file)?;
    assert!(legacy.is_up_to_date_with_options(&wall_source, true, None, PaletteOptions::default()));
    assert!(!legacy.is_up_to_date_with_options(
        &wall_source,
        true,
        None,
        PaletteOptions {
            variant: SchemeVariant::Vibrant,
            contrast_level: 0.0,
        }
    ));
    assert!(!legacy.is_up_to_date_with_options(
        &wall_source,
        true,
        None,
        PaletteOptions {
            variant: SchemeVariant::Content,
            contrast_level: 0.5,
        }
    ));

    let _ = fs::remove_dir_all(&temp_dir);
    Ok(())
}

#[test]
fn test_state_cache_seed_candidates_roundtrip_and_stale_clearing() -> Result<()> {
    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_state_candidates_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&temp_dir);
    fs::create_dir_all(&temp_dir)?;

    let state_file = temp_dir.join("state.toml");
    let wall_a = temp_dir.join("wall_a.png");
    let wall_b = temp_dir.join("wall_b.png");
    fs::write(&wall_a, b"wallpaper_a_bytes")?;
    fs::write(&wall_b, b"wallpaper_b_bytes")?;

    let six_candidates = [
        RgbColor::new(0x11, 0x22, 0x33),
        RgbColor::new(0x44, 0x55, 0x66),
        RgbColor::new(0x77, 0x88, 0x99),
        RgbColor::new(0xaa, 0xbb, 0xcc),
        RgbColor::new(0xdd, 0xee, 0xff),
        RgbColor::new(0x12, 0x34, 0x56),
    ];

    // 1. set_seed_candidates caps at 5 and roundtrips through TOML
    let mut cache = AppStateCache::default();
    let wall_a_src = CacheSource::Wallpaper(&wall_a);
    cache.update_source_with_options(
        &wall_a_src,
        true,
        &six_candidates[0],
        None,
        PaletteOptions::default(),
    );
    cache.set_seed_candidates(&six_candidates);
    assert_eq!(cache.last_seed_candidates.as_ref().map(Vec::len), Some(5));

    cache.save_to_path(&state_file)?;
    let loaded = AppStateCache::load_from_path(&state_file)?;
    assert_eq!(loaded.cached_seed_candidates(), six_candidates[..5]);

    // 2. Invalid entries in last_seed_candidates are skipped gracefully
    let mut mixed = loaded.clone();
    mixed.last_seed_candidates = Some(vec![
        "#112233".into(),
        "not-a-color".into(),
        "#445566".into(),
    ]);
    assert_eq!(
        mixed.cached_seed_candidates(),
        vec![six_candidates[0], six_candidates[1]]
    );

    // 3. Empty slice clears last_seed_candidates to None
    mixed.set_seed_candidates(&[]);
    assert_eq!(mixed.last_seed_candidates, None);
    assert!(mixed.cached_seed_candidates().is_empty());

    // 4. Legacy TOML without last_seed_candidates deserializes cleanly
    let legacy_file = temp_dir.join("legacy.toml");
    fs::write(
        &legacy_file,
        "last_seed_color = \"#112233\"\nlast_is_dark = true\n",
    )?;
    let legacy = AppStateCache::load_from_path(&legacy_file)?;
    assert_eq!(legacy.last_seed_candidates, None);
    assert!(legacy.cached_seed_candidates().is_empty());

    // 5. Updating with the SAME wallpaper (same path & hash) preserves candidates
    let mut same_wall = loaded.clone();
    same_wall.update_source_with_options(
        &wall_a_src,
        false,
        &six_candidates[1],
        None,
        PaletteOptions::default(),
    );
    assert_eq!(
        same_wall.cached_seed_candidates(),
        six_candidates[..5],
        "Updating same wallpaper (unchanged path & hash) must preserve candidates"
    );

    // 6. Switching to a DIFFERENT wallpaper path clears stale candidates
    let mut diff_path = loaded.clone();
    diff_path.update_source_with_options(
        &CacheSource::Wallpaper(&wall_b),
        true,
        &six_candidates[0],
        None,
        PaletteOptions::default(),
    );
    assert_eq!(
        diff_path.last_seed_candidates, None,
        "Switching to a different wallpaper path must clear stale candidates"
    );

    // 7. Modifying the same wallpaper file (hash change) clears stale candidates
    let mut diff_hash = loaded.clone();
    fs::write(&wall_a, b"wallpaper_a_modified_content_longer")?;
    diff_hash.update_source_with_options(
        &CacheSource::Wallpaper(&wall_a),
        true,
        &six_candidates[0],
        None,
        PaletteOptions::default(),
    );
    assert_eq!(
        diff_hash.last_seed_candidates, None,
        "Wallpaper file hash change must clear stale candidates"
    );

    // 8. Switching to Color source clears stale candidates
    let mut to_color = loaded.clone();
    to_color.update_source_with_options(
        &CacheSource::Color(six_candidates[0]),
        true,
        &six_candidates[0],
        None,
        PaletteOptions::default(),
    );
    assert_eq!(
        to_color.last_seed_candidates, None,
        "Switching to Color source must clear stale candidates"
    );

    // 9. Switching to Preset source clears stale candidates
    let mut to_preset = loaded;
    to_preset.update_source_with_options(
        &CacheSource::Preset {
            name: "nord",
            fingerprint: "builtin:nord:v1",
        },
        true,
        &six_candidates[0],
        None,
        PaletteOptions::default(),
    );
    assert_eq!(
        to_preset.last_seed_candidates, None,
        "Switching to Preset source must clear stale candidates"
    );

    let _ = fs::remove_dir_all(&temp_dir);
    Ok(())
}

#[cfg(unix)]
#[test]
fn test_config_fingerprint_survives_symlink_cycle_and_tracks_symlinked_file() -> Result<()> {
    use std::os::unix::fs::symlink;

    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_symlink_cycle_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&temp_dir);
    let rules_dir = temp_dir.join("rules");
    let templates_dir = temp_dir.join("templates");
    fs::create_dir_all(&rules_dir)?;
    fs::create_dir_all(&templates_dir)?;

    // Create symlink cycles that would overflow the stack if symlinked dirs were recursed.
    symlink(".", rules_dir.join("self_loop"))?;
    symlink("..", templates_dir.join("parent_loop"))?;

    let fp_cycles =
        AppStateCache::compute_config_fingerprint(&[], Some(&rules_dir), Some(&templates_dir));
    assert_eq!(fp_cycles.len(), 16);
    assert!(fp_cycles.bytes().all(|b| b.is_ascii_hexdigit()));

    // Symlinked regular rule files must still invalidate the fingerprint when modified.
    let external_file = temp_dir.join("external.toml");
    fs::write(&external_file, b"version = 1")?;
    symlink(&external_file, rules_dir.join("linked.toml"))?;
    let fp_before =
        AppStateCache::compute_config_fingerprint(&[], Some(&rules_dir), Some(&templates_dir));

    fs::write(&external_file, b"version = 1\nname = \"Modified\"")?;
    let fp_after =
        AppStateCache::compute_config_fingerprint(&[], Some(&rules_dir), Some(&templates_dir));
    assert_ne!(fp_before, fp_after);

    let _ = fs::remove_dir_all(&temp_dir);
    Ok(())
}
