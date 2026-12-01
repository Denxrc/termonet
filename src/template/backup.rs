//! Safe backup management and atomic file writes.

use crate::error::{Result, TermonetError};
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static TMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempFileGuard {
    path: Option<PathBuf>,
}

impl TempFileGuard {
    fn new(path: PathBuf) -> Self {
        Self { path: Some(path) }
    }

    fn disarm(&mut self) {
        self.path = None;
    }
}

impl Drop for TempFileGuard {
    fn drop(&mut self) {
        if let Some(ref p) = self.path {
            let _ = fs::remove_file(p);
        }
    }
}

fn ensure_parent_dir_exists(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    Ok(())
}

fn backup_path_with_suffix(path: &Path, suffix: &str) -> Result<PathBuf> {
    let file_name = path.file_name().ok_or_else(|| {
        TermonetError::Config(format!(
            "Cannot build backup path: {} has no file name",
            path.display()
        ))
    })?;
    let mut os_name = file_name.to_os_string();
    os_name.push(suffix);
    Ok(path.with_file_name(os_name))
}

/// Resolves a destination path through symlinks so atomic renames update the target
/// without replacing the symlink itself. Fails cleanly on broken symlinks.
fn resolve_destination(dest: &Path) -> Result<PathBuf> {
    match fs::symlink_metadata(dest) {
        Ok(meta) if meta.file_type().is_symlink() => fs::canonicalize(dest).map_err(|e| {
            TermonetError::Io(std::io::Error::new(
                e.kind(),
                format!(
                    "Refusing to overwrite broken symlink {}: {}",
                    dest.display(),
                    e
                ),
            ))
        }),
        _ => Ok(dest.to_path_buf()),
    }
}

/// Atomically writes raw bytes to `dest` via `O_EXCL` temp file, pre-write permissions,
/// `sync_all()`, RAII cleanup on error, and `fs::rename`.
pub fn atomic_write_bytes<P: AsRef<Path>>(
    path: P,
    content: &[u8],
    mode_override: Option<u32>,
) -> Result<()> {
    let dest = path.as_ref();
    if fs::symlink_metadata(dest).is_ok_and(|m| m.is_dir()) {
        return Err(TermonetError::Config(format!(
            "Cannot write file: destination {} is a directory",
            dest.display()
        )));
    }

    ensure_parent_dir_exists(dest)?;

    let file_name = dest.file_name().ok_or_else(|| {
        TermonetError::Config(format!(
            "Cannot write file: destination {} has no file name",
            dest.display()
        ))
    })?;

    #[cfg(unix)]
    let target_mode: Option<u32> = {
        use std::os::unix::fs::PermissionsExt;
        mode_override.or_else(|| {
            fs::metadata(dest)
                .ok()
                .map(|m| m.permissions().mode() & 0o7777)
        })
    };
    #[cfg(not(unix))]
    let _ = mode_override;

    let file_name_lossy = file_name.to_string_lossy();
    let pid = std::process::id();
    let mut last_exists_err = None;

    for _ in 0..8 {
        let seq = TMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let tmp_path =
            dest.with_file_name(format!(".{file_name_lossy}.tmp.{pid}.{seq}.{nanos:08x}"));

        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        if let Some(mode) = target_mode {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(mode);
        }

        match opts.open(&tmp_path) {
            Ok(mut file) => {
                let mut guard = TempFileGuard::new(tmp_path.clone());
                #[cfg(unix)]
                if let Some(mode) = target_mode {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&tmp_path, fs::Permissions::from_mode(mode))?;
                }
                file.write_all(content)?;
                file.sync_all()?;
                drop(file);
                fs::rename(&tmp_path, dest)?;
                guard.disarm();
                return Ok(());
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                last_exists_err = Some(e);
            }
            Err(e) => return Err(e.into()),
        }
    }

    Err(last_exists_err
        .unwrap_or_else(|| std::io::Error::new(ErrorKind::AlreadyExists, "tmp collision"))
        .into())
}

/// Ensures that a master backup (`<file>.original`) exists for the given file if `create_backup` is true.
/// Master backup is created once on initial integration and is never overwritten.
pub fn ensure_master_backup<P: AsRef<Path>>(path: P, create_backup: bool) -> Result<()> {
    if !create_backup {
        return Ok(());
    }
    let original_path = path.as_ref();
    let backup_path = backup_path_with_suffix(original_path, ".original")?;

    match fs::symlink_metadata(&backup_path) {
        Ok(_) => return Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }

    let bytes = match fs::read(original_path) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };

    #[cfg(unix)]
    let mode = {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(original_path)
            .ok()
            .map(|m| m.permissions().mode() & 0o7777)
    };
    #[cfg(not(unix))]
    let mode = None;

    atomic_write_bytes(&backup_path, &bytes, mode)
}

/// Creates a temporary safety backup (`<file>.bak`) before applying any modifications.
pub fn create_safety_backup<P: AsRef<Path>>(path: P) -> Result<()> {
    let original_path = path.as_ref();
    let backup_path = backup_path_with_suffix(original_path, ".bak")?;

    let bytes = match fs::read(original_path) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.into()),
    };

    #[cfg(unix)]
    let mode = {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(original_path)
            .ok()
            .map(|m| m.permissions().mode() & 0o7777)
    };
    #[cfg(not(unix))]
    let mode = None;

    atomic_write_bytes(&backup_path, &bytes, mode)
}

/// Safely writes content to disk by creating parent directories and writing atomically.
/// If `create_backup` is true, creates a temporary safety backup (`<file>.bak`) before overwriting an existing file.
/// If `create_backup` is false, updates the file directly without cluttering directories with backup copies.
pub fn safe_write<P: AsRef<Path>>(path: P, content: &str, create_backup: bool) -> Result<()> {
    let dest = path.as_ref();
    let effective_dest = resolve_destination(dest)?;

    match fs::metadata(&effective_dest) {
        Ok(meta) => {
            if meta.is_dir() {
                return Err(TermonetError::Config(format!(
                    "Cannot write file: destination {} is a directory",
                    effective_dest.display()
                )));
            }
            if meta.len() == content.len() as u64
                && let Ok(existing) = fs::read_to_string(&effective_dest)
                && existing == content
            {
                return Ok(());
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(e.into()),
    }

    if create_backup {
        create_safety_backup(dest)?;
    }

    atomic_write_bytes(&effective_dest, content.as_bytes(), None)
}

#[cfg(test)]
mod tests {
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
}
