//! Target path containment policy, rule ID sanitization, and reload hook trust classifier.

use crate::config::AppPaths;
use crate::error::{Result, TermonetError};
use std::fs;
use std::io::ErrorKind;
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
    ".bash_logout",
    ".profile",
    ".zshrc",
    ".zshenv",
    ".zprofile",
    ".zlogin",
    ".config/fish/config.fish",
    ".config/fish/conf.d",
    ".config/environment.d",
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
    let mut resolved = if path.is_absolute() {
        PathBuf::from("/")
    } else {
        let cwd = std::env::current_dir()?;
        fs::canonicalize(&cwd).unwrap_or(cwd)
    };
    let mut exists_so_far = true;

    for comp in path.components() {
        match comp {
            Component::RootDir => {
                resolved = PathBuf::from("/");
                exists_so_far = true;
            }
            Component::Prefix(p) => resolved.push(p.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                resolved.pop();
                if !exists_so_far {
                    match fs::symlink_metadata(&resolved) {
                        Ok(meta) => {
                            exists_so_far = true;
                            if meta.file_type().is_symlink() {
                                resolved = fs::canonicalize(&resolved).map_err(|e| {
                                    TermonetError::Io(std::io::Error::new(
                                        e.kind(),
                                        crate::i18n::render_tpl(
                                            crate::i18n::current().err.template.safety_resolve_dest,
                                            &[
                                                ("{path}", &path.display().to_string()),
                                                ("{err}", &e.to_string()),
                                            ],
                                        ),
                                    ))
                                })?;
                            }
                        }
                        Err(e) if e.kind() == ErrorKind::NotFound => {}
                        Err(e) => return Err(e.into()),
                    }
                }
            }
            Component::Normal(part) => {
                resolved.push(part);
                if exists_so_far {
                    match fs::symlink_metadata(&resolved) {
                        Ok(meta) => {
                            // Only invoke `fs::canonicalize` when this component is actually a
                            // symlink; non-symlink children of an already-canonical prefix remain
                            // canonical with O(depth) lstat calls instead of O(depth^2) realpath walks.
                            if meta.file_type().is_symlink() {
                                resolved = fs::canonicalize(&resolved).map_err(|e| {
                                    TermonetError::Io(std::io::Error::new(
                                        e.kind(),
                                        crate::i18n::render_tpl(
                                            crate::i18n::current().err.template.safety_resolve_dest,
                                            &[
                                                ("{path}", &path.display().to_string()),
                                                ("{err}", &e.to_string()),
                                            ],
                                        ),
                                    ))
                                })?;
                            }
                        }
                        Err(e) if e.kind() == ErrorKind::NotFound => {
                            exists_so_far = false;
                        }
                        Err(e) => return Err(e.into()),
                    }
                }
            }
        }
    }

    Ok(resolved)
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

/// Pre-resolved canonical home and templates directory context for validating multiple paths
/// in a single apply batch without repeatedly canonicalizing `$HOME` or `templates_dir`.
#[derive(Debug, Clone)]
pub struct PathSafetyContext {
    canon_home: PathBuf,
    canon_templates_dir: Option<PathBuf>,
}

impl PathSafetyContext {
    /// Resolves and canonicalizes the current user's home directory once.
    pub fn resolve_current() -> Result<Self> {
        Self::resolve_with_templates_dir(None)
    }

    /// Resolves and canonicalizes `$HOME` and, if present, `templates_dir` once per batch.
    pub fn resolve_with_templates_dir(templates_dir: Option<&Path>) -> Result<Self> {
        let home = AppPaths::home_dir().ok_or_else(|| {
            TermonetError::Config(
                crate::i18n::current()
                    .err
                    .template
                    .safety_no_home_dir
                    .to_string(),
            )
        })?;
        let canon_home = fs::canonicalize(&home).unwrap_or(home);
        let canon_templates_dir = templates_dir.and_then(|d| fs::canonicalize(d).ok());
        Ok(Self {
            canon_home,
            canon_templates_dir,
        })
    }

    /// Returns the pre-canonicalized templates directory if available.
    #[must_use]
    pub fn canon_templates_dir(&self) -> Option<&Path> {
        self.canon_templates_dir.as_deref()
    }

