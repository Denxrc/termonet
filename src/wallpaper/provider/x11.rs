//! X11 `WallpaperProvider` implementations (`feh`, `nitrogen`).

use std::collections::HashMap;
use std::path::PathBuf;

use crate::error::{Result, TermonetError};
use crate::wallpaper::monitor::MonitorWallpapers;
use crate::wallpaper::path::clean_wallpaper_path;

use super::{ProviderDiagnostic, WallpaperProvider};

/// Tokenizes a shell command line respecting single quotes, double quotes, and backslash escapes.
fn shell_tokenize(line: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut has_token = false;

    for ch in line.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            has_token = true;
            continue;
        }
        if in_single {
            if ch == '\'' {
                in_single = false;
            } else {
                current.push(ch);
            }
            has_token = true;
            continue;
        }
        if in_double {
            match ch {
                '"' => in_double = false,
                '\\' => escaped = true,
                _ => current.push(ch),
            }
            has_token = true;
            continue;
        }
        match ch {
            '\'' => {
                in_single = true;
                has_token = true;
            }
            '"' => {
                in_double = true;
                has_token = true;
            }
            '\\' => {
                escaped = true;
                has_token = true;
            }
            c if c.is_whitespace() => {
                if has_token {
                    tokens.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            c => {
                current.push(c);
                has_token = true;
            }
        }
    }
    if has_token {
        tokens.push(current);
    }
    tokens
}

/// Parses `~/.fehbg` script content and extracts the first existing wallpaper file path.
#[must_use]
pub fn parse_fehbg_content(content: &str) -> Option<PathBuf> {
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let tokens = shell_tokenize(trimmed);
        if tokens.is_empty() {
            continue;
        }
        // Scan from the end because feh places image path arguments after flags
        for tok in tokens.iter().rev() {
            if tok.starts_with('-') || tok == "feh" || tok.ends_with("/feh") {
                continue;
            }
            if let Some(path) = clean_wallpaper_path(tok) {
                return Some(path);
            }
        }
    }
    None
}

/// Provider for feh (X11).
#[derive(Debug, Default, Clone, Copy)]
pub struct FehProvider;

impl WallpaperProvider for FehProvider {
    fn id(&self) -> &'static str {
        "feh"
    }

    fn display_name(&self) -> &'static str {
        "feh (X11)"
    }

    fn is_available(&self) -> bool {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .is_some_and(|h| h.join(".fehbg").exists())
    }

    fn query(&self) -> Result<MonitorWallpapers> {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        if let Some(h) = home {
            let fehbg = h.join(".fehbg");
            if fehbg.exists()
                && let Ok(content) = std::fs::read_to_string(&fehbg)
                && let Some(path) = parse_fehbg_content(&content)
            {
                let mut outputs = HashMap::new();
                outputs.insert("default".to_string(), path);
                return Ok(MonitorWallpapers { outputs });
            }
        }
        Err(TermonetError::WallpaperNotFound(
            "No active feh wallpaper found in ~/.fehbg".into(),
        ))
    }

    fn query_diagnostic(&self) -> ProviderDiagnostic {
        let mut raw = None;
        let mut resolved = None;
        let mut error = None;

        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            let p = home.join(".fehbg");
            if p.exists()
                && let Ok(c) = std::fs::read_to_string(&p)
            {
                raw = Some(format!("Content of ~/.fehbg:\n{}", c.trim()));
            }
        }

        match self.query() {
            Ok(monitors) => resolved = Some(monitors.outputs),
            Err(e) => error = Some(e.to_string()),
        }

        ProviderDiagnostic {
            provider_id: self.id(),
            display_name: self.display_name(),
            available: self.is_available(),
            raw_output: raw,
            resolved_monitors: resolved,
            error,
        }
    }
}

fn nitrogen_config_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from) {
        candidates.push(xdg.join("nitrogen/bg-saved.cfg"));
    }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        candidates.push(home.join(".config/nitrogen/bg-saved.cfg"));
    }
    candidates
}

/// Parses `~/.config/nitrogen/bg-saved.cfg` contents and validates file paths on disk.
#[must_use]
pub fn parse_nitrogen_cfg(content: &str) -> HashMap<String, PathBuf> {
    let mut outputs = HashMap::new();
    let mut current_screen = "default".to_string();

    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            current_screen = trimmed[1..trimmed.len() - 1].to_string();
        } else if let Some((k, v)) = trimmed.split_once('=')
            && k.trim() == "file"
            && let Some(path) = clean_wallpaper_path(v.trim())
        {
            outputs.insert(current_screen.clone(), path);
        }
    }
    outputs
}

/// Provider for nitrogen (X11).
#[derive(Debug, Default, Clone, Copy)]
pub struct NitrogenProvider;

impl WallpaperProvider for NitrogenProvider {
    fn id(&self) -> &'static str {
        "nitrogen"
    }

    fn display_name(&self) -> &'static str {
        "nitrogen (X11)"
    }

    fn is_available(&self) -> bool {
        nitrogen_config_candidates().iter().any(|p| p.exists())
    }

    fn query(&self) -> Result<MonitorWallpapers> {
        for cfg in nitrogen_config_candidates() {
            if cfg.exists()
                && let Ok(content) = std::fs::read_to_string(&cfg)
            {
                let outputs = parse_nitrogen_cfg(&content);
                if !outputs.is_empty() {
                    return Ok(MonitorWallpapers { outputs });
                }
            }
        }
        Err(TermonetError::WallpaperNotFound(
            "No active nitrogen wallpaper found in bg-saved.cfg".into(),
        ))
    }

    fn query_diagnostic(&self) -> ProviderDiagnostic {
        let mut raw = None;
        let mut resolved = None;
        let mut error = None;

        for p in nitrogen_config_candidates() {
            if p.exists()
                && let Ok(c) = std::fs::read_to_string(&p)
            {
                raw = Some(format!("Content of {}:\n{}", p.display(), c.trim()));
                break;
            }
        }

        match self.query() {
            Ok(monitors) => resolved = Some(monitors.outputs),
            Err(e) => error = Some(e.to_string()),
        }

        ProviderDiagnostic {
            provider_id: self.id(),
            display_name: self.display_name(),
            available: self.is_available(),
            raw_output: raw,
            resolved_monitors: resolved,
            error,
        }
    }
}
