//! Wallpaper provider trait, registry, and concrete providers.

use std::collections::HashMap;
#[cfg(any(feature = "wayland", feature = "de"))]
use std::ffi::OsStr;
#[cfg(any(feature = "wayland", feature = "de"))]
use std::path::Path;
use std::path::PathBuf;
#[cfg(any(feature = "wayland", feature = "de"))]
use std::process::Command;
#[cfg(any(feature = "wayland", feature = "de"))]
use std::time::Duration;

use crate::error::Result;
#[cfg(feature = "x11")]
use crate::error::TermonetError;
#[cfg(any(feature = "wayland", feature = "de"))]
use crate::process::run_command_with_timeout;
use crate::wallpaper::monitor::MonitorWallpapers;
#[cfg(any(feature = "de", feature = "x11"))]
use crate::wallpaper::path::clean_wallpaper_path;

#[cfg(any(feature = "wayland", feature = "de"))]
const PROVIDER_CMD_TIMEOUT: Duration = Duration::from_millis(1500);

/// Diagnostic inspection details for an individual wallpaper provider.
#[derive(Debug, Clone)]
pub struct ProviderDiagnostic {
    pub provider_id: &'static str,
    pub display_name: &'static str,
    pub available: bool,
    pub raw_output: Option<String>,
    pub resolved_monitors: Option<HashMap<String, PathBuf>>,
    pub error: Option<String>,
}

/// Common trait implemented by all wallpaper manager integrations.
pub trait WallpaperProvider: Send + Sync {
    /// Unique provider identifier (e.g. "awww", "hyprpaper", "kde").
    fn id(&self) -> &'static str;

    /// Human-readable display name.
    fn display_name(&self) -> &'static str;

    /// Fast non-blocking check whether this provider's service/daemon is running or configured.
    fn is_available(&self) -> bool;

    /// Queries the provider and returns active monitors with validated wallpaper paths.
    fn query(&self) -> Result<MonitorWallpapers>;

    /// Executes deep diagnostic query for `--debug-wallpaper` reporting.
    fn query_diagnostic(&self) -> ProviderDiagnostic;
}

/// Provider for `awww` and `swww` daemons.
#[cfg(feature = "wayland")]
#[derive(Debug, Default, Clone, Copy)]
pub struct AwwwProvider;

