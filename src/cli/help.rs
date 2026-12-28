//! Feature-aware `--version` and `--help` output formatters.
use crate::config::Language;
use crate::i18n::{active_language, get_translations};

fn fmt_opt(flag: &str, desc: &str) -> String {
    format!("  {flag:<25}{desc}")
}

/// Formats the binary version string alongside active Cargo feature flags.
pub fn format_version_string() -> String {
    let flags = [
        ("tui", cfg!(feature = "tui")),
        ("registry", cfg!(feature = "registry")),
        ("images", cfg!(feature = "images")),
        ("video", cfg!(feature = "video")),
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
pub fn format_help_string(lang: Language) -> String {
    let tr = get_translations(lang);
    let mut lines = Vec::new();
    lines.push(format!("Termonet v{}", env!("CARGO_PKG_VERSION")));
    if cfg!(feature = "images") {
        lines.push(tr.cli.help_usage_images.to_string());
    } else {
        lines.push(tr.cli.help_usage_no_images.to_string());
    }

    lines.push(String::new());
    lines.push(tr.cli.help_sec_headless.to_string());
    if cfg!(feature = "images") {
        lines.push(fmt_opt("-a, --apply", tr.cli.help_apply_images));
    } else {
        lines.push(fmt_opt("-a, --apply", tr.cli.help_apply_no_images));
    }
    lines.push(fmt_opt("-f, --force", tr.cli.help_force));
    lines.push(fmt_opt("-c, --color <HEX>", tr.cli.help_color));
    lines.push(fmt_opt("--toggle-theme", tr.cli.help_toggle_theme));
    lines.push(fmt_opt("--theme <MODE>", tr.cli.help_theme));
    lines.push(fmt_opt("--save", tr.cli.help_save));

    lines.push(String::new());
    lines.push(tr.cli.help_sec_engine.to_string());
    lines.push(fmt_opt("--variant <VARIANT>", tr.cli.help_variant));
    lines.push(fmt_opt("--contrast <LEVEL>", tr.cli.help_contrast));
    lines.push(fmt_opt("--preset <NAME|none>", tr.cli.help_preset));
    lines.push(fmt_opt("--list-presets", tr.cli.help_list_presets));

    #[cfg(feature = "registry")]
    {
        lines.push(String::new());
        lines.push(tr.cli.help_sec_registry.to_string());
        lines.push(fmt_opt("--list-rules", tr.cli.help_list_rules));
        lines.push(fmt_opt("--install <ID>", tr.cli.help_install));
        lines.push(fmt_opt("--remove-rule <ID>", tr.cli.help_remove_rule));
        lines.push(fmt_opt("--update-rules", tr.cli.help_update_rules));
        lines.push(fmt_opt("--reset-rules", tr.cli.help_reset_rules));
        lines.push(fmt_opt("--sync-repos", tr.cli.help_sync_repos));
        lines.push(fmt_opt("-y, --yes", tr.cli.help_yes));
    }

    lines.push(String::new());
    lines.push(tr.cli.help_sec_general.to_string());
    #[cfg(feature = "images")]
    lines.push(if cfg!(feature = "video") {
        fmt_opt("-w, --wallpaper <PATH>", tr.cli.help_wallpaper_video)
    } else {
        fmt_opt("-w, --wallpaper <PATH>", tr.cli.help_wallpaper_images)
    });
    #[cfg(feature = "tui")]
    lines.push(fmt_opt("-i, --wizard, --init", tr.cli.help_wizard));
    lines.push(fmt_opt("--no-backup", tr.cli.help_no_backup));
    lines.push(fmt_opt("--backup", tr.cli.help_backup));
    lines.push(fmt_opt("--lang <en|ru>", tr.cli.help_lang));
    #[cfg(feature = "wallpaper")]
    lines.push(fmt_opt("--debug-wallpaper", tr.cli.help_debug_wallpaper));
    lines.push(fmt_opt("-V, --version", tr.cli.help_version));
    lines.push(fmt_opt("-h, --help", tr.cli.help_help));

    #[cfg(feature = "tui")]
    {
        lines.push(String::new());
        lines.push(tr.cli.help_sec_tui.to_string());
        lines.push(fmt_opt("Left / Right (h / l)", tr.cli.help_tui_tabs));
        lines.push(fmt_opt("1, 2, 3, 4", tr.cli.help_tui_jump));
        lines.push(fmt_opt("Up / Down (k / j)", tr.cli.help_tui_nav));
        if cfg!(feature = "registry") {
            lines.push(fmt_opt("Enter / Space", tr.cli.help_tui_enter_registry));
        } else {
            lines.push(fmt_opt("Enter / Space", tr.cli.help_tui_enter_no_registry));
        }
        lines.push(fmt_opt("Tab", tr.cli.help_tui_tab));
        lines.push(fmt_opt("x", tr.cli.help_tui_hook));
        if cfg!(feature = "registry") {
            lines.push(fmt_opt("u", tr.cli.help_tui_update));
            lines.push(fmt_opt("d / Delete", tr.cli.help_tui_delete));
        }
        if cfg!(feature = "wallpaper") {
            lines.push(fmt_opt("r", tr.cli.help_tui_detect));
        }
        lines.push(fmt_opt("s / F2", tr.cli.help_tui_settings));
        lines.push(fmt_opt("F1 / ?", tr.cli.help_tui_help));
        lines.push(fmt_opt("q / Esc", tr.cli.help_tui_quit));
    }

    lines.join("\n")
}

/// Prints formatted help text to stdout.
pub fn print_help() {
    println!("{}", format_help_string(active_language()));
}
