//! Feature-aware `--version` and `--help` output formatters.

/// Formats the binary version string alongside active Cargo feature flags.
pub fn format_version_string() -> String {
    let flags = [
        ("tui", cfg!(feature = "tui")),
        ("registry", cfg!(feature = "registry")),
        ("images", cfg!(feature = "images")),
        ("wallpaper", cfg!(feature = "wallpaper")),
        ("wayland", cfg!(feature = "wayland")),
        ("x11", cfg!(feature = "x11")),
        ("de", cfg!(feature = "de")),
    ];
    let rendered: Vec<String> = flags
        .into_iter()
        .map(|(name, enabled)| {
            let prefix = if enabled { '+' } else { '-' };
            format!("{prefix}{name}")
        })
        .collect();
    format!(
        "termonet {} ({})",
        env!("CARGO_PKG_VERSION"),
        rendered.join(" ")
    )
}

/// Renders the CLI and TUI usage summary filtered to active Cargo features.
pub fn format_help_string() -> String {
    let mut lines = Vec::new();
    lines.push(format!("Termonet v{}", env!("CARGO_PKG_VERSION")));
    if cfg!(feature = "images") {
        lines.push("Usage: termonet [OPTIONS] [WALLPAPER_PATH]".to_string());
    } else {
        lines.push("Usage: termonet [OPTIONS]".to_string());
    }

    lines.push(String::new());
    lines.push("Headless / Automation Options:".to_string());
    if cfg!(feature = "images") {
        lines.push(
            "  -a, --apply              Headless mode: apply theme from active wallpaper and exit"
                .to_string(),
        );
    } else {
        lines.push(
            "  -a, --apply              Headless mode: apply theme (requires -c/--color) and exit"
                .to_string(),
        );
    }
    lines.push(
        "  -f, --force              Force re-application or overwrite locally edited rules"
            .to_string(),
    );
    lines.push(
        "  -c, --color <HEX>        Generate palette directly from seed HEX color (e.g. '#385e72')"
            .to_string(),
    );
    lines.push(
        "      --toggle-theme       Instantly toggle between dark and light themes and apply"
            .to_string(),
    );
    lines.push(
        "      --theme <MODE>       Set and apply theme mode ('dark' or 'light')".to_string(),
    );

    #[cfg(feature = "registry")]
    {
        lines.push(String::new());
        lines.push("Registry & Template Management:".to_string());
        lines.push(
            "      --list-rules         List installed, local custom, and repository programs"
                .to_string(),
        );
        lines.push(
            "      --install <ID>       Install rule & template from repository (supports repo/id)"
                .to_string(),
        );
        lines.push(
            "      --remove-rule <ID>   Uninstall a registry-managed rule & template".to_string(),
        );
        lines.push(
            "      --update-rules       Sync repositories and update unmodified installed rules"
                .to_string(),
        );
        lines.push(
            "      --reset-rules        Force-reset tracked rules to upstream (creates .bak)"
                .to_string(),
        );
        lines.push(
            "      --sync-repos         Refresh cached repository indexes without installing"
                .to_string(),
        );
        lines.push(
            "  -y, --yes                Confirm install/remove prompts non-interactively"
                .to_string(),
        );
    }

    lines.push(String::new());
    lines.push("General Options:".to_string());
    #[cfg(feature = "images")]
    lines.push(
        "  -w, --wallpaper <PATH>   Path to wallpaper image (PNG, JPG, GIF, WebP)".to_string(),
    );
    #[cfg(feature = "tui")]
    lines.push("  -i, --wizard, --init     Launch first-run configuration wizard".to_string());
    lines.push(
        "      --no-backup          Disable creation of backup copies (.bak, .original)"
            .to_string(),
    );
    lines.push(
        "      --backup             Enable creation of backup copies (.bak, .original)".to_string(),
    );
    #[cfg(feature = "wallpaper")]
    lines.push(
        "      --debug-wallpaper    Print active wallpaper managers diagnostic report".to_string(),
    );
    lines.push("  -V, --version            Print version information".to_string());
    lines.push("  -h, --help               Print help information".to_string());

    #[cfg(feature = "tui")]
    {
        lines.push(String::new());
        lines.push("TUI Controls:".to_string());
        lines.push("  Left / Right (h / l)     Switch between steps / windows (1..4)".to_string());
        lines.push("  1, 2, 3, 4               Jump directly to specific step".to_string());
        lines.push("  Up / Down (k / j)        Navigate programs and hooks list".to_string());
        if cfg!(feature = "registry") {
            lines.push(
                "  Space                    Toggle program/hook or install available [↓] program"
                    .to_string(),
            );
            lines.push(
                "  u                        Sync repositories and update installed rules (in Step 2)"
                    .to_string(),
            );
            lines.push(
                "  d / Delete               Remove downloaded registry program files (in Step 2)"
                    .to_string(),
            );
        } else {
            lines.push("  Space                    Toggle program or reload hook".to_string());
        }
        lines.push(
            "  Enter                    Apply theme (in Step 4) / Toggle or save (in Wizard)"
                .to_string(),
        );
        if cfg!(feature = "wallpaper") {
            lines.push(
                "  Tab / m                  Cycle active monitor wallpapers (in Step 1, multi-monitor)"
                    .to_string(),
            );
        }
        if cfg!(feature = "images") {
            lines.push(
                "  w / o                    Enter manual wallpaper path or HEX color (in Step 1)"
                    .to_string(),
            );
        } else {
            lines.push("  w / o                    Enter seed HEX color (in Step 1)".to_string());
        }
        if cfg!(feature = "wallpaper") {
            lines.push(
                "  r                        Auto-detect wallpaper from active daemon (in Step 1)"
                    .to_string(),
            );
        }
        lines.push("  s / F2                   Open settings wizard".to_string());
        lines.push("  q / Esc                  Quit".to_string());
    }

    lines.join("\n")
}

/// Prints formatted help text to stdout.
pub fn print_help() {
    println!("{}", format_help_string());
}