#[cfg(feature = "wayland")]
impl WallpaperProvider for AwwwProvider {
    fn id(&self) -> &'static str {
        "awww"
    }

    fn display_name(&self) -> &'static str {
        "awww / swww"
    }

    fn is_available(&self) -> bool {
        // Check if awww or swww binaries exist
        which("awww") || which("swww")
    }

    fn query(&self) -> Result<MonitorWallpapers> {
        crate::wallpaper::wayland::query_awww_or_swww()
    }

    fn query_diagnostic(&self) -> ProviderDiagnostic {
        let mut raw = None;
        let mut error = None;
        let mut resolved = None;

        let mut awww_cmd = Command::new("awww");
        awww_cmd.args(["query", "--all"]);
        let mut swww_cmd = Command::new("swww");
        swww_cmd.arg("query");

        if let Ok(out) = run_command_with_timeout(&mut awww_cmd, PROVIDER_CMD_TIMEOUT) {
            let stdout = String::from_utf8_lossy(&out.stdout).to_string();
            raw = Some(format!("Command 'awww query --all':\n{}", stdout.trim()));
            if out.status.success() {
                let parsed = crate::wallpaper::wayland::parse_awww_or_swww_output(&stdout);
                if !parsed.is_empty() {
                    resolved = Some(parsed);
                }
            } else {
                error = Some(String::from_utf8_lossy(&out.stderr).to_string());
            }
        } else if let Ok(out) = run_command_with_timeout(&mut swww_cmd, PROVIDER_CMD_TIMEOUT) {
            let stdout = String::from_utf8_lossy(&out.stdout).to_string();
            raw = Some(format!("Command 'swww query':\n{}", stdout.trim()));
            if out.status.success() {
                let parsed = crate::wallpaper::wayland::parse_awww_or_swww_output(&stdout);
                if !parsed.is_empty() {
                    resolved = Some(parsed);
                }
            } else {
                error = Some(String::from_utf8_lossy(&out.stderr).to_string());
            }
        } else {
            error = Some("Neither awww nor swww binary could be executed".into());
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

/// Provider for `hyprpaper`.
#[cfg(feature = "wayland")]
#[derive(Debug, Default, Clone, Copy)]
pub struct HyprpaperProvider;

#[cfg(feature = "wayland")]
impl WallpaperProvider for HyprpaperProvider {
    fn id(&self) -> &'static str {
        "hyprpaper"
    }

    fn display_name(&self) -> &'static str {
        "hyprpaper"
    }

    fn is_available(&self) -> bool {
        which("hyprctl")
            || which("hyprpaper")
            || std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some()
    }

    fn query(&self) -> Result<MonitorWallpapers> {
        crate::wallpaper::wayland::query_hyprpaper()
    }

    fn query_diagnostic(&self) -> ProviderDiagnostic {
        let mut raw = None;
        let mut error = None;
        let mut resolved = None;

        let mut hypr_cmd = Command::new("hyprctl");
        hypr_cmd.args(["hyprpaper", "listactive"]);
        if let Ok(out) = run_command_with_timeout(&mut hypr_cmd, PROVIDER_CMD_TIMEOUT) {
            let stdout = String::from_utf8_lossy(&out.stdout).to_string();
            raw = Some(format!(
                "Command 'hyprctl hyprpaper listactive':\n{}",
                stdout.trim()
            ));
            if out.status.success() {
                let parsed = crate::wallpaper::wayland::parse_hyprpaper_active_output(&stdout);
                if !parsed.is_empty() {
                    resolved = Some(parsed);
                }
            } else {
                error = Some(String::from_utf8_lossy(&out.stderr).to_string());
            }
        }

        if resolved.is_none() {
            let mut candidates = Vec::new();
            if let Some(config_dir) = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from) {
                candidates.push(config_dir.join("hypr/hyprpaper.conf"));
            }
            if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
                candidates.push(home.join(".config/hypr/hyprpaper.conf"));
            }
            for conf in candidates {
                if conf.is_file()
                    && let Ok(content) = std::fs::read_to_string(&conf)
                {
                    let parsed = crate::wallpaper::wayland::parse_hyprpaper_conf(&content);
                    if !parsed.is_empty() {
                        resolved = Some(parsed);
                        raw = Some(format!(
                            "File {} ({} lines)",
                            conf.display(),
                            content.lines().count()
                        ));
                        break;
                    }
                }
            }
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

/// Provider for `wpaperd`.
#[cfg(feature = "wayland")]
#[derive(Debug, Default, Clone, Copy)]
pub struct WpaperdProvider;

#[cfg(feature = "wayland")]
impl WallpaperProvider for WpaperdProvider {
    fn id(&self) -> &'static str {
        "wpaperd"
    }

    fn display_name(&self) -> &'static str {
        "wpaperd"
    }

    fn is_available(&self) -> bool {
        which("wpaperctl") || which("wpaperd")
    }

    fn query(&self) -> Result<MonitorWallpapers> {
        crate::wallpaper::wayland::query_wpaperd()
    }

    fn query_diagnostic(&self) -> ProviderDiagnostic {
        let mut raw = None;
        let mut error = None;
        let mut resolved = None;

        let mut wpaper_cmd = Command::new("wpaperctl");
        wpaper_cmd.arg("all-wallpapers");
        if let Ok(out) = run_command_with_timeout(&mut wpaper_cmd, PROVIDER_CMD_TIMEOUT) {
            let stdout = String::from_utf8_lossy(&out.stdout).to_string();
            raw = Some(format!(
                "Command 'wpaperctl all-wallpapers':\n{}",
                stdout.trim()
            ));
            if out.status.success() {
                let parsed = crate::wallpaper::wayland::parse_wpaperctl_output(&stdout);
                if !parsed.is_empty() {
                    resolved = Some(parsed);
                }
            } else {
                error = Some(String::from_utf8_lossy(&out.stderr).to_string());
            }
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

/// Provider for `swaybg`.
#[cfg(feature = "wayland")]
#[derive(Debug, Default, Clone, Copy)]
pub struct SwaybgProvider;

#[cfg(feature = "wayland")]
impl WallpaperProvider for SwaybgProvider {
    fn id(&self) -> &'static str {
        "swaybg"
    }

    fn display_name(&self) -> &'static str {
        "swaybg"
    }

    fn is_available(&self) -> bool {
        which("swaybg") || crate::wallpaper::wayland::query_swaybg().is_ok()
    }

    fn query(&self) -> Result<MonitorWallpapers> {
        crate::wallpaper::wayland::query_swaybg()
    }

    fn query_diagnostic(&self) -> ProviderDiagnostic {
        let mut raw = None;
        let mut resolved = None;
        let mut error = None;

        match crate::wallpaper::wayland::query_swaybg() {
            Ok(monitors) => {
                raw = Some(format!(
                    "Scanned /proc: detected {} active monitor target(s)",
                    monitors.outputs.len()
                ));
                resolved = Some(monitors.outputs);
            }
            Err(e) => {
                error = Some(e.to_string());
            }
        }

        let available = which("swaybg") || resolved.is_some();
        ProviderDiagnostic {
            provider_id: self.id(),
            display_name: self.display_name(),
            available,
            raw_output: raw,
            resolved_monitors: resolved,
            error,
        }
    }
}

