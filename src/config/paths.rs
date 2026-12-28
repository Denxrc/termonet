//! Standard filesystem and XDG path resolutions for Termonet.

use crate::error::{Result, TermonetError};
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

const APP_DIR_NAME: &str = "termonet";

struct XdgProjectDirs {
    config_dir: PathBuf,
    state_dir: PathBuf,
}

static PROJECT_DIRS: OnceLock<Option<XdgProjectDirs>> = OnceLock::new();

fn parse_absolute_dir(raw: Option<OsString>) -> Option<PathBuf> {
    let path = PathBuf::from(raw?);
    path.is_absolute().then_some(path)
}

fn resolve_xdg_dirs(
    home: Option<PathBuf>,
    xdg_config_home: Option<OsString>,
    xdg_state_home: Option<OsString>,
) -> Option<XdgProjectDirs> {
    let config_base =
        parse_absolute_dir(xdg_config_home).or_else(|| home.as_ref().map(|h| h.join(".config")))?;
    let state_base = parse_absolute_dir(xdg_state_home)
        .or_else(|| home.as_ref().map(|h| h.join(".local/state")))?;
    Some(XdgProjectDirs {
        config_dir: config_base.join(APP_DIR_NAME),
        state_dir: state_base.join(APP_DIR_NAME),
    })
}

#[cfg(unix)]
fn passwd_home_dir() -> Option<PathBuf> {
    use std::ffi::CStr;
    use std::os::unix::ffi::OsStringExt;

    const DEFAULT_BUF_SIZE: usize = 1024;
    const MAX_BUF_SIZE: usize = 65_536;

    // SAFETY: `sysconf` has no preconditions and returns `-1` when indeterminate.
    let initial_len = match unsafe { libc::sysconf(libc::_SC_GETPW_R_SIZE_MAX) } {
        n if n > 0 => usize::try_from(n)
            .ok()
            .unwrap_or(DEFAULT_BUF_SIZE)
            .clamp(DEFAULT_BUF_SIZE, MAX_BUF_SIZE),
        _ => DEFAULT_BUF_SIZE,
    };

    let mut buf_len = initial_len;
    loop {
        let mut buf = vec![0u8; buf_len];
        // SAFETY: `libc::passwd` is a plain C struct where all-zeros is valid before `getpwuid_r` writes to it.
        let mut passwd: libc::passwd = unsafe { std::mem::zeroed() };
        let mut result: *mut libc::passwd = std::ptr::null_mut();

        // SAFETY: `buf` is initialized writable memory of length `buf.len()`; `passwd` and `result`
        // point to live stack storage for the duration of the call.
        let rc = unsafe {
            libc::getpwuid_r(
                libc::getuid(),
                &mut passwd,
                buf.as_mut_ptr().cast::<libc::c_char>(),
                buf.len(),
                &mut result,
            )
        };

        if rc == libc::ERANGE && buf_len < MAX_BUF_SIZE {
            buf_len = buf_len.saturating_mul(2).min(MAX_BUF_SIZE);
            continue;
        }
        if rc != 0 || result.is_null() || passwd.pw_dir.is_null() {
            return None;
        }

        // SAFETY: `getpwuid_r` succeeded with non-null `result` and `passwd.pw_dir`, which points
        // to a NUL-terminated string inside `buf` (still alive in this scope).
        let bytes = unsafe { CStr::from_ptr(passwd.pw_dir) }.to_bytes();
        return (!bytes.is_empty()).then(|| PathBuf::from(OsString::from_vec(bytes.to_vec())));
    }
}

#[cfg(not(unix))]
fn passwd_home_dir() -> Option<PathBuf> {
    None
}

/// Resolves standard XDG paths for configuration, state, and data.
pub struct AppPaths;