    /// Validates that `path` resolves inside `canon_home` and does not match any forbidden subpath.
    pub fn check_target_path(&self, path: &Path) -> Result<()> {
        let resolved = resolve_canonical_destination(path)?;

        if let Ok(rel) = resolved.strip_prefix(&self.canon_home) {
            if rel.as_os_str().is_empty() {
                return Err(TermonetError::Config(crate::i18n::render_tpl(
                    crate::i18n::current().err.template.safety_refuse_home_dir,
                    &[("{path}", &path.display().to_string())],
                )));
            }
            for forbidden in FORBIDDEN_HOME_SUBPATHS {
                let forbidden_path = Path::new(forbidden);
                if rel == forbidden_path || rel.starts_with(forbidden_path) {
                    return Err(TermonetError::Config(crate::i18n::render_tpl(
                        crate::i18n::current().err.template.safety_refuse_protected,
                        &[
                            ("{path}", &path.display().to_string()),
                            ("{forbidden}", forbidden),
                        ],
                    )));
                }
            }
            return Ok(());
        }

        #[cfg(test)]
        if is_isolated_test_temp_path(&resolved) {
            return Ok(());
        }

        Err(TermonetError::Config(crate::i18n::render_tpl(
            crate::i18n::current()
                .err
                .template
                .safety_refuse_outside_home,
            &[
                ("{path}", &path.display().to_string()),
                ("{resolved}", &resolved.display().to_string()),
            ],
        )))
    }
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
    "init", "telinit", "tee", "xargs", "find", "busybox",
];

const SHELL_INTERPRETERS: &[&str] = &["sh", "bash", "zsh", "dash", "ksh", "ash", "fish"];

fn dequote_cmd_token(tok: &str) -> String {
    let mut out = String::with_capacity(tok.len());
    for ch in tok.chars() {
        if !matches!(ch, '\'' | '"' | '\\') {
            out.push(ch);
        }
    }
    out
}