/// Provider for GNOME Desktop.
#[cfg(feature = "de")]
#[derive(Debug, Default, Clone, Copy)]
pub struct GnomeProvider;

#[cfg(feature = "de")]
impl WallpaperProvider for GnomeProvider {
    fn id(&self) -> &'static str {
        "gnome"
    }

    fn display_name(&self) -> &'static str {
        "GNOME Desktop"
    }

    fn is_available(&self) -> bool {
        std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .to_uppercase()
            .contains("GNOME")
            || which("gsettings")
    }

    fn query(&self) -> Result<MonitorWallpapers> {
        crate::wallpaper::de::query_gnome()
    }

    fn query_diagnostic(&self) -> ProviderDiagnostic {
        let mut raw = Vec::new();
        let mut resolved = None;
        let mut error = None;

        let run_gsettings = |args: [&str; 3]| -> Option<String> {
            let mut cmd = Command::new("gsettings");
            cmd.args(args);
            let out = run_command_with_timeout(&mut cmd, PROVIDER_CMD_TIMEOUT).ok()?;
            if out.status.success() {
                Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
            } else {
                None
            }
        };

        let pic_opts = run_gsettings(["get", "org.gnome.desktop.background", "picture-options"]);
        if let Some(ref v) = pic_opts {
            raw.push(format!("picture-options: {v}"));
        }

        let color_scheme = run_gsettings(["get", "org.gnome.desktop.interface", "color-scheme"]);
        if let Some(ref v) = color_scheme {
            raw.push(format!("color-scheme: {v}"));
        }

        let uri_dark = run_gsettings(["get", "org.gnome.desktop.background", "picture-uri-dark"]);
        if let Some(ref v) = uri_dark {
            raw.push(format!("picture-uri-dark: {v}"));
        }

        let uri_light = run_gsettings(["get", "org.gnome.desktop.background", "picture-uri"]);
        if let Some(ref v) = uri_light {
            raw.push(format!("picture-uri: {v}"));
        }

        let disabled = pic_opts
            .as_deref()
            .is_some_and(|v| v.trim_matches(|c| c == '\'' || c == '"') == "none");
        if disabled {
            error =
                Some("GNOME wallpaper rendering is disabled (picture-options is 'none')".into());
        } else {
            let is_dark = color_scheme
                .as_deref()
                .is_some_and(|v| v.contains("prefer-dark"));
            let candidates = if is_dark {
                [uri_dark.as_deref(), uri_light.as_deref()]
            } else {
                [uri_light.as_deref(), uri_dark.as_deref()]
            };

            let is_supported = |p: &Path| {
                p.extension().and_then(|e| e.to_str()).is_some_and(|ext| {
                    matches!(
                        ext.to_ascii_lowercase().as_str(),
                        "png" | "jpg" | "jpeg" | "webp" | "gif"
                    )
                })
            };

            for raw_uri in candidates.into_iter().flatten() {
                if let Some(path) = clean_wallpaper_path(raw_uri)
                    && is_supported(&path)
                {
                    let mut map = HashMap::new();
                    map.insert("default".to_string(), path);
                    resolved = Some(map);
                    break;
                }
            }

            if resolved.is_none() {
                error = Some(
                    "No active GNOME wallpaper found via gsettings or wallpaper file does not exist"
                        .into(),
                );
            }
        }

        ProviderDiagnostic {
            provider_id: self.id(),
            display_name: self.display_name(),
            available: self.is_available(),
            raw_output: if raw.is_empty() {
                None
            } else {
                Some(raw.join("\n"))
            },
            resolved_monitors: resolved,
            error,
        }
    }
}

