//! Wallpaper provider trait, registry, and concrete providers.

use std::collections::HashMap;
#[cfg(any(feature = "wayland", feature = "de"))]
use std::ffi::OsStr;
use std::path::PathBuf;

use crate::error::Result;
use crate::wallpaper::monitor::MonitorWallpapers;

#[cfg(feature = "de")]
mod de;
#[cfg(feature = "wayland")]
mod wayland;
#[cfg(feature = "x11")]
mod x11;

#[cfg(feature = "de")]
pub use de::{GnomeProvider, KdeProvider};
#[cfg(feature = "wayland")]
pub use wayland::{
    AwwwProvider, HyprpaperProvider, MpvpaperProvider, SwaybgProvider, WpaperdProvider,
};
#[cfg(feature = "x11")]
pub use x11::{FehProvider, NitrogenProvider, parse_fehbg_content, parse_nitrogen_cfg};

/// Shared result produced by unified `query_*_detailed` helpers so `query()` and
/// `query_diagnostic()` always follow identical detection, filtering, and fallback rules.
#[cfg(any(feature = "wayland", feature = "de"))]
pub(crate) struct DetailedQueryResult {
    pub monitors: Option<MonitorWallpapers>,
    pub raw_output: Option<String>,
    pub error: Option<String>,
}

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
        providers.push(Box::new(MpvpaperProvider));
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
            "[OK] ACTIVE & DETECTED"
        } else if diag.available {
            "[WAIT] AVAILABLE (Daemon/binary present, no active wallpaper)"
        } else {
            "[OFF] NOT FOUND / INACTIVE"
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
#[path = "mod_test.rs"]
mod tests;
