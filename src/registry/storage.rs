//! Low-level lock, atomic file IO, and local rule verification helpers for registry storage.

use crate::error::{Result, TermonetError};
use crate::registry::RegistryPaths;
use crate::registry::types::{
    InstalledEntry, RegistryProgram, sanitize_single_filename, sha256_hex,
};
use crate::template::safe_write;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub(super) fn current_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub(super) fn join_repo_url(base_url: &str, rel_path: &str) -> String {
    format!("{}/{}", base_url.trim_end_matches('/'), rel_path)
}

pub(super) fn normalize_rule_template_field(
    rule_text: &str,
    expected_template: Option<&str>,
) -> Result<Vec<u8>> {
    let Some(expected_template) = expected_template else {
        return Ok(rule_text.as_bytes().to_vec());
    };

    let mut table: toml::Table = toml::from_str(rule_text)?;
    let needs_update = table
        .get("template")
        .and_then(toml::Value::as_str)
        .is_none_or(|t| t != expected_template);

    if !needs_update {
        return Ok(rule_text.as_bytes().to_vec());
    }

    table.insert(
        "template".to_string(),
        toml::Value::String(expected_template.to_string()),
    );
    let serialized = toml::to_string_pretty(&table)?;
    Ok(serialized.into_bytes())
}

pub(super) fn entry_files_present(paths: &RegistryPaths, entry: &InstalledEntry) -> bool {
    if sanitize_single_filename(&entry.rule_file).is_err()
        || !paths.rules_dir.join(&entry.rule_file).is_file()
    {
        return false;
    }
    if !entry.template_file.is_empty()
        && (sanitize_single_filename(&entry.template_file).is_err()
            || !paths.templates_dir.join(&entry.template_file).is_file())
    {
        return false;
    }
    for asset in &entry.extra_templates {
        if sanitize_single_filename(&asset.file).is_err()
            || !paths.templates_dir.join(&asset.file).is_file()
        {
            return false;
        }
    }
    true
}

pub(super) fn is_entry_locally_modified(paths: &RegistryPaths, entry: &InstalledEntry) -> bool {
    if sanitize_single_filename(&entry.rule_file).is_err() {
        return true;
    }
    let rule_path = paths.rules_dir.join(&entry.rule_file);
    let rule_modified = fs::read(rule_path)
        .map(|bytes| sha256_hex(&bytes) != entry.rule_sha256)
        .unwrap_or(false);
    if rule_modified {
        return true;
    }

    if !entry.template_file.is_empty() {
        if sanitize_single_filename(&entry.template_file).is_err() {
            return true;
        }
        let tmpl_path = paths.templates_dir.join(&entry.template_file);
        let tmpl_modified = fs::read(tmpl_path)
            .map(|bytes| sha256_hex(&bytes) != entry.template_sha256)
            .unwrap_or(false);
        if tmpl_modified {
            return true;
        }
    }

    for asset in &entry.extra_templates {
        if sanitize_single_filename(&asset.file).is_err() {
            return true;
        }
        let asset_path = paths.templates_dir.join(&asset.file);
        let asset_modified = fs::read(asset_path)
            .map(|bytes| sha256_hex(&bytes) != asset.sha256)
            .unwrap_or(false);
        if asset_modified {
            return true;
        }
    }

    false
}

/// Returns `true` when `upstream` has newer versions or a changed template asset set relative to `entry`.
pub(super) fn entry_needs_upgrade(entry: &InstalledEntry, upstream: &RegistryProgram) -> bool {
    if upstream.rule_version > entry.rule_version
        || upstream.template_version > entry.template_version
        || upstream.template.is_empty() != entry.template_file.is_empty()
        || upstream.extra_templates.len() != entry.extra_templates.len()
    {
        return true;
    }

    for asset in &upstream.extra_templates {
        let Ok(local_name) = asset.local_filename() else {
            return true;
        };
        let Some(installed_asset) = entry.extra_templates.iter().find(|e| e.file == local_name)
        else {
            return true;
        };
        if asset.version > installed_asset.version {
            return true;
        }
    }

    false
}

pub(super) fn acquire_lock_file_with_timeout(
    lock_path: &Path,
    timeout: Duration,
) -> Result<fs::File> {
    if let Some(parent) = lock_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let file = fs::OpenOptions::new()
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
                    return Err(TermonetError::Registry(format!(
                        "Timed out after {:?} waiting for lock file {}",
                        timeout,
                        lock_path.display()
                    )));
                }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(fs::TryLockError::Error(e)) => return Err(e.into()),
        }
    }
}

pub(super) fn acquire_lock_file(lock_path: &Path) -> Result<fs::File> {
    acquire_lock_file_with_timeout(lock_path, Duration::from_secs(5))
}

pub(super) fn restore_or_remove_file(path: &Path, prev_bytes: Option<&[u8]>) -> Result<()> {
    match prev_bytes {
        Some(old) => crate::template::backup::atomic_write_bytes(path, old, None),
        None => match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        },
    }
}

pub(super) fn remove_file_if_exists(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn read_bytes_if_exists(path: &Path) -> Result<Option<Vec<u8>>> {
    match fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub(super) fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let text = std::str::from_utf8(bytes).map_err(|err| {
        TermonetError::Registry(format!(
            "Refusing non-UTF-8 content for {}: {}",
            path.display(),
            err
        ))
    })?;
    safe_write(path, text, false)
}