fn is_red_command_segment(seg: &str, is_piped_target: bool) -> bool {
    let mut tokens = seg.split_whitespace().peekable();
    // Skip leading negation (`!`), env assignments (`FOO=bar`), and benign prefix wrappers
    // (`env`, `command`, `nohup`, `nice`, `setsid`, `stdbuf`, `ionice`, `timeout`, `chrt`).
    while let Some(&tok) = tokens.peek() {
        let dequoted = dequote_cmd_token(tok);
        if dequoted == "!" {
            tokens.next();
            continue;
        }
        let base = dequoted.rsplit('/').next().unwrap_or(&dequoted);
        if !dequoted.starts_with('=') && dequoted.contains('=') {
            tokens.next();
            continue;
        }
        if base == "env" {
            tokens.next();
            while let Some(&flag_tok) = tokens.peek() {
                let flag = dequote_cmd_token(flag_tok);
                if flag == "-S"
                    || flag == "--split-string"
                    || flag.starts_with("--split-string=")
                    || (flag.starts_with('-') && !flag.starts_with("--") && flag.contains('S'))
                {
                    return true;
                }
                if matches!(flag.as_str(), "-u" | "-C" | "--unset" | "--chdir") {
                    tokens.next();
                    tokens.next();
                    continue;
                }
                if matches!(
                    flag.as_str(),
                    "-i" | "-0" | "--ignore-environment" | "--null" | "--"
                ) || flag.starts_with("--unset=")
                    || flag.starts_with("--chdir=")
                    || (flag.starts_with("-u") && flag.len() > 2)
                    || (flag.starts_with("-C") && flag.len() > 2)
                {
                    tokens.next();
                    if flag == "--" {
                        break;
                    }
                    continue;
                }
                break;
            }
            continue;
        }
        if base == "command" {
            tokens.next();
            while let Some(&flag_tok) = tokens.peek() {
                let flag = dequote_cmd_token(flag_tok);
                if matches!(flag.as_str(), "-p" | "-v" | "-V" | "--") {
                    tokens.next();
                    if flag == "--" {
                        break;
                    }
                    continue;
                }
                break;
            }
            continue;
        }
        if base == "nohup" {
            tokens.next();
            if let Some(&flag_tok) = tokens.peek()
                && dequote_cmd_token(flag_tok) == "--"
            {
                tokens.next();
            }
            continue;
        }
        if base == "nice" {
            tokens.next();
            while let Some(&flag_tok) = tokens.peek() {
                let flag = dequote_cmd_token(flag_tok);
                if flag == "--" {
                    tokens.next();
                    break;
                }
                if matches!(flag.as_str(), "-n" | "--adjustment") {
                    tokens.next();
                    tokens.next();
                    continue;
                }
                if flag.starts_with('-') {
                    tokens.next();
                    continue;
                }
                break;
            }
            continue;
        }
        if base == "setsid" {
            tokens.next();
            while let Some(&flag_tok) = tokens.peek() {
                let flag = dequote_cmd_token(flag_tok);
                if flag == "--" {
                    tokens.next();
                    break;
                }
                if flag.starts_with('-') {
                    tokens.next();
                    continue;
                }
                break;
            }
            continue;
        }
        if base == "stdbuf" {
            tokens.next();
            while let Some(&flag_tok) = tokens.peek() {
                let flag = dequote_cmd_token(flag_tok);
                if flag == "--" {
                    tokens.next();
                    break;
                }
                if matches!(
                    flag.as_str(),
                    "-i" | "-o" | "-e" | "--input" | "--output" | "--error"
                ) {
                    tokens.next();
                    tokens.next();
                    continue;
                }
                if flag.starts_with('-') {
                    tokens.next();
                    continue;
                }
                break;
            }
            continue;
        }
        if base == "ionice" {
            tokens.next();
            while let Some(&flag_tok) = tokens.peek() {
                let flag = dequote_cmd_token(flag_tok);
                if flag == "--" {
                    tokens.next();
                    break;
                }
                if matches!(
                    flag.as_str(),
                    "-c" | "--class"
                        | "-n"
                        | "--classdata"
                        | "-p"
                        | "--pid"
                        | "-P"
                        | "--pgid"
                        | "-u"
                        | "--uid"
                ) {
                    tokens.next();
                    tokens.next();
                    continue;
                }
                if flag.starts_with('-') {
                    tokens.next();
                    continue;
                }
                break;
            }
            continue;
        }
        if base == "timeout" {
            tokens.next();
            while let Some(&flag_tok) = tokens.peek() {
                let flag = dequote_cmd_token(flag_tok);
                if flag == "--" {
                    tokens.next();
                    break;
                }
                if matches!(flag.as_str(), "-k" | "--kill-after" | "-s" | "--signal") {
                    tokens.next();
                    tokens.next();
                    continue;
                }
                if flag.starts_with('-') {
                    tokens.next();
                    continue;
                }
                break;
            }
            // Skip mandatory DURATION positional argument.
            tokens.next();
            continue;
        }
        if base == "chrt" {
            tokens.next();
            while let Some(&flag_tok) = tokens.peek() {
                let flag = dequote_cmd_token(flag_tok);
                if flag == "--" {
                    tokens.next();
                    break;
                }
                if matches!(
                    flag.as_str(),
                    "-T" | "--sched-runtime" | "-P" | "--sched-period" | "-D" | "--sched-deadline"
                ) {
                    tokens.next();
                    tokens.next();
                    continue;
                }
                if flag.starts_with('-') {
                    tokens.next();
                    continue;
                }
                break;
            }
            // Skip mandatory priority (or pid with -p) positional argument so trailing commands are inspected.
            tokens.next();
            continue;
        }
        break;
    }

    let Some(cmd_tok) = tokens.next() else {
        return false;
    };
    let normalized = dequote_cmd_token(cmd_tok);
    if normalized.contains('$') {
        return true;
    }
    let cmd_base = normalized.rsplit('/').next().unwrap_or(&normalized);

    if cmd_base
        .as_bytes()
        .get(..4)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"mkfs"))
        || RED_HOOK_COMMANDS
            .iter()
            .any(|&red| red.eq_ignore_ascii_case(cmd_base))
    {
        return true;
    }

    if SHELL_INTERPRETERS
        .iter()
        .any(|&sh| sh.eq_ignore_ascii_case(cmd_base))
        && (is_piped_target
            || tokens.any(|t| {
                let unq = dequote_cmd_token(t);
                unq == "-c" || (unq.starts_with('-') && !unq.starts_with("--") && unq.contains('c'))
            }))
    {
        return true;
    }

    if cmd_base.eq_ignore_ascii_case("systemctl")
        && !tokens.any(|t| dequote_cmd_token(t) == "--user")
    {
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

    // Single pass to reject control chars / command substitution / redirections
    // and track whether shell metacharacters are present for the Green allowlist check.
    let mut has_shell_meta = false;
    let mut prev_was_dollar = false;
    for ch in trimmed.chars() {
        if ch.is_control() || ch == '`' || ch == '>' || ch == '<' || (prev_was_dollar && ch == '(')
        {
            return HookTrustLevel::Red;
        }
        prev_was_dollar = ch == '$';
        if matches!(
            ch,
            ';' | '&' | '|' | '<' | '$' | '(' | ')' | '{' | '}' | '\\'
        ) {
            has_shell_meta = true;
        }
    }

    // Split on shell command separators (`;`, `&&`, `||`, `|`, `(`, `)`, `{`, `}`) to inspect every invoked command.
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
        } else if matches!(bytes[i], b'&' | b'(' | b')' | b'{' | b'}') {
            Some((1usize, false))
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
    if !has_shell_meta {
        let mut tokens = trimmed.split_whitespace();
        let t0 = tokens.next();
        let t1 = tokens.next();
        let t2 = tokens.next();
        let t3 = tokens.next();
        let is_green = match (t0, t1, t2, t3) {
            (Some("pkill" | "killall"), Some(sig), Some(target), None)
                if matches!(
                    sig,
                    "-USR1" | "-USR2" | "-HUP" | "-SIGUSR1" | "-SIGUSR2" | "-SIGHUP"
                ) && !target.is_empty()
                    && !target.starts_with('-') =>
            {
                true
            }
            (
                Some("hyprctl" | "swaymsg" | "makoctl" | "dunstctl" | "i3-msg"),
                Some("reload"),
                None,
                None,
            ) => true,
            (Some("kitten"), Some("@"), Some("set-colors" | "load-config"), _) => true,
            _ => false,
        };
        if is_green {
            return HookTrustLevel::Green;
        }
    }

    HookTrustLevel::Yellow
}
