use super::*;

#[test]
fn test_safe_write_respects_backup_flag() {
    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_backup_{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_dir);
    let test_file = temp_dir.join("sub").join("test_write.txt");

    // 1. Initial write
    assert!(safe_write(&test_file, "initial content", false).is_ok());
    assert!(test_file.exists());
    assert_eq!(fs::read_to_string(&test_file).unwrap(), "initial content");

    // 2. Second write with identical content should succeed without error
    assert!(safe_write(&test_file, "initial content", false).is_ok());
    assert_eq!(fs::read_to_string(&test_file).unwrap(), "initial content");

    // 3. Write with modified content and create_backup = false -> NO .bak created!
    assert!(safe_write(&test_file, "clean updated content", false).is_ok());
    assert_eq!(
        fs::read_to_string(&test_file).unwrap(),
        "clean updated content"
    );
    let bak_file = test_file.with_file_name(format!(
        "{}.bak",
        test_file.file_name().unwrap().to_string_lossy()
    ));
    assert!(
        !bak_file.exists(),
        ".bak should not exist when create_backup is false"
    );

    // 4. Write with modified content and create_backup = true -> creates .bak
    assert!(safe_write(&test_file, "backed-up content", true).is_ok());
    assert_eq!(fs::read_to_string(&test_file).unwrap(), "backed-up content");
    assert!(
        bak_file.exists(),
        ".bak must exist when create_backup is true"
    );
    assert_eq!(
        fs::read_to_string(&bak_file).unwrap(),
        "clean updated content"
    );

    // 5. Test master backup
    assert!(ensure_master_backup(&test_file, false).is_ok());
    let master_bak = test_file.with_extension("txt.original");
    assert!(
        !master_bak.exists(),
        ".original should not exist when create_backup is false"
    );

    assert!(ensure_master_backup(&test_file, true).is_ok());
    assert!(
        master_bak.exists(),
        ".original must exist when create_backup is true"
    );

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_safe_write_preserves_symlinks_and_permissions() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_symlink_{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_dir);
    fs::create_dir_all(&temp_dir).unwrap();

    let real_target = temp_dir.join("dotfiles_kitty.conf");
    let link_path = temp_dir.join("kitty.conf");
    fs::write(&real_target, "old content").unwrap();
    fs::set_permissions(&real_target, fs::Permissions::from_mode(0o750)).unwrap();
    symlink(&real_target, &link_path).unwrap();

    safe_write(&link_path, "new content", false).unwrap();

    // Symlink must still be a symlink, and target must have updated content + preserved perms
    assert!(
        fs::symlink_metadata(&link_path)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read_to_string(&real_target).unwrap(), "new content");
    let mode = fs::metadata(&real_target).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o750);

    // Broken symlink must fail cleanly without destroying the symlink
    let broken_link = temp_dir.join("broken.conf");
    symlink(temp_dir.join("missing_target.conf"), &broken_link).unwrap();
    assert!(safe_write(&broken_link, "data", false).is_err());
    assert!(
        fs::symlink_metadata(&broken_link)
            .unwrap()
            .file_type()
            .is_symlink()
    );

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn test_backup_rejects_empty_file_name_and_relative_parent_is_safe() {
    assert!(create_safety_backup(Path::new("/")).is_err());
    assert!(ensure_master_backup(Path::new("/"), true).is_err());
    assert!(ensure_parent_dir_exists(Path::new("bare_filename.toml")).is_ok());
}

#[test]
fn test_atomic_write_bytes_creates_file_and_sets_permissions() {
    use std::os::unix::fs::PermissionsExt;

    let temp_dir =
        std::env::temp_dir().join(format!("termonet_test_atomic_bytes_{}", std::process::id()));
    let _ = fs::remove_dir_all(&temp_dir);
    let file = temp_dir.join("secret.conf");

    atomic_write_bytes(&file, b"secret=1\n", Some(0o600)).unwrap();
    assert_eq!(fs::read(&file).unwrap(), b"secret=1\n");
    let mode = fs::metadata(&file).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);

    let _ = fs::remove_dir_all(&temp_dir);
}

#[cfg(unix)]
#[test]
fn test_atomic_write_bytes_and_config_save_preserve_symlinks() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let temp_dir = std::env::temp_dir().join(format!(
        "termonet_test_atomic_symlink_{}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&temp_dir);
    fs::create_dir_all(&temp_dir).unwrap();

    let real_target = temp_dir.join("real_target.conf");
    let link_path = temp_dir.join("link_target.conf");
    fs::write(&real_target, b"old").unwrap();
    fs::set_permissions(&real_target, fs::Permissions::from_mode(0o640)).unwrap();
    symlink(&real_target, &link_path).unwrap();

    atomic_write_bytes(&link_path, b"updated", None).unwrap();
    assert!(
        fs::symlink_metadata(&link_path)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read(&real_target).unwrap(), b"updated");
    let mode = fs::metadata(&real_target).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o640);

    let real_cfg = temp_dir.join("dotfiles_config.toml");
    let link_cfg = temp_dir.join("config.toml");
    fs::write(&real_cfg, "").unwrap();
    symlink(&real_cfg, &link_cfg).unwrap();
    crate::config::AppConfig::default()
        .save_to_path(&link_cfg)
        .unwrap();
    assert!(
        fs::symlink_metadata(&link_cfg)
            .unwrap()
            .file_type()
            .is_symlink()
    );
    assert!(crate::config::AppConfig::load_from_path(&real_cfg).is_ok());

    let broken_link = temp_dir.join("broken_atomic.conf");
    symlink(temp_dir.join("does_not_exist.conf"), &broken_link).unwrap();
    assert!(atomic_write_bytes(&broken_link, b"data", None).is_err());
    assert!(
        fs::symlink_metadata(&broken_link)
            .unwrap()
            .file_type()
            .is_symlink()
    );

    let _ = fs::remove_dir_all(&temp_dir);
}