impl AppPaths {
    fn project_dirs() -> Result<&'static XdgProjectDirs> {
        PROJECT_DIRS
            .get_or_init(|| {
                resolve_xdg_dirs(
                    Self::home_dir(),
                    std::env::var_os("XDG_CONFIG_HOME"),
                    std::env::var_os("XDG_STATE_HOME"),
                )
            })
            .as_ref()
            .ok_or_else(|| {
                TermonetError::Config(
                    crate::i18n::current()
                        .err
                        .core
                        .paths_no_home_or_xdg
                        .to_string(),
                )
            })
    }

    /// Resolves the current user's home directory, checking non-empty `HOME` first
    /// and falling back to the Unix passwd entry.
    #[must_use]
    pub fn home_dir() -> Option<PathBuf> {
        if let Some(home) = std::env::var_os("HOME")
            && !home.is_empty()
        {
            return Some(PathBuf::from(home));
        }
        passwd_home_dir()
    }

    /// Returns the path to the configuration directory (`~/.config/termonet/`).
    pub fn config_dir() -> Result<PathBuf> {
        Ok(Self::project_dirs()?.config_dir.clone())
    }

    /// Returns the path to the main configuration file (`~/.config/termonet/config.toml`).
    pub fn config_file() -> Result<PathBuf> {
        Ok(Self::config_dir()?.join("config.toml"))
    }

    /// Returns the path to the user templates directory (`~/.config/termonet/templates/`).
    pub fn templates_dir() -> Result<PathBuf> {
        Ok(Self::config_dir()?.join("templates"))
    }

    /// Returns the path to the user rules directory (`~/.config/termonet/rules/`).
    pub fn rules_dir() -> Result<PathBuf> {
        Ok(Self::config_dir()?.join("rules"))
    }

    /// Returns the path to the repository sources directory (`~/.config/termonet/repos/`).
    pub fn repos_dir() -> Result<PathBuf> {
        Ok(Self::config_dir()?.join("repos"))
    }

    /// Returns the path to the user color presets directory (`~/.config/termonet/presets/`).
    pub fn presets_dir() -> Result<PathBuf> {
        Ok(Self::config_dir()?.join("presets"))
    }

    /// Returns the path to the state directory (`~/.local/state/termonet/`).
    pub fn state_dir() -> Result<PathBuf> {
        Ok(Self::project_dirs()?.state_dir.clone())
    }

    /// Returns the path to the cached registry indexes directory (`~/.local/state/termonet/registry_cache/`).
    pub fn registry_cache_dir() -> Result<PathBuf> {
        Ok(Self::state_dir()?.join("registry_cache"))
    }

    /// Returns the path to the installed registry packages manifest (`~/.local/state/termonet/installed.toml`).
    pub fn installed_file() -> Result<PathBuf> {
        Ok(Self::state_dir()?.join("installed.toml"))
    }

    /// Returns the path to the state cache file storing the last applied wallpaper hash.
    pub fn state_file() -> Result<PathBuf> {
        Ok(Self::state_dir()?.join("state.toml"))
    }

    /// Expands `~` prefix to the current user's home directory without trimming whitespace.
    #[must_use]
    pub fn expand_tilde(path: &str) -> PathBuf {
        if let Some(stripped) = path.strip_prefix("~/") {
            let rel = stripped.trim_start_matches('/');
            if let Some(home) = Self::home_dir() {
                if rel.is_empty() {
                    return home;
                }
                if Path::new(rel)
                    .components()
                    .all(|c| !matches!(c, Component::RootDir | Component::Prefix(_)))
                {
                    return home.join(rel);
                }
                return home;
            }
        } else if path == "~"
            && let Some(home) = Self::home_dir()
        {
            return home;
        }
        PathBuf::from(path)
    }

    /// Lexically normalizes `.` and `..` components without requiring the path to exist on disk.
    #[must_use]
    pub fn normalize_lexical(path: &Path) -> PathBuf {
        let mut stack: Vec<Component<'_>> = Vec::new();
        for comp in path.components() {
            match comp {
                Component::CurDir => {}
                Component::ParentDir => match stack.last() {
                    Some(Component::Normal(_)) => {
                        stack.pop();
                    }
                    Some(Component::RootDir) => {}
                    _ => stack.push(comp),
                },
                Component::Prefix(_) | Component::RootDir | Component::Normal(_) => {
                    stack.push(comp);
                }
            }
        }
        if stack.is_empty() {
            return PathBuf::from(".");
        }
        stack.into_iter().collect()
    }

    /// Expands `~`, resolves relative paths against `base_dir` if provided, and normalizes lexically.
    #[must_use]
    pub fn resolve_from_base(path: &str, base_dir: Option<&Path>) -> PathBuf {
        let expanded = Self::expand_tilde(path);
        let joined = if expanded.is_relative()
            && let Some(base) = base_dir
        {
            base.join(&expanded)
        } else {
            expanded
        };
        Self::normalize_lexical(&joined)
    }

    /// Expands `~` and resolves relative user paths against the current working directory.
    #[must_use]
    pub fn resolve_user_path(path: &str) -> PathBuf {
        let cwd = std::env::current_dir().ok();
        Self::resolve_from_base(path, cwd.as_deref())
    }
}

#[cfg(test)]
#[path = "paths_test.rs"]
mod tests;