/// Provider for KDE Plasma Desktop.
#[cfg(feature = "de")]
#[derive(Debug, Default, Clone, Copy)]
pub struct KdeProvider;

#[cfg(feature = "de")]
impl WallpaperProvider for KdeProvider {
    fn id(&self) -> &'static str {
        "kde"
    }

    fn display_name(&self) -> &'static str {
        "KDE Plasma"
    }

    fn is_available(&self) -> bool {
        if let Some(config_dir) = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
            && config_dir
                .join("plasma-org.kde.plasma.desktop-appletsrc")
                .exists()
        {
            return true;
        }
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let path = home.map(|h| h.join(".config/plasma-org.kde.plasma.desktop-appletsrc"));
        path.is_some_and(|p| p.exists())
    }

    fn query(&self) -> Result<MonitorWallpapers> {
        crate::wallpaper::de::query_kde()
    }

    fn query_diagnostic(&self) -> ProviderDiagnostic {
        let mut raw = None;
        let mut resolved = None;
        let mut error = None;

        match crate::wallpaper::de::query_kde() {
            Ok(monitors) => {
                raw = Some(
                    "Parsed ~/.config/plasma-org.kde.plasma.desktop-appletsrc containments".into(),
                );
                resolved = Some(monitors.outputs);
            }
            Err(e) => {
                error = Some(e.to_string());
            }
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

/// Tokenizes a shell command line respecting single quotes, double quotes, and backslash escapes.
#[cfg(feature = "x11")]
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
#[cfg(feature = "x11")]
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
#[cfg(feature = "x11")]
#[derive(Debug, Default, Clone, Copy)]
pub struct FehProvider;

#[cfg(feature = "x11")]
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

#[cfg(feature = "x11")]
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
#[cfg(feature = "x11")]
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
#[cfg(feature = "x11")]
#[derive(Debug, Default, Clone, Copy)]
pub struct NitrogenProvider;

#[cfg(feature = "x11")]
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

/// Checks whether an executable `binary` exists inside a `PATH`-formatted `OsStr`.
#[cfg(any(feature = "wayland", feature = "de"))]
pub(crate) fn which_in_paths(binary: &str, path_var: &OsStr) -> bool {
    for dir in std::env::split_paths(path_var) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        let bin_path = dir.join(binary);
        if let Ok(meta) = std::fs::metadata(&bin_path)
            && meta.is_file()
        {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if meta.permissions().mode() & 0o111 != 0 {
                    return true;
                }
            }
            #[cfg(not(unix))]
            {
                return true;
            }
        }
    }
    false
}

