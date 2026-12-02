//! Target path containment policy, rule ID sanitization, and reload hook trust classifier.

use crate::config::AppPaths;
use crate::error::{Result, TermonetError};
use std::fs;
use std::io::ErrorKind;
#[cfg(test)]
use std::path::Component;
use std::path::{Path, PathBuf};

const FORBIDDEN_HOME_SUBPATHS: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".pki",
    ".aws",
    ".kube",
    ".docker",
    ".local/share/keyrings",
    ".netrc",
    ".git-credentials",
    ".npmrc",
    ".pypirc",
    ".cargo/credentials.toml",
    ".bashrc",
    ".bash_profile",
    ".bash_login",
    ".profile",
    ".zshrc",
    ".zshenv",
    ".zprofile",
    ".zlogin",
    ".config/fish/config.fish",
    ".xinitrc",
    ".xprofile",
    ".xsession",
    ".config/autostart",
    ".config/systemd/user",
    ".local/bin",
    "bin",
    ".config/termonet",
    ".local/state/termonet",
];

pub(super) fn sanitize_rule_id(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch == '/' || ch == '\\' || ch.is_control() {
            out.push('_');
        } else {
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        }
    }
    if out == "." || out == ".." {
        "_".to_string()
    } else {
        out
    }
}

fn resolve_canonical_destination(path: &Path) -> Result<PathBuf> {
    match fs::symlink_metadata(path) {
        Ok(_) => fs::canonicalize(path).map_err(|e| {
            TermonetError::Io(std::io::Error::new(
                e.kind(),
                format!("Cannot resolve destination {}: {}", path.display(), e),
            ))
        }),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            let mut tail: Vec<std::ffi::OsString> = Vec::new();
            let mut cur = path;
            loop {
                match fs::symlink_metadata(cur) {
                    Ok(_) => {
                        let mut resolved = fs::canonicalize(cur)?;
                        for comp in tail.into_iter().rev() {
                            if comp == ".." {
                                resolved.pop();
                            } else if comp != "." {
                                resolved.push(comp);
                            }
                        }
                        return Ok(resolved);
                    }
                    Err(err) if err.kind() == ErrorKind::NotFound => {
                        if let Some(name) = cur.file_name() {
                            tail.push(name.to_os_string());
                            cur = cur.parent().unwrap_or_else(|| Path::new(""));
                            if cur.as_os_str().is_empty() {
                                let base = if path.is_absolute() {
                                    PathBuf::from("/")
                                } else {
                                    std::env::current_dir()?
                                };
                                let mut resolved = fs::canonicalize(base)?;
                                for comp in tail.into_iter().rev() {
                                    if comp == ".." {
                                        resolved.pop();
                                    } else if comp != "." {
                                        resolved.push(comp);
                                    }
                                }
                                return Ok(resolved);
                            }
                        } else {
                            return Ok(path.to_path_buf());
                        }
                    }
                    Err(err) => return Err(err.into()),
                }
            }
        }
        Err(e) => Err(e.into()),
    }
}

#[cfg(test)]
fn is_isolated_test_temp_path(resolved: &Path) -> bool {
    let canon_tmp = fs::canonicalize(std::env::temp_dir()).unwrap_or_else(|_| std::env::temp_dir());
    let Ok(rel) = resolved.strip_prefix(&canon_tmp) else {
        return false;
    };
    matches!(
        rel.components().next(),
        Some(Component::Normal(first)) if first.to_string_lossy().starts_with("termonet_")
    )
}

/// Validates that a rule's destination (`output_path` or `target_config`) resolves inside
/// the user's home directory and does not target forbidden system, credential, shell,
/// autostart, or Termonet internal configuration/state paths.
pub fn check_target_path_safety(path: &Path) -> Result<()> {
    let resolved = resolve_canonical_destination(path)?;
    let home = AppPaths::home_dir().ok_or_else(|| {
        TermonetError::Config("Unable to determine user home directory for path validation".into())
    })?;
    let canon_home = fs::canonicalize(&home).unwrap_or(home);

    if let Ok(rel) = resolved.strip_prefix(&canon_home) {
        if rel.as_os_str().is_empty() {
            return Err(TermonetError::Config(format!(
                "Refusing to overwrite user home directory: {}",
                path.display()
            )));
        }
        for forbidden in FORBIDDEN_HOME_SUBPATHS {
            let forbidden_path = Path::new(forbidden);
            if rel == forbidden_path || rel.starts_with(forbidden_path) {
                return Err(TermonetError::Config(format!(
                    "Refusing to write to protected path {}: matches forbidden location '~/{}'",
                    path.display(),
                    forbidden
                )));
            }
        }
        return Ok(());
    }

    #[cfg(test)]
    if is_isolated_test_temp_path(&resolved) {
        return Ok(());
    }

    Err(TermonetError::Config(format!(
        "Refusing to write path outside user home directory: {} (resolved to {})",
        path.display(),
        resolved.display()
    )))
}

/// Security classification of a `reload_cmd` hook command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookTrustLevel {
    /// Standard, well-known safe reloader invocation (e.g. `pkill -USR1`, `hyprctl reload`).
    Green,
    /// Non-standard or custom command/script (allowed, shown with visual warning on install).
    Yellow,
    /// Dangerous command (privilege escalation, network fetch, shell injection, destructive/power ops).
    Red,
}

