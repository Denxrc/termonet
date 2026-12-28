//! Safe backup management and atomic file writes.

use crate::error::{Result, TermonetError};
use std::fs::{self, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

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
        TermonetError::Config(crate::i18n::render_tpl(
            crate::i18n::current().err.template.backup_no_filename,
            &[("{path}", &path.display().to_string())],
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
                crate::i18n::render_tpl(
                    crate::i18n::current().err.template.broken_symlink,
                    &[
                        ("{path}", &dest.display().to_string()),
                        ("{err}", &e.to_string()),
                    ],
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
    let resolved_dest = resolve_destination(path.as_ref())?;
    let dest = resolved_dest.as_path();
    if fs::symlink_metadata(dest).is_ok_and(|m| m.is_dir()) {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            crate::i18n::current().err.template.dest_is_dir,
            &[("{path}", &dest.display().to_string())],
        )));
    }

    ensure_parent_dir_exists(dest)?;

    let file_name = dest.file_name().ok_or_else(|| {
        TermonetError::Config(crate::i18n::render_tpl(
            crate::i18n::current().err.template.dest_no_filename,
            &[("{path}", &dest.display().to_string())],
        ))
    })?;

    #[cfg(unix)]
    let target_mode: Option<u32> = {
        use std::os::unix::fs::PermissionsExt;
        mode_override.or_else(|| {
            fs::metadata(dest)
                .ok()
                .map(|m| m.permissions().mode() & 0o777)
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
                    file.set_permissions(fs::Permissions::from_mode(mode))?;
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

/// Atomically creates `dest` only if it does not already exist, returning `Ok(())` if another
/// writer won the race. Uses a synced `O_EXCL` temp file plus `hard_link` so readers never see a
/// partially written master backup, falling back to direct `create_new` on filesystems without
/// hard-link support.
fn atomic_create_new_bytes(dest: &Path, content: &[u8], mode_override: Option<u32>) -> Result<()> {
    ensure_parent_dir_exists(dest)?;

    let file_name = dest.file_name().ok_or_else(|| {
        TermonetError::Config(crate::i18n::render_tpl(
            crate::i18n::current().err.template.dest_no_filename,
            &[("{path}", &dest.display().to_string())],
        ))
    })?;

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
        if let Some(mode) = mode_override {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(mode);
        }

        match opts.open(&tmp_path) {
            Ok(mut file) => {
                let guard = TempFileGuard::new(tmp_path.clone());
                #[cfg(unix)]
                if let Some(mode) = mode_override {
                    use std::os::unix::fs::PermissionsExt;
                    file.set_permissions(fs::Permissions::from_mode(mode))?;
                }
                file.write_all(content)?;
                file.sync_all()?;
                drop(file);
                match fs::hard_link(&tmp_path, dest) {
                    Ok(()) => return Ok(()),
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => return Ok(()),
                    Err(e)
                        if matches!(
                            e.kind(),
                            ErrorKind::Unsupported | ErrorKind::PermissionDenied
                        ) =>
                    {
                        drop(guard);
                        let mut direct_opts = OpenOptions::new();
                        direct_opts.write(true).create_new(true);
                        #[cfg(unix)]
                        if let Some(mode) = mode_override {
                            use std::os::unix::fs::OpenOptionsExt;
                            direct_opts.mode(mode);
                        }
                        match direct_opts.open(dest) {
                            Ok(mut direct) => {
                                #[cfg(unix)]
                                if let Some(mode) = mode_override {
                                    use std::os::unix::fs::PermissionsExt;
                                    direct.set_permissions(fs::Permissions::from_mode(mode))?;
                                }
                                direct.write_all(content)?;
                                direct.sync_all()?;
                                return Ok(());
                            }
                            Err(de) if de.kind() == ErrorKind::AlreadyExists => return Ok(()),
                            Err(de) => return Err(de.into()),
                        }
                    }
                    Err(e) => return Err(e.into()),
                }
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
            .map(|m| m.permissions().mode() & 0o777)
    };
    #[cfg(not(unix))]
    let mode = None;

    atomic_create_new_bytes(&backup_path, &bytes, mode)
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
            .map(|m| m.permissions().mode() & 0o777)
    };
    #[cfg(not(unix))]
    let mode = None;

    atomic_write_bytes(&backup_path, &bytes, mode)
}

/// Acquires an exclusive advisory file lock on `lock_path`, retrying until `timeout`.
pub(crate) fn acquire_advisory_lock_with_timeout(
    lock_path: &Path,
    timeout: Duration,
    poll_interval: Duration,
) -> io::Result<fs::File> {
    if let Some(parent) = lock_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(lock_path)?;

    let start = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(fs::TryLockError::WouldBlock) => {
                if start.elapsed() >= timeout {
                    return Err(io::Error::new(
                        ErrorKind::TimedOut,
                        crate::i18n::render_tpl(
                            crate::i18n::current().err.template.lock_timeout,
                            &[
                                ("{timeout}", &format!("{timeout:?}")),
                                ("{path}", &lock_path.display().to_string()),
                            ],
                        ),
                    ));
                }
                std::thread::sleep(poll_interval);
            }
            Err(fs::TryLockError::Error(err)) => return Err(err),
        }
    }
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
                return Err(TermonetError::Config(crate::i18n::render_tpl(
                    crate::i18n::current().err.template.dest_is_dir,
                    &[("{path}", &effective_dest.display().to_string())],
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
#[path = "backup_test.rs"]
mod tests;