/// Helper function to check if an executable binary exists in system PATH.
#[cfg(any(feature = "wayland", feature = "de"))]
pub(crate) fn which(binary: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|path_var| which_in_paths(binary, &path_var))
}

/// Instantiates and returns a vector of all compiled wallpaper providers.
#[must_use]
pub fn all_providers() -> Vec<Box<dyn WallpaperProvider>> {
    #[allow(unused_mut)]
    let mut providers: Vec<Box<dyn WallpaperProvider>> = Vec::new();
    #[cfg(feature = "wayland")]
    {
        providers.push(Box::new(AwwwProvider));
        providers.push(Box::new(HyprpaperProvider));
        providers.push(Box::new(WpaperdProvider));
        providers.push(Box::new(SwaybgProvider));
    }
    #[cfg(feature = "de")]
    {
        providers.push(Box::new(GnomeProvider));
        providers.push(Box::new(KdeProvider));
    }
    #[cfg(feature = "x11")]
    {
        providers.push(Box::new(FehProvider));
        providers.push(Box::new(NitrogenProvider));
    }
    providers
}

/// Runs all provider diagnostics and returns a formatted terminal report.
#[must_use]
pub fn run_all_diagnostics() -> String {
    let mut out = String::new();
    out.push_str(
        "==============================================================================\n",
    );
    out.push_str("                        Termonet Wallpaper Diagnostics\n");
    out.push_str(
        "==============================================================================\n\n",
    );

    let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "Unknown / Unset".into());
    let session_type = std::env::var("XDG_SESSION_TYPE").unwrap_or_else(|_| "Unknown".into());
    out.push_str(&format!("Desktop Environment: {}\n", desktop));
    out.push_str(&format!("Session Type:        {}\n", session_type));

    if let Some(sig) = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE") {
        out.push_str(&format!("Hyprland Signature:  {}\n", sig.to_string_lossy()));
    }
    if let Some(sock) = std::env::var_os("SWAYSOCK") {
        out.push_str(&format!(
            "Sway Socket:         {}\n",
            sock.to_string_lossy()
        ));
    }
    out.push_str(
        "\n------------------------------------------------------------------------------\n",
    );

    let providers = all_providers();
    if providers.is_empty() {
        out.push_str("No wallpaper backend providers are compiled in this build.\n");
        out.push_str("Enable one or more of: wayland, x11, de.\n\n");
    }

    for provider in providers {
        let diag = provider.query_diagnostic();
        let status = if diag.resolved_monitors.is_some() {
            "✔ ACTIVE & DETECTED"
        } else if diag.available {
            "⚡ AVAILABLE (Daemon/binary present, no active wallpaper)"
        } else {
            "✘ NOT FOUND / INACTIVE"
        };

        out.push_str(&format!("[{}]  {}\n", diag.display_name, status));

        if let Some(ref raw) = diag.raw_output {
            out.push_str("  Output / State:\n");
            for line in raw.lines() {
                out.push_str(&format!("    {}\n", line));
            }
        }

        if let Some(ref monitors) = diag.resolved_monitors {
            out.push_str("  Active Monitors:\n");
            for (mon, path) in monitors {
                out.push_str(&format!("    • {} => {}\n", mon, path.display()));
            }
        }

        if let Some(ref err) = diag.error {
            out.push_str(&format!("  Error: {}\n", err.trim()));
        }

        out.push('\n');
    }

    out.push_str(
        "==============================================================================\n",
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_providers_matches_compiled_features() {
        let providers = all_providers();
        let expected_count = if cfg!(feature = "wayland") { 4 } else { 0 }
            + if cfg!(feature = "de") { 2 } else { 0 }
            + if cfg!(feature = "x11") { 2 } else { 0 };
        assert_eq!(providers.len(), expected_count);

        let mut ids = std::collections::HashSet::new();
        for p in &providers {
            assert!(ids.insert(p.id()), "Duplicate provider id: {}", p.id());
        }

        let report = run_all_diagnostics();
        assert!(report.contains("Termonet Wallpaper Diagnostics"));
    }

    #[test]
    fn test_all_providers_have_unique_ids() {
        let providers = all_providers();
        let expected_count = if cfg!(feature = "wayland") { 4 } else { 0 }
            + if cfg!(feature = "de") { 2 } else { 0 }
            + if cfg!(feature = "x11") { 2 } else { 0 };
        assert_eq!(providers.len(), expected_count);
        let mut ids = std::collections::HashSet::new();
        for p in &providers {
            assert!(ids.insert(p.id()), "Duplicate provider id: {}", p.id());
        }
    }

    #[test]
    fn test_run_all_diagnostics_produces_report() {
        let report = run_all_diagnostics();
        assert!(report.contains("Termonet Wallpaper Diagnostics"));
        #[cfg(feature = "wayland")]
        {
            assert!(report.contains("awww / swww"));
            assert!(report.contains("hyprpaper"));
            assert!(report.contains("swaybg"));
        }
        #[cfg(all(not(feature = "wayland"), not(feature = "de"), not(feature = "x11")))]
        {
            assert!(report.contains("No wallpaper backend providers are compiled"));
        }
    }

    #[cfg(feature = "x11")]
    #[test]
    fn test_parse_fehbg_with_shebang_quotes_and_spaces() {
        let temp_dir =
            std::env::temp_dir().join(format!("termonet_test_fehbg_{}", std::process::id()));
        let wall_dir = temp_dir.join("My Pictures");
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(&wall_dir).unwrap();
        let wall_file = wall_dir.join("sunset view.png");
        std::fs::write(&wall_file, b"fake").unwrap();

        let fehbg = format!(
            "#!/bin/sh\nfeh --no-fehbg --bg-fill '{}'\n",
            wall_file.display()
        );
        assert_eq!(parse_fehbg_content(&fehbg), Some(wall_file.clone()));

        let fehbg_double_quoted =
            format!("#!/bin/sh\nfeh --bg-scale \"{}\"\n", wall_file.display());
        assert_eq!(parse_fehbg_content(&fehbg_double_quoted), Some(wall_file));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[cfg(feature = "x11")]
    #[test]
    fn test_parse_nitrogen_cfg() {
        let temp_dir =
            std::env::temp_dir().join(format!("termonet_test_nitrogen_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(&temp_dir).unwrap();
        let wall = temp_dir.join("wall.png");
        std::fs::write(&wall, b"fake").unwrap();

        let cfg = format!(
            "[xin_0]\nfile={}\nmode=4\nbgcolor=#000000\n",
            wall.display()
        );
        let parsed = parse_nitrogen_cfg(&cfg);
        assert_eq!(parsed.get("xin_0"), Some(&wall));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[cfg(unix)]
    #[test]
    fn test_which_requires_executable_bit() {
        use std::os::unix::fs::PermissionsExt;

        let temp_dir =
            std::env::temp_dir().join(format!("termonet_test_which_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&temp_dir);
        std::fs::create_dir_all(&temp_dir).unwrap();

        let bin_path = temp_dir.join("dummy_tool");
        std::fs::write(&bin_path, b"#!/bin/sh\n").unwrap();
        std::fs::set_permissions(&bin_path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(!which_in_paths("dummy_tool", temp_dir.as_os_str()));

        std::fs::set_permissions(&bin_path, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert!(which_in_paths("dummy_tool", temp_dir.as_os_str()));

        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
