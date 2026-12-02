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
    };

    cache.save_to_path(&file)?;

    let loaded = AppStateCache::load_from_path(&file)?;
    assert_eq!(loaded, cache);
    assert!(loaded.is_up_to_date(&CacheSource::Wallpaper(&wall_file), true));
    assert!(!loaded.is_up_to_date(
        &CacheSource::Wallpaper(Path::new("/home/user/other.png")),
        true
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
    cache.update_source(&source, true, &RgbColor::new(0, 0, 0));
    assert!(cache.is_up_to_date(&source, true));

    // Overwrite file with different size
    fs::write(
        &img_file,
        b"modified new wallpaper content with different size and data",
    )?;
    assert!(!cache.is_up_to_date(&source, true));

    // Update cache -> now up to date again
    cache.update_source(&source, true, &RgbColor::new(0, 0, 0));
    assert!(cache.is_up_to_date(&source, true));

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
    cache.update_source(&source, true, &crate::core::RgbColor::new(0x38, 0x5e, 0x72));

    assert!(cache.is_up_to_date(&source, true));
    // Toggling to light mode (is_dark = false) must invalidate cache!
    assert!(!cache.is_up_to_date(&source, false));

    // Deleting the file on disk must also invalidate cache
    let _ = fs::remove_file(&wall);
    assert!(!cache.is_up_to_date(&source, true));
}

#[test]
fn test_cache_source_switching_from_wallpaper_to_color() {
    let mut cache = AppStateCache::default();
    let wall = std::env::temp_dir().join(format!("termonet_wall2_{}.png", std::process::id()));
    fs::write(&wall, b"data").unwrap();

    let wall_source = CacheSource::Wallpaper(&wall);
    let color = crate::core::RgbColor::new(0x11, 0x22, 0x33);
    cache.update_source(&wall_source, true, &color);

    // Switching to explicit standalone color must invalidate wallpaper cache
    let color_source = CacheSource::Color(color);
    assert!(!cache.is_up_to_date(&color_source, true));

    // Update with color source
    cache.update_source(&color_source, true, &color);
    assert!(cache.is_up_to_date(&color_source, true));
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
    };
    assert!(!partial_cache.is_up_to_date(&source, true));

    let fp1 = AppStateCache::compute_config_fingerprint(
        &["kitty".into()],
        Some(&rules_dir),
        Some(&tpl_dir),
    );
    let mut cache = AppStateCache::default();
    cache.update_source_with_fingerprint(&source, true, &color, Some(fp1.clone()));
    assert!(cache.is_up_to_date_with_config(&source, true, Some(&fp1)));

    // Adding a program invalidates fingerprint
    let fp2 = AppStateCache::compute_config_fingerprint(
        &["kitty".into(), "waybar".into()],
        Some(&rules_dir),
        Some(&tpl_dir),
    );
    assert_ne!(fp1, fp2);
    assert!(!cache.is_up_to_date_with_config(&source, true, Some(&fp2)));

    // Modifying a template file invalidates fingerprint
    fs::write(tpl_dir.join("kitty.tmpl"), "background #000000").unwrap();
    let fp3 = AppStateCache::compute_config_fingerprint(
        &["kitty".into()],
        Some(&rules_dir),
        Some(&tpl_dir),
    );
    assert_ne!(fp1, fp3);
    assert!(!cache.is_up_to_date_with_config(&source, true, Some(&fp3)));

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