const RED_HOOK_COMMANDS: &[&str] = &[
    "sudo", "doas", "pkexec", "su", "run0", "curl", "wget", "nc", "ncat", "netcat", "socat", "ssh",
    "scp", "rsync", "ftp", "sftp", "eval", "exec", "base64", "python", "python2", "python3",
    "perl", "ruby", "node", "nodejs", "php", "lua", "awk", "rm", "rmdir", "shred", "dd", "fdisk",
    "parted", "chmod", "chown", "chgrp", "crontab", "at", "poweroff", "reboot", "shutdown", "halt",
    "init", "telinit",
];

const SHELL_INTERPRETERS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh", "ash", "fish"];

fn is_red_command_segment(seg: &str, is_piped_target: bool) -> bool {
    let mut tokens = seg.split_whitespace().peekable();
    // Skip leading env assignments (`FOO=bar`) and benign prefix wrappers (`env`, `command`, `nohup`)
    while let Some(&tok) = tokens.peek() {
        let stripped = tok.trim_matches(|c| c == '\'' || c == '"');
        let base = stripped.rsplit('/').next().unwrap_or(stripped);
        if (stripped.contains('=') && !stripped.starts_with('='))
            || matches!(base, "env" | "command" | "nohup")
        {
            tokens.next();
            continue;
        }
        break;
    }

    let Some(cmd_tok) = tokens.next() else {
        return false;
    };
    let cmd_clean = cmd_tok.trim_matches(|c| c == '\'' || c == '"');
    let cmd_base = cmd_clean
        .rsplit('/')
        .next()
        .unwrap_or(cmd_clean)
        .to_ascii_lowercase();

    if cmd_base.starts_with("mkfs") || RED_HOOK_COMMANDS.contains(&cmd_base.as_str()) {
        return true;
    }

    let rest: Vec<&str> = tokens.collect();
    if SHELL_INTERPRETERS.contains(&cmd_base.as_str())
        && (is_piped_target
            || rest.iter().any(|&t| {
                let unq = t.trim_matches(|c| c == '\'' || c == '"');
                unq == "-c" || (unq.starts_with('-') && !unq.starts_with("--") && unq.contains('c'))
            }))
    {
        return true;
    }

    if cmd_base == "systemctl" && !rest.contains(&"--user") {
        return true;
    }

    false
}

/// Classifies a `reload_cmd` string into `Green`, `Yellow`, or `Red`.
#[must_use]
pub fn classify_reload_cmd(cmd: &str) -> HookTrustLevel {
    let trimmed = cmd.trim();
    if trimmed.is_empty() {
        return HookTrustLevel::Green;
    }

    if trimmed.chars().any(|c| c.is_control())
        || trimmed.contains("$(")
        || trimmed.contains('`')
        || trimmed.contains('>')
    {
        return HookTrustLevel::Red;
    }

    // Split on shell command separators (`;`, `&&`, `||`, `|`) to inspect every invoked command.
    let mut start = 0usize;
    let mut piped_next = false;
    let bytes = trimmed.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        let sep_len = if bytes[i] == b';' {
            Some((1usize, false))
        } else if i + 1 < bytes.len()
            && ((bytes[i] == b'&' && bytes[i + 1] == b'&')
                || (bytes[i] == b'|' && bytes[i + 1] == b'|'))
        {
            Some((2usize, false))
        } else if bytes[i] == b'|' {
            Some((1usize, true))
        } else {
            None
        };

        if let Some((len, next_is_pipe)) = sep_len {
            if is_red_command_segment(&trimmed[start..i], piped_next) {
                return HookTrustLevel::Red;
            }
            piped_next = next_is_pipe;
            i += len;
            start = i;
        } else {
            i += 1;
        }
    }
    if is_red_command_segment(&trimmed[start..], piped_next) {
        return HookTrustLevel::Red;
    }

    // Green allowlist requires a single simple command without shell metacharacters.
    let has_shell_meta = trimmed.contains(';')
        || trimmed.contains('&')
        || trimmed.contains('|')
        || trimmed.contains('<')
        || trimmed.contains('$')
        || trimmed.contains('(')
        || trimmed.contains(')')
        || trimmed.contains('\\');
    if !has_shell_meta {
        let tokens: Vec<&str> = trimmed.split_whitespace().collect();
        let is_green = match tokens.as_slice() {
            ["pkill", sig, target, ..]
                if matches!(
                    *sig,
                    "-USR1" | "-USR2" | "-HUP" | "-SIGUSR1" | "-SIGUSR2" | "-SIGHUP"
                ) && !target.is_empty() =>
            {
                true
            }
            ["killall", sig, target, ..]
                if matches!(
                    *sig,
                    "-USR1" | "-USR2" | "-HUP" | "-SIGUSR1" | "-SIGUSR2" | "-SIGHUP"
                ) && !target.is_empty() =>
            {
                true
            }
            [
                "hyprctl" | "swaymsg" | "makoctl" | "dunstctl" | "i3-msg",
                "reload",
            ] => true,
            ["kitten", "@", ..] => tokens.len() >= 3,
            _ => false,
        };
        if is_green {
            return HookTrustLevel::Green;
        }
    }

    HookTrustLevel::Yellow
}
