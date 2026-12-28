# Termonet — Architecture, Security Invariants & Development Guide

[English](ARCHITECTURE.md) | [Русский](ARCHITECTURE.ru.md) · [README](README.md)

> **Notice for AI Agents and Developers**: This document is the canonical, single-source-of-truth architectural specification and operational guide for the **Termonet** codebase (modern Rust across 8 modular subsystems). It details the complete subsystem layout, execution lifecycles, IPC mechanisms, security and data safety contracts, and extension playbooks. Consult this document before planning or applying code modifications.

---

## Table of Contents
1. [System Overview & Core Philosophy](#1-system-overview--core-philosophy)
2. [Repository Structure & Subsystem Breakdown](#2-repository-structure--subsystem-breakdown)
   - [2.1 Cargo Feature Flags & Conditional Compilation Boundaries](#21-cargo-feature-flags--conditional-compilation-boundaries)
3. [Core Lifecycles & Data Flow Pipelines](#3-core-lifecycles--data-flow-pipelines)
   - [3.1 Headless CLI Pipeline (`--apply`, `--toggle-theme`, `--theme`, `--color`)](#31-headless-cli-pipeline---apply---toggle-theme---theme---color)
   - [3.2 Interactive TUI Lifecycle & State Machine](#32-interactive-tui-lifecycle--state-machine)
   - [3.3 Wallpaper Auto-Detection Concurrency & Session Context Priority](#33-wallpaper-auto-detection-concurrency--session-context-priority)
   - [3.4 Material Design 3 Quantization & Palette Derivation](#34-material-design-3-quantization--palette-derivation)
   - [3.5 Template Rendering, Master Backup & Marker Injection](#35-template-rendering-master-backup--marker-injection)
4. [Deep Dive: Wallpaper Detection & Multi-Monitor Resolution Subsystem](#4-deep-dive-wallpaper-detection--multi-monitor-resolution-subsystem)
   - [4.1 The `WallpaperProvider` Trait Contract](#41-the-wallpaperprovider-trait-contract)
   - [4.2 Backend Implementations & Query Mechanics](#42-backend-implementations--query-mechanics)
   - [4.3 Multi-Monitor Arbitration & Deduplication](#43-multi-monitor-arbitration--deduplication)
   - [4.4 Path Sanitization & Security Pipeline](#44-path-sanitization--security-pipeline)
   - [4.5 Diagnostics Framework (`--debug-wallpaper`)](#45-diagnostics-framework---debug-wallpaper)
5. [Configuration & Persistence Architecture](#5-configuration--persistence-architecture)
   - [5.1 XDG Path Management (`AppPaths`)](#51-xdg-path-management-apppaths)
   - [5.2 Configuration Schema Versioning & Migrations](#52-configuration-schema-versioning--migrations)
   - [5.3 Cache & State Invalidation (`state.toml`)](#53-cache--state-invalidation-statetoml)
6. [Core Invariants & Safety Contracts](#6-core-invariants--safety-contracts)
7. [Agent Extension & Modification Playbook](#7-agent-extension--modification-playbook)
   - [7.1 Adding a New Wallpaper Backend Provider](#71-adding-a-new-wallpaper-backend-provider)
   - [7.2 Adding or Updating an Application Rule & Template](#72-adding-or-updating-an-application-rule--template)
   - [7.3 Adding a New CLI Flag or Execution Mode](#73-adding-a-new-cli-flag-or-execution-mode)
   - [7.4 Adding a New TUI View, Setting, or Keybinding](#74-adding-a-new-tui-view-setting-or-keybinding)
8. [Testing, Benchmarking & Verification Standards](#8-testing-benchmarking--verification-standards)

---

## 1. System Overview & Core Philosophy

Termonet is a high-performance, dynamic Material You (Material Design 3) theme and palette generator for Linux environments (Wayland compositors, X11 window managers, and desktop environments). It extracts dominant color seeds from active desktop wallpapers, generates harmonized light and dark color schemes alongside 16-color ANSI terminal palettes, renders them via an embedded MiniJinja engine into target application configurations (terminals, status bars, application launchers, window managers), and safely injects them into existing user dotfiles without damaging custom settings.

### Core Architectural Pillars

1. **Zero Runtime & Interpreter Dependencies**:
   - Implemented in 100% pure Rust (Edition 2024).
   - Stripped binary with Thin LTO, `opt-level = 3`, and `panic = "unwind"` (keeping `catch_unwind` active around third-party `rusty_vp9` decoding) produces a standalone binary (~11 MB) that executes without Python or Node.js runtimes, invoking standard Linux system utilities (`gsettings`, `dbus-send`, `sh -c` for user-configured hooks, or compositor CLIs) only when querying desktop state or executing reload hooks.
2. **Safety & Non-Destructive File Modification**:
   - **Immutable Master Backups**: When `create_backups = true` in `config.toml`, Termonet creates an immutable `<filename>.original` snapshot before modifying a user dotfile for the first time (never overwritten).
   - **Isolated Marker Blocks**: Configuration injections are strictly contained between language-aware marker comments (`>>> termonet colors >>> ... <<< termonet colors <<<`). Everything outside these markers is left pristine.
   - **Safe Atomic Writes**: Files are checked for identical content before touching disk to avoid triggering inotify watches or updating filesystem `mtime` needlessly. When written, content is safely committed.
3. **Strict Domain Decoupling**:
   - **Pure Core**: The color extraction and math engine (`src/core/`) is isolated from all I/O, display protocols, and user interfaces.
   - **Display Server Agnosticism**: The wallpaper discovery subsystem (`src/wallpaper/`) isolates Wayland UNIX sockets, `/proc` scraping, and DBus invocations behind a clean `WallpaperProvider` trait.
   - **Dual Interface Modes**: Headless mode (`--apply`) and interactive Terminal UI (`ratatui`) share the exact same underlying business logic, rules, and configuration engine.
4. **Resilience to Linux Desktop Fragmentation**:
   - Instead of relying on a single desktop standard, Termonet incorporates multi-tiered fallback pipelines: direct UNIX domain socket IPC, tool-specific CLI invocations, and static configuration file parsers for each supported daemon.

---

## 2. Repository Structure & Subsystem Breakdown

The codebase is organized into 8 modular domain packages:

```
src/
├── main.rs                   # Binary entry point, CLI/registry/TUI dispatch, weekly update guard
├── lib.rs                    # Crate root, feature-gated module re-exports, and global Result/TermonetError
├── error.rs                  # Strongly-typed error enum (TermonetError; Image/Video variants gated on `images`/`video`)
├── process.rs                # Bounded subprocess runner (1.5s–2s timeouts, process-group SIGKILL, 16-slot detached pool)
├── cli/                      # Headless execution, strict CLI parser, help/version, and registry commands
│   ├── mod.rs                # Headless apply runner (run_cli_mode) and CliArgs (gates image/wallpaper paths)
│   ├── parser.rs             # Strict CLI argument parsing and validation
│   ├── help.rs               # Feature-aware --help and --version formatters
│   └── registry_cmd.rs       # [feature = "registry"] CLI registry commands (--install, --update-rules, etc.)
├── config/                   # XDG filesystem paths and application configuration (always compiled)
│   ├── mod.rs                # Public config re-exports
│   ├── paths.rs              # AppPaths: XDG dirs (presets/, repos/, registry_cache/, installed.toml) and ~ expansion
│   ├── settings/             # AppConfig schema (v7), validate(), v1..v6 -> v7 migrations (`mod.rs`), commented TOML (`toml.rs`)
│   └── state.rs              # AppStateCache persistence (~/.local/state/termonet/state.toml; CacheSource::Preset, engine options & last_seed_candidates)
├── core/                     # Pure domain: color types, quantization, palette math, and presets (always compiled)
│   ├── mod.rs                # Core module re-exports (gates `image` on `images`, `video` on `video`)
│   ├── image.rs              # [feature = "images"] Image loading, animated GIF/WebP frame-0, video delegation, downscaling
│   ├── video/                # [feature = "video"] Pure-Rust ISO-BMFF/MKV demuxing & H.264/H.265/VP9/AV1 frame-0 decoding
│   ├── color.rs              # RgbColor (zero-alloc hex, unconditional WCAG 2.1 luminance/contrast; `From<RgbColor> for ratatui::style::Color` on `tui`), WcagLevel, MaterialScheme, TerminalPalette
│   ├── holiday.rs            # Unconditional declarative HOLIDAY_SPECS registry, cross-year DateRange, libc::localtime_r, HolidayMode & TERMONET_HOLIDAY resolver
│   ├── palette.rs            # SchemeVariant (9), PaletteOptions, GeneratedPalette (`from_seed_color*` always; `extract_seed_candidates` & `from_image_path_with_candidates` on `images`)
│   └── presets.rs            # 13 dual-mode built-in presets (including 3 New Year themes), local TOML partial-override loader, FNV-1a fingerprinting, name validation
├── registry/                 # [any(feature = "registry", feature = "tui")] External apps registry
│   ├── mod.rs                # [feature = "registry"] RegistryService, RegistryOps, RegistryPaths
│   ├── repos.rs              # [feature = "registry"] Repo configs, index sync, manifest cache, installed state
│   ├── catalog.rs            # [feature = "registry"] Unified installed/local/available catalog builder
│   ├── install.rs            # [feature = "registry"] Package preparation, v2 extra_templates, ownership & rollback
│   ├── update.rs             # [feature = "registry"] Updates, weekly auto-update guard, and multi-file removal
│   ├── storage.rs            # [feature = "registry"] Flock-locked file I/O helpers
│   ├── client.rs             # [feature = "registry"] RegistryTransport trait + bounded HTTPS client (ureq + rustls)
│   └── types.rs              # CatalogEntry/CatalogStatus (registry|tui); v1/v2 manifests, extra_templates & sha2 (registry)
├── wallpaper/                # [feature = "wallpaper"] Wallpaper discovery, IPC protocols, and path sanitization
│   ├── mod.rs                # get_current_wallpaper routing and query_auto_monitors priority sequence
│   ├── monitor.rs            # MonitorWallpapers and multi-monitor resolution policies
│   ├── path.rs               # Percent-decoding, URL stripping, and disk file validation
│   ├── provider/             # WallpaperProvider trait (`mod.rs`), `wayland.rs`, `de.rs`, `x11.rs`
│   ├── wayland/              # [feature = "wayland"] Wayland daemons (`mod.rs`, `awww.rs`, `hyprpaper.rs`, `mpvpaper.rs`, `swaybg.rs`, `wpaperd.rs`)
│   └── de.rs                 # [feature = "de"] Desktop environments: GNOME (gsettings) and KDE Plasma (appletsrc)
├── template/                 # MiniJinja template rendering, backups, and rule injection (always compiled)
│   ├── mod.rs                # Template module re-exports
│   ├── backup.rs             # Master backup (.original), safety backup (.bak), and safe_write
│   ├── engine/               # TemplateEngine (`mod.rs`), color formatting & HCT/sRGB transform `filters.rs`, and lazy PaletteContextObject (`views.rs`: `is_dark`/`mode`)
│   └── rules/                # ProgramRule (`mod.rs`), `loader.rs`, `apply.rs`, `inject.rs`, `patch_{ini,json,marker}.rs`, `safety.rs`
├── tui/                      # [feature = "tui"] Interactive TUI v2 built with Ratatui & Crossterm
│   ├── mod.rs                # run_tui event loop (with 160 ms animation tick only when holiday active), status/toast bar, 80-col footer, global modal overlay
│   ├── atmosphere.rs         # Lightweight TUI Atmosphere Engine (margin snowfall, twinkling garland separator, compact accents, badge)
│   ├── terminal.rs           # TerminalGuard RAII wrapper (raw mode and alternate screen)
│   ├── font.rs               # PixelFont bitmap font rendered using Unicode half-blocks (█, ▀, ▄)
│   ├── app/                  # AppState (`mod.rs`, `types.rs`, `input.rs`, `theme.rs`, `settings_modal.rs`, `registry/`, `wizard.rs`, `wallpaper.rs`)
│   └── views/                # Modular rounded-card view renderers (`BorderType::Rounded`, `< 76` col vertical stacking)
│       ├── mod.rs            # Views re-exports (`render_theme`, `render_preview`, `render_apps`, `render_apply`, `render_active_modal`, `render_header`, `render_wizard`)
│       ├── header.rs         # Responsive header logo and 4 workspace tabs (`1. Theme`..`4. Apply`)
│       ├── theme.rs          # Step 1 (`1. Theme`): focusable controls (Mode, Source, Monitor, Seed, Variant, Contrast) + Active Palette card
│       ├── preview.rs        # Step 2 (`2. Preview`): live terminal/code/UI mockup + WCAG 2.1 contrast audit / 16 ANSI HEX+RGB table (`Tab`)
│       ├── programs.rs       # Step 3 (`3. Apps`): clean installed/remote/local list + dynamic Details card (`[[files]]`/`[[patches]]`, `x` hook toggle)
│       ├── apply.rs          # Step 4 (`4. Apply`): active theme summary, indented `extra_targets`, and execution status
│       ├── modals.rs         # Global `ActiveModal` overlay renderer (`SourcePicker`, `VariantPicker`, `ContrastInput`, `Settings`, `WallpaperInput`, `Confirm`, `Help`)
│       └── wizard/           # First-run onboarding wizard (`mod.rs`, `intro.rs`, `environment.rs`, `programs.rs`, `finish.rs`)
└── i18n/                     # Internationalization and modular domain localization catalogs
    ├── mod.rs                # `active_language`, `set_active_language`, `current()`, `get_translations()`, `render_tpl()`
    └── locales/              # Root `Translations` (`mod.rs`) split into `cli/`, `errors/` (`filters.rs`, `cli.rs`, `template.rs`, `core.rs`, `wallpaper.rs`, `registry.rs`), `tui/` & `wizard/` (`#[cfg(feature = "tui")]`)
```

### File-by-File Responsibilities & Key Types

| File Path | Primary Responsibilities | Key Structures / Functions |
| :--- | :--- | :--- |
| `src/main.rs` | Binary entry point, routing to CLI flags, registry commands, weekly guard, or TUI | `main()`, `should_run_weekly_auto_update()` |
| `src/lib.rs` | Root crate definitions and re-exports of modules and global error types | `Result<T>`, `TermonetError` |
| `src/error.rs` | Strongly-typed operational errors across I/O, parsing, imaging, video, templates, registry, and IPC | `enum TermonetError` (`Io`, `Image`, `Video`, `TomlDe`, `TomlSer`, `Template`, `WallpaperNotFound`, `Config`, `Registry`) |
| `src/process.rs` | Bounded subprocess execution (per-caller `1.5s`–`2s` timeouts, process-group `SIGKILL`) and detached hook pool | `run_command_with_timeout()`, `run_shell_in_process_group()`, `spawn_shell_detached_bounded()` |
| `src/cli/mod.rs` | Headless batch orchestration (`--apply`, `--toggle-theme`, `--theme`, `-c/--color`, `--preset`, `--save`, `--list-presets`) | `struct CliArgs`, `struct CliRunContext`, `enum PresetArg`, `run_cli_mode()`, `run_cli_mode_with_options()`, `handle_list_presets()` |
| `src/cli/parser.rs` | Strict CLI flag validation, 4-category conflict matrix, and dispatch action construction | `parse_cli_args()`, `enum CliAction` (`ListPresets`, `Run`, ...) |
| `src/cli/help.rs` | Feature-aware `--help` and `--version` formatting | `format_version_string()`, `format_help_string()`, `print_help()` |
| `src/cli/registry_cmd.rs` | CLI registry command execution (`--install`, `--update-rules`, `--list-rules`, `--sync-repos`) | `execute_install_with_io()`, `execute_remove_rule_with_io()` |
| `src/config/state.rs` | Tracks last-applied wallpaper/color/preset, engine options, config fingerprint, `last_seed_candidates`, and `last_registry_sync_at` | `struct AppStateCache` (`last_seed_candidates`, `cached_seed_candidates()`), `enum CacheSource` (`Wallpaper`, `Color`, `Preset`), `is_up_to_date_with_options()`, `save()` |
| `src/config/mod.rs` | Config module re-exports (`AppPaths`, `AppConfig`, enums) | Module re-exports |
| `src/config/paths.rs` | Canonical XDG directories (`~/.config/termonet/`, `~/.local/state/termonet/`) and tilde expansion | `struct AppPaths`, `presets_dir()`, `repos_dir()`, `registry_cache_dir()`, `installed_file()`, `expand_tilde()` |
| `src/config/settings/mod.rs` | Configuration schema (`v7`), `validate()`, v1..v6 -> v7 migrations, `TuiStyle`, load/save (`toml.rs` renders commented TOML) | `struct AppConfig` (`tui_style`, `holiday_mode`, `scheme_variant`, `contrast_level`, `preset`, ...), `Language`, `TuiTheme`, `TuiStyle`, `DisplayServer`, `WallpaperBackend` |
| `src/core/mod.rs` | Core module re-exports (`GeneratedPalette`, `HolidayId`, `HolidayMode`, `PaletteOptions`, `SchemeVariant`, `MaterialScheme`, `RgbColor`, `presets`) | Module re-exports |
| `src/core/holiday.rs` | Unconditional declarative holiday registry (`HOLIDAY_SPECS`), cross-year `DateRange`, `libc::localtime_r` lookup, `TERMONET_HOLIDAY` override | `enum HolidayId`, `enum HolidayMode`, `struct HolidaySpec`, `resolve_active_holiday()`, `active_holiday()` |
| `src/core/image.rs` | High-performance image loading, animated first-frame extraction (GIF/WebP), downscaling | `load_and_preprocess_image()`, `to_material_pixels()`, `EXTRACTION_SIZE = 128` |
| `src/core/color.rs` | Zero-allocation RGB serialization, unconditional WCAG 2.1 luminance/contrast math, 19-role MD3 scheme, ANSI palette | `struct RgbColor` (`relative_luminance`, `contrast_ratio`, `wcag_level`), `enum WcagLevel`, `struct MaterialScheme`, `struct TerminalPalette` |
| `src/core/palette.rs` | Material You CAM16 extraction, Celebi quantization, top-5 seed candidates, 9-variant/contrast MD3 & ANSI 16 scaling | `enum SchemeVariant`, `struct PaletteOptions`, `struct GeneratedPalette`, `from_seed_color_with_options()`, `extract_seed_candidates()`, `from_image_path_with_candidates()` |
| `src/core/presets.rs` | 13 built-in dual-mode presets (with optional `holiday` tag), local `~/.config/termonet/presets/*.toml` loader (`deny_unknown_fields`), FNV-1a fingerprinting | `struct PresetInfo`, `struct ResolvedPreset`, `resolve_preset_from()`, `list_presets_from()`, `validate_preset_name()` |
| `src/registry/mod.rs` | Transactional install/update/remove coordinator (`repos.rs`, `catalog.rs`) | `struct RegistryService`, `trait RegistryOps`, `RegistryPaths` |
| `src/registry/install.rs` | Package preparation, SHA-256/safety validation, cross-package template ownership, atomic commit & rollback | `prepare_install()`, `commit_install()`, `install_programs()` |
| `src/registry/update.rs` | Installed package updates, weekly auto-update guard, and multi-file removal with rollback | `update_installed()`, `update_specific_ids()`, `remove_program()`, `maybe_auto_update()` |
| `src/registry/storage.rs` | Flock-serialized atomic file helpers and modification checks | Locked manifest load/save & rollback helpers |
| `src/registry/client.rs` | Bounded HTTPS client (`ureq` + `rustls`), timeouts, local HTTP test guard | `trait RegistryTransport`, `struct HttpTransport`, `MAX_MANIFEST_BYTES`, `MAX_ASSET_BYTES` |
| `src/registry/types.rs` | Registry schemas (v1/v2), `extra_templates`, ID/path sanitizers, semver gating, SHA-256 | `RepoConfig`, `RegistryManifest`, `RegistryTemplateAsset`, `InstalledTemplateAsset`, `PreviewFileTarget`, `PreviewPatchTarget` |
| `src/wallpaper/mod.rs` | Resolves active wallpaper path based on backend settings and multi-monitor policy | `get_current_wallpaper()`, `get_wallpaper_monitors()`, `query_auto_monitors()` |
| `src/wallpaper/monitor.rs` | Multi-monitor output storage and deduplication / primary monitor arbitration | `struct MonitorWallpapers`, `resolve_primary()` |
| `src/wallpaper/path.rs` | Percent-decoding, URL stripping, geometry/crop flag cleaning, filesystem verification | `clean_wallpaper_path()`, `sanitize_wallpaper_path()`, `percent_decode()` |
| `src/wallpaper/provider/mod.rs` | Abstract wallpaper daemon interface (`wayland.rs`, `de.rs`, `x11.rs` providers) | `trait WallpaperProvider`, `struct ProviderDiagnostic`, `run_all_diagnostics()` |
| `src/wallpaper/wayland/mod.rs` | Wayland backend coordinator (`awww.rs`, `hyprpaper.rs`, `mpvpaper.rs`, `swaybg.rs`, `wpaperd.rs`) | `query_awww_or_swww()`, `query_hyprpaper()`, `query_mpvpaper()`, `query_swaybg()`, `query_wpaperd()` |
| `src/wallpaper/de.rs` | Implementations for GNOME (`gsettings`) and KDE Plasma (appletsrc config parser & theme resolution) | `query_gnome()`, `query_kde()`, `resolve_kde_theme_package()` |
| `src/template/mod.rs` | Template module re-exports | Module re-exports |
| `src/template/engine/mod.rs` | MiniJinja engine (`mod.rs`), color formatting & HCT/sRGB transform `filters.rs`, and `PaletteContextObject` (`views.rs`: `is_dark`/`mode`) | `struct TemplateEngine`, `build_context()`, `validate_syntax()`, `render_string_with_context()` |
| `src/template/backup.rs` | Non-destructive file protection: atomic immutable master `.original`, temporary `.bak`, shared advisory lock, atomic write | `ensure_master_backup()`, `create_safety_backup()`, `acquire_advisory_lock_with_timeout()`, `safe_write()` |
| `src/template/rules/mod.rs` | Rule schema (`mod.rs`), `loader.rs`, `apply.rs`, `inject.rs`, `patch_{ini,json,marker}.rs` | `ProgramRule`, `WriteMode`, `ThemeCondition`, `PatchFormat`, `RuleFileTarget`, `RulePatch`, `CommentStyle::begin_marker_for()` |
| `src/template/rules/safety.rs` | Batch path containment context, dangerous `reload_cmd` blocker (unwrapping Linux command wrappers), hook trust classification | `PathSafetyContext::check_target_path()`, `classify_reload_cmd()` |
| `src/tui/mod.rs` | TUI v2 event loop driver (with conditional 160 ms holiday animation tick), global 1-line status/toast bar, 80-col width-budgeted footer, global modal overlay (`mod_test.rs` alongside) | `run_tui()`, `render_status_bar()`, `render_footer()` |
| `src/tui/atmosphere.rs` | Zero-idle-CPU TUI Atmosphere Engine (margin snowfall, garland separator, compact accents, badge) | `struct AtmosphereState`, `struct AtmosphereColors`, `render_pixel_header_atmosphere()`, `render_header_separator()` |
| `src/tui/terminal.rs` | RAII lifecycle guard managing alternate screen buffer and raw mode enter/exit | `struct TerminalGuard`, `struct TuiTerminal` |
| `src/tui/font.rs` | 5px bitmap header logo generator rendered via Unicode half-blocks (█, ▀, ▄) | `struct PixelFont`, `render()`, `termonet_banner()` |
| `src/tui/app/mod.rs` | Central TUI v2 state machine (`types.rs`, `input.rs`, `registry/`, `wizard.rs`, `wallpaper.rs`) | `struct AppState`, `enum Step` (`Theme`, `Preview`, `Apps`, `Apply`), `enum ActiveModal`, `struct PalettePreviewSnapshot`, `enum WizardStep`, `handle_key()` |
| `src/tui/app/theme.rs` | `1. Theme` control rows, live-preview `SourcePicker`/`VariantPicker` commit & lossless `Esc` rollback, lazy top-5 seed candidate cycling | `visible_theme_rows()`, `open_source_picker()`, `open_variant_picker()`, `cycle_seed_candidate()` |
| `src/tui/app/settings_modal.rs` | Compact 8-row non-duplicated system settings modal (`s` / `F2`, incl. `TuiStyle` and Holiday Effects) + row 8 launch of full First-Run Setup Wizard | `open_settings()`, `handle_settings_modal_key()`, `struct SettingsModalState` |
| `src/tui/views/mod.rs` | View re-exports | `render_apply`, `render_header`, `render_active_modal`, `render_preview`, `render_apps`, `render_theme`, `render_wizard` |
| `src/tui/views/header.rs` | Responsive header logo and 4 workspace tabs (`1. Theme`..`4. Apply`) | `render_header()` |
| `src/tui/views/theme.rs` | Step 1 (`1. Theme`): rounded Controls card + Active Palette card & 16 ANSI strip (`< 76` col vertical stack) | `render_theme()` |
| `src/tui/views/preview.rs` | Step 2 (`2. Preview`): terminal/Rust code/UI mockup + WCAG 2.1 contrast audit / 16 ANSI table (`Tab`) | `render_preview()` |
| `src/tui/views/programs.rs` | Step 3 (`3. Apps`): clean installed/remote/local list + dynamic Details card (`extra_targets`, `x` reload hook toggle) | `render_apps()` |
| `src/tui/views/apply.rs` | Step 4 (`4. Apply`): active theme summary, indented `extra_targets`, and execution status | `render_apply()` |
| `src/tui/views/modals.rs` | Global `BorderType::Rounded` overlay renderer for all `ActiveModal` variants (over main views and Wizard) | `render_active_modal()` |
| `src/tui/views/wizard/mod.rs` | First-run onboarding wizard shell (`intro.rs`, `environment.rs`, `programs.rs`, `finish.rs`) | `render_wizard()` |
| `src/i18n/mod.rs` | Translation dispatcher & active process language state | `active_language()`, `set_active_language()`, `current()`, `get_translations(Language)`, `render_tpl()` |
| `src/i18n/locales/mod.rs` | Root schema combining domain sub-catalogs (`cli/`, `errors/` with `filters.rs`, `cli.rs`, `template.rs`, `core.rs`, feature-gated `wallpaper.rs` & `registry.rs`, plus feature-gated `tui/` & `wizard/`) | `struct Translations`, `EN_TRANSLATIONS`, `RU_TRANSLATIONS` |

### 2.1 Cargo Feature Flags & Conditional Compilation Boundaries

Starting with `v1.7.0` (expanded to 8 flags with `video`), Termonet exposes 8 compile-time Cargo feature flags in `Cargo.toml`, all enabled by default:

```toml
[features]
default = ["tui", "registry", "images", "video", "wallpaper", "wayland", "x11", "de"]
tui = ["dep:ratatui", "dep:crossterm"]
registry = ["dep:ureq", "dep:sha2"]
images = ["dep:image", "material-colors/quantize"]
video = ["images", "dep:matroska-demuxer", "dep:rust_h264", "dep:rusty_h265", "dep:rusty_vp9", "dep:rav1d"]
wallpaper = ["images"]
wayland = ["wallpaper"]
x11 = ["wallpaper"]
de = ["wallpaper"]
```

```mermaid
flowchart LR
    W["wayland"] --> WP["wallpaper"]
    X["x11"] --> WP
    D["de"] --> WP
    VD["video (`matroska-demuxer`, `rust_h264`, `rusty_h265`, `rusty_vp9`, `rav1d`)"] --> IM["images (`dep:image`, `material-colors/quantize`)"]
    WP --> IM
    T["tui (`dep:ratatui`, `dep:crossterm`)"]
    R["registry (`dep:ureq`, `dep:sha2`)"]
```

#### Conditional Compilation Module Boundaries:

| Subsystem | Compile-Time Gate | Behavior When Disabled |
| :--- | :--- | :--- |
| **`core`** (`src/core/`) | `core::image`, `TermonetError::Image`, `extract_seed_candidates`, and `GeneratedPalette::from_image_*` are gated on `images`; `core::video` and `TermonetError::Video` are gated on `video` (`images`). `From<RgbColor> for ratatui::style::Color` is gated on `tui`. | Video paths return a clear `TermonetError::Config` requesting `'video'` when only `images` is active. `RgbColor`, `SchemeVariant`, `PaletteOptions`, `GeneratedPalette::from_seed_color_with_options()`, `presets`, `MaterialScheme`, and `TerminalPalette` remain always available. |
| **`wallpaper`** (`src/wallpaper/`) | Whole module in `src/lib.rs` is gated on `wallpaper`; `wayland/` on `wayland`; `de.rs` on `de`; `FehProvider`/`NitrogenProvider` on `x11`. | `get_wallpaper_monitors()` returns `disabled_backend_error()` naming the missing feature when a gated backend is requested; `query_auto_monitors()` fails cleanly if none of `wayland`/`x11`/`de` are compiled. |
| **`registry`** (`src/registry/`) | Module in `src/lib.rs` is gated on `any(feature = "registry", feature = "tui")`; `client`, `RegistryService`, `sha256_hex`, and CLI subcommands require `registry`. | When only `tui` is enabled without `registry`, `registry::types::{CatalogEntry, CatalogStatus}` compile so `AppState` renders local/installed programs without pulling `ureq` or `sha2`. |
| **`tui`** (`src/tui/`) | Whole module in `src/lib.rs` is gated on `tui`; inside `tui`, registry actions/catalog sync are gated on `registry`, image decoding on `images`, and daemon probing on `wallpaper`. | Running `termonet` without `-a`/`--toggle-theme`/`--theme` returns `tui_disabled_error()` (`TermonetError::Config`). Inside `tui`, missing optional features surface localized status errors instead of failing to compile. |
| **`cli`** (`src/cli/` & `src/main.rs`) | Always compiled (`cli`, `config`, `template`, `i18n`, `error`). `--variant`, `--contrast`, `--preset`, `--list-presets`, `--save`, and `--lang` compile unconditionally. `resolve_configured_wallpaper()` and `-w/--wallpaper` require `images`; `--debug-wallpaper` requires `wallpaper`; `--list-rules`/`--install`/`--remove-rule`/`--update-rules`/`--reset-rules`/`--sync-repos` require `registry`; `-i/--wizard` requires `tui`. | `format_version_string()` renders `termonet 2.5.0 (+tui +registry ...)` using `+`/`-` prefixes per flag; `format_help_string()` hides disabled option sections; invoking a disabled option returns an explicit `TermonetError::Config` naming the required Cargo feature. |

---

## 3. Core Lifecycles & Data Flow Pipelines

### 3.1 Headless CLI Pipeline (`--apply`, `--toggle-theme`, `--theme`, `--color`)

The headless CLI pipeline is executed via `termonet -a` (`--apply`), `--toggle-theme`, or `--theme <dark|light>` (optionally combined with `-c/--color <HEX>` or `-w/--wallpaper <PATH>`). It is designed for lightweight automation, compositor hotkeys, systemd user services, and wallpaper daemon change hooks (e.g., triggered whenever `swww` or `hyprpaper` switches images).

```mermaid
flowchart TD
    A["termonet -a / --toggle-theme / --theme MODE [-c HEX] [-w PATH] [--force]"] --> B["Parse CLI Arguments (parse_cli_args)"]
    B --> C["Load Configuration (AppConfig::load)"]
    C --> D{"Source mode?"}
    
    D -- "-c / --color" --> E["Parse HEX via RgbColor::from_hex"]
    D -- "--toggle-theme / --theme" --> F["Use cached last_seed_color if wallpaper exists"]
    D -- "Wallpaper (-w or backend)" --> G["Resolve -w or query_auto / backend"]
    
    F -- "Cache miss / stale" --> G
    E & F & G --> H["Load Cache (AppStateCache::load) & config_fingerprint"]
    
    H --> I{"Cache is_up_to_date_with_config AND !force?"}
    I -- Yes --> J["Print 'Theme is already up to date' -> Exit 0"]
    I -- No --> K["Derive GeneratedPalette (from_seed_color or 128x128 image)"]
    
    K --> L["Load Program Rules (ProgramRule::load_all)"]
    L --> M["Iterate Enabled Programs: Render, safe_write, Backup & Markers"]
    M --> N{"Reload Hook Defined?"}
    N -- Yes --> O["Spawn Hook with Redirected Null STDIO"]
    N -- No --> P["Next Program"]
    O --> P
    
    P --> Q{"--theme / --toggle-theme?"}
    Q -- Yes --> R["Transactionally persist config.toml"]
    Q -- No --> S["Update & Persist State Cache (state.toml)"]
    R --> S
    S --> T["Print Success Summary -> Exit 0"]
```

#### Unified CLI Flag Conflict Matrix (`src/cli/parser.rs`):
`parse_cli_args()` enforces a 4-category conflict matrix (supporting both `--flag value` and `--flag=value`, plus negative numbers for `--contrast`):
- **Category A (Standalone Actions)**: `--list-rules`, `--sync-repos`, `--install`, `--remove-rule`, `--update-rules`/`--reset-rules`, `--debug-wallpaper`, and `--list-presets` are mutually exclusive with each other and cannot be combined with run, palette, color engine, `--save`, or `--wizard` flags.
- **Category B (Execution Triggers & `--save`)**: Rejects `--backup` + `--no-backup`, `--theme` + `--toggle-theme`, `-i/--wizard/--init` with `--apply`/`--theme`/`--toggle-theme`/`--save`, bare `--save` without any persistent option, and config-only `--save` combined with one-shot `-w/--wallpaper` or `-c/--color` (unless `-a/--apply` is also passed).
- **Category C (Palette Sources)**: `-w/--wallpaper` (or positional path), `-c/--color`, and `--preset` are mutually exclusive (at most one per invocation).
- **Category D (Engine Tuning vs Named Preset)**: `--variant` and `--contrast` cannot be combined with a named `--preset` (use `--preset none` / `off` to clear the preset and re-enable dynamic engine tuning).

#### Pipeline Steps:
1. **Pre-flight, Config-Only `--save` & `persisted_config` Isolation**: Parses flags strictly, loads `~/.config/termonet/config.toml` once, and validates `AppConfig::validate()`. If `--save` is passed without `--apply`/`--toggle-theme`/`--theme`, `handle_config_only_save()` validates and persists only the requested persistent fields (`scheme_variant`, `contrast_level`, `preset`, `create_backups`) and exits without touching target app dotfiles. In apply mode, `run_cli_mode_with_options()` clones `persisted_config` separately from runtime overrides so one-shot CLI flags (`--variant`, `--contrast`, `--preset`, `--backup`/`--no-backup`) never leak into `config.toml` unless `--save` is explicitly passed.
2. **Theme Mode & Palette Source**:
   - `--theme <dark|light>` or `--toggle-theme` determines target `is_dark` in memory without mutating `config.toml` yet.
   - Active `--preset <NAME>` (or persisted `config.preset`, unless overridden by `-w`, `-c`, or `--preset none`/`off`) resolves a dual-mode `ResolvedPreset` via `resolve_preset_from()` with its deterministic `fingerprint`.
   - `-c/--color <HEX>` validates the seed color and skips all wallpaper backend queries.
   - `--toggle-theme` / `--theme` without `-w` reuses `last_seed_color` from `state.toml` (when `last_wallpaper_path` still exists or was a standalone color) or the resolved preset to switch themes in milliseconds without re-decoding images.
   - Otherwise, `-w` (tilde-expanded without blind double-slash stripping) or the configured `WallpaperBackend` resolves the active wallpaper.
3. **Idempotency Guard**: Compares the resolved source (`CacheSource::Wallpaper`, `CacheSource::Color`, or `CacheSource::Preset`), `PaletteOptions` (`scheme_variant`, `contrast_milli`), target `is_dark`, and `config_fingerprint` against `~/.local/state/termonet/state.toml`. If unchanged and `--force` is absent, persists `persisted_config` when `--theme` / `--toggle-theme` or `--save` modified persistent settings, then exits immediately without image decoding or rule re-renders.
4. **Color Derivation**: Either uses the resolved preset palette, derives directly from the HEX seed (`from_seed_color_with_options`), or decodes the image within explicit safety limits (`16384x16384` / `256 MiB`), extracts frame 0 (for animated GIF/WebP), builds a `128x128` thumbnail, extracts the seed via Celebi quantization, and constructs full Material You (CAM16) light/dark and ANSI terminal palettes with the active `PaletteOptions`.
5. **Rule Rendering, Multi-File Targets & Atomic Injection**:
   - Attempts every matching rule in `config.enabled_programs` (collecting failures into a `Vec` rather than aborting on the first error), builds a shared MiniJinja `PaletteContextObject` (`is_dark`, `mode`, `active`, `dark`, `light`, `terminal`, `seed_color`) once per batch, and resolves a shared `PathSafetyContext` before rendering.
   - Inside `apply_from_templates_dir_in_batch()`, validates the rule (`validate()`) and runs pre-flight `PathSafetyContext::check_target_path()` across **every** active destination (primary `output_path`/`target_config`, `[[files]]` matching `when`, and `[[patches]]` matching `when`) before writing any file on disk.
   - Applies the optional primary target (`safe_write()` + `inject_import_cow()` with `.original` master backup when `create_backups = true`), then writes active `[[files]]` (`WriteMode::Overwrite` or `CreateIfMissing`, external `template` or inline `content`), and finally executes active `[[patches]]` (`PatchFormat::Ini`, comment-preserving `PatchFormat::Json` via `serde_json`, or `PatchFormat::MarkerBlock`).
6. **Hook Invocation**: Classifies non-empty `reload_cmd` via `classify_reload_cmd()` (hard-blocking `HookTrustLevel::Red` commands globally) and runs permitted hooks inside an isolated process group with bounded 2s timeout and `Stdio::null()`.
7. **Transactional Persistence**: Only if zero rule errors occurred, persists `persisted_config` to `config.toml` (when `--theme`, `--toggle-theme`, or `--save` modified persistent fields) and writes updated state (`CacheSource`, `PaletteOptions`, `last_config_fingerprint`) under `state.toml.lock`. If any rule failed, returns `Err` without mutating `config.toml` or `state.toml`.

---

### 3.2 Interactive TUI v2 Lifecycle & State Machine

The interactive TUI v2 mode is invoked when running `termonet` without headless flags (`-a`, `--toggle-theme`, `--theme`). It provides a responsive, keyboard-driven 4-workspace dashboard built on `ratatui` (`BorderType::Rounded` Material-inspired cards, `< 76` column vertical stacking, global 1-line status/toast bar, and 80-col width-budgeted footer) and `crossterm`.

```mermaid
flowchart TD
    A["termonet (without headless flags)"] --> B["Initialize TerminalGuard (Raw Mode, Alternate Screen)"]
    B --> C["Load AppConfig, Rules & Startup Seed Candidates"]
    C --> D{"First run or -i flag?"}
    
    D -- Yes --> E["Initialize AppState in First-Run Wizard (is_wizard = true)"]
    D -- No --> F["Initialize AppState in Main Mode (Step::Theme)"]
    
    E --> G["Main Event Loop (run_tui)"]
    F --> G
    
    subgraph EventLoop ["Event-Driven Render & Poll Loop"]
        G --> H["Poll background mpsc registry worker & draw only when needs_redraw"]
        H --> I{"is_wizard active?"}
        I -- Yes --> J["render_wizard + global render_active_modal"]
        I -- No --> K["render_header + optional render_status_bar + Step::{Theme|Preview|Apps|Apply} + render_footer + global render_active_modal"]
        
        J --> L["crossterm::event::poll(250ms idle / 80ms worker)"]
        K --> L
        
        L --> M{"Key (Press/Repeat) or Resize?"}
        M -- No --> G
        M -- Yes --> N["AppState::handle_key(KeyEvent)"]
        
        N --> O{"ActiveModal or View Action?"}
        O -- Modal --> P["Live preview / rollback (Esc) / commit (Enter) / Settings toggle"]
        O -- Navigation --> Q["Switch Step::{Theme,Preview,Apps,Apply} or ThemeControlRow"]
        O -- Apps --> R["Toggle app (Space/Enter), hook (x), update (u), remove (d)"]
        O -- Apply --> S["Execute Apply Batch (Render + Backup + Inject + Detached Hooks)"]
        O -- Quit --> T["Set is_running = false"]
        
        P & Q & R & S --> G
    end
    
    T --> U["Drop TerminalGuard -> Restore Terminal (Normal Screen, Leave Raw Mode)"]
    U --> V["Exit Ok(())"]
```

#### State Machine Layout (`AppState` & `ActiveModal`):
- **`current_step` (`Step`)**: 4 clean workspaces navigated with `Left`/`Right` (`h`/`l`) or direct `1`..`4` jumps:
  - `Step::Theme (0)` (`src/tui/views/theme.rs` & `src/tui/app/theme.rs`): Split into a focusable Controls card (`ThemeControlRow::{Mode, Source, Monitor, Seed, Variant, Contrast}` — where `Monitor` appears on multi-monitor setups and `Seed`/`Variant`/`Contrast` dynamically hide when a static preset is active) and an Active Palette card (8 core MD3 roles + 16 ANSI swatch strip, with `Seed` swatches in `Theme Controls`). Stacks vertically below `76` columns. Supports `r` for daemon wallpaper re-detection and lazy top-5 seed candidate extraction when an older cache has only 1 seed entry.
  - `Step::Preview (1)` (`src/tui/views/preview.rs`): Live terminal, Rust syntax-highlighted code, and UI button/chip mockup paired with a real-time **WCAG 2.1** contrast audit displaying exact ratios (`21.0:1`, `12.4:1`, etc.) and `[AAA]`/`[AA]`/`[AA-L]`/`[LOW]` badges. Pressing `Tab` toggles the right pane (`PreviewRightPane::{Contrast, AnsiTable}`) to the full 16-color ANSI HEX + RGB table.
  - `Step::Apps (2)` (`src/tui/views/programs.rs`, replacing legacy `Programs` + `Hooks`): Clean list of installed, local custom, and available `[↓]` registry applications paired with a dynamic Details card showing primary `output_path`/`target_config`, Block A `[[files]]`/`[[patches]]` extra targets, and reload hook status. `Space`/`Enter` toggles or installs, `x` toggles the focused app's reload hook, `u` updates registry rules, and `d`/`Delete` removes downloaded registry packages.
  - `Step::Apply (3)` (`src/tui/views/apply.rs`): Active theme summary (source, mode, variant/contrast, pending file writes with indented `extra_targets`, and enabled detached hooks). Pressing `Enter` commits changes to disk, updates `state.toml` (including `last_seed_candidates`), and launches enabled reload hooks in detached background threads (`spawn_reload_hook_detached()`).
- **Global `ActiveModal` Overlay Stack (`src/tui/views/modals.rs`)**: Rendered globally over **both** main workspaces and the First-Run Wizard (`views::render_active_modal(frame, total_area, &state)`):
  - `ActiveModal::SourcePicker(SourcePickerState)` & `ActiveModal::VariantPicker(VariantPickerState)`: Capture a `PalettePreviewSnapshot` on open. Navigating with `↑`/`↓` (`k`/`j`) live-previews the preset or Material 3 variant immediately across the UI; `Enter` commits and saves to `config.toml`; `Esc` restores the exact `PalettePreviewSnapshot` with **zero disk writes**.
  - `ActiveModal::ContrastInput(ContrastInputState)`: Opened from `Contrast` in `1. Theme` for direct numeric entry in `[-1.0, 1.0]`, with live validation and lossless `PalettePreviewSnapshot` rollback on `Esc`.
  - `ActiveModal::Settings(SettingsModalState)` (`s` / `F2`, `src/tui/app/settings_modal.rs`): Compact 8-row modal for non-duplicated system settings (`0..=7`: `Language`, `TUI Style` (`Expressive`/`Classic`), `Header Font`, `Holiday Effects`, `Display Server`, `Wallpaper Backend`, `Backups`, `Auto-update rules`) plus row `8` (`Run Initial Setup Wizard…`) to launch the full onboarding wizard when needed.
  - `ActiveModal::WallpaperInput(WallpaperInputState)`: Manual wallpaper path or HEX seed (`#385e72`, `0x...`, `abc`) prompt.
  - `ActiveModal::Confirm(ConfirmModalState)`: Registry install/update/remove confirmation modal (works over both `Step::Apps` and `WizardStep::Finish`; Yellow hooks default focus to **Cancel**).
  - `ActiveModal::Help` (`F1` / `?`): Scroll-free keyboard shortcuts reference overlay.
- **Global Chrome (`src/tui/mod.rs`)**:
  - **1-Line Status / Toast Bar (`render_status_bar`)**: Conditionally reserves 1 row directly beneath the header whenever `status_message` or `registry_notice` is active (`●` info, `✕` error, `▲` registry notice in `Expressive` style; `[ok]`, `[!]`, `⚠` in `Classic` style).
  - **80-Col Width-Budgeted Footer (`render_footer`)**: Priority-ordered contextual key hints that drop lower-priority items cleanly when terminal width shrinks so hints never wrap or clip awkwardly.
- **`is_wizard` & `wizard_step` (First-Run Setup Wizard)**: Reserved for initial onboarding (missing `config.toml`, `-i`/`--wizard`, or explicit launch from `Settings` row `8`): `WizardStep::{Language, Appearance, Environment (ServerAndBackend / Monitors), Programs, Finish}`.
- **`TerminalGuard` (RAII & Panic Safety)**: `TerminalGuard::new()` installs a process-wide panic hook scoped by `TERMINAL_ACTIVE` (`AtomicBool`) and `Drop` invokes `restore_terminal_best_effort()` on early returns or panics.
- **Unified TUI Interaction & Persistence Contract**:
  - **Immediate `save_config_target()`**: `Mode` and `Contrast` in `1. Theme`, confirmed `SourcePicker`/`VariantPicker`/`ContrastInput` selections, manual wallpaper file path entry, `r` wallpaper auto-detect, all 8 setting rows (`0..=7`) in `SettingsModal`, and registry install/remove commits persist to `config.toml` immediately.
  - **Persisted on `4. Apply` (`apply_theme()`)**: `Monitor` cycling (`primary_monitor`) and `3. Apps` program enable/disable toggles (`enabled_programs`) are persisted when applying the theme.
  - **Session-only in memory**: `3. Apps` reload hook toggle (`x`, `ProgramItem::hook_enabled`) affects the current session's apply batch without mutating `config.toml`.
  - **Lossless live-preview rollback**: Opening `SourcePicker` or `VariantPicker` snapshots palette/source/session state into `PalettePreviewSnapshot`; pressing `Esc` restores every field verbatim without touching `config.toml`.
  - **Session override isolation**: CLI preview flags (`--variant`, `--contrast`, `--preset`, `--no-backup`) live in session-only fields (`active_preset`, `active_preset_hash`, `session_scheme_variant`, `session_contrast_level`, `session_create_backups`) accessed via `effective_palette_options()` and `effective_create_backups()`. Explicitly confirming a new choice in TUI clears the corresponding session override and persists the new user choice to `config.toml`.
  - **Graceful preset fallback & Wizard preservation**: On TUI startup (`init_tui_palette_state`), a broken or missing `config.preset` sets `status_is_error = true` and falls back to wallpaper/default palette loading (whereas CLI `--preset <NAME>` fails fast with `Err`). In `complete_wizard_save()`, non-wallpaper changes preserve `config.preset` and `palette`, while changing wallpaper backend or manual path clears the preset and reloads the wallpaper.

---

### 3.3 Wallpaper Auto-Detection Concurrency & Session Context Priority

When `wallpaper_backend = "auto"` is configured (the default), Termonet leverages **concurrent worker threads** and **context-aware session prioritization** (`src/wallpaper/mod.rs`):

```mermaid
flowchart TD
    A["query_auto_monitors()"] --> B["Detect Active Desktop Environment (XDG_CURRENT_DESKTOP, HYPRLAND_INSTANCE_SIGNATURE, SWAYSOCK)"]
    
    B --> Par["std::thread::scope Concurrent Dispatch"]
    
    subgraph ParallelWorkers ["Concurrent Worker Threads"]
        Par --> W1["Thread 1: awww / swww query"]
        Par --> W2["Thread 2: hyprpaper socket IPC"]
        Par --> W3["Thread 3: combined swaybg + mpvpaper /proc scan"]
        Par --> W4["Thread 4: wpaperctl CLI & state symlinks"]
        Par --> W5["Thread 5: GNOME gsettings (if GNOME)"]
        Par --> W6["Thread 6: KDE Plasma appletsrc (if KDE)"]
    end
    
    W1 & W2 & W3 & W4 & W5 & W6 --> Join["Join Thread Results"]
    
    Join --> Prio{"Apply Context-Aware Priority Ordering"}
    
    Prio -- "GNOME Session" --> O_Gnome["Check order: [gnome, awww, hypr, swaybg, wpaperd, mpvpaper, kde]"]
    Prio -- "KDE Session" --> O_Kde["Check order: [kde, awww, hypr, swaybg, wpaperd, mpvpaper, gnome]"]
    Prio -- "Hyprland Session" --> O_Hypr["Check order: [awww, hypr, swaybg, wpaperd, mpvpaper]"]
    Prio -- "Sway Session" --> O_Sway["Check order: [awww, swaybg, wpaperd, hypr, mpvpaper]"]
    Prio -- "Generic / Other" --> O_Gen["Check order: [awww, hypr, swaybg, wpaperd, mpvpaper, gnome, kde]"]
    
    O_Gnome & O_Kde & O_Hypr & O_Sway & O_Gen --> Eval{"First valid candidate with existing file?"}
    
    Eval -- Found --> Res["Return validated wallpaper PathBuf"]
    Eval -- None --> X11["Fallback to X11 Managers: feh -> nitrogen"]
    
    X11 -- Found --> Res
    X11 -- None --> Err["Return TermonetError::WallpaperNotFound"]
```

---

### 3.4 Material Design 3 Quantization & Palette Derivation

The palette derivation engine transforms arbitrary raster images into fully coherent, WCAG-contrast-compliant Material Design 3 theme palettes:

```mermaid
flowchart LR
    Img["Raster (PNG/JPG/GIF/WebP)"] --> Dec["ImageReader::open & guess_format"]
    Dec --> Frame["Extract Frame 0 (if animated)"]
    Frame --> Scale["thumbnail(128, 128)"]
    Vid["Video (MP4/MKV/WebM/MOV/M4V)"] --> Demux["Streaming MP4/MKV demux + H.264/HEVC/VP9/AV1"]
    Demux --> Yuv["Direct YUV downsample (<= 256, zero 4K RGB)"]
    Yuv --> Scale
    Scale --> Pix["to_material_pixels (RGB chunks)"]
    Pix --> Quant["QuantizerCelebi::quantize"]
    Quant --> Score["Score::score (Dominant Seed Selection)"]
    Score --> Seed["RgbColor seed_color"]
    
    Seed --> Theme["ThemeBuilder::with_source(seed).variant(options.variant)"]
    Theme --> MLight["Light Scheme (19 MD3 roles)"]
    Theme --> MDark["Dark Scheme (19 MD3 roles)"]
    
    Seed --> HCT["HCT Color Space Tonal Mapping"]
    HCT --> TermDark["Dark Terminal ANSI 16 Palette"]
    HCT --> TermLight["Light Terminal ANSI 16 Palette"]
    
    MLight & MDark & TermDark & TermLight & Seed --> Pack["GeneratedPalette"]
```

Video decoding enforces safe bounds across every codec (`rav1d` muted logger + `frame_size_limit`, zero-copy HEVC plane reads, H.264 SPS bounds, and `catch_unwind` isolation around `rusty_vp9`).

#### Derived Palette Roles (`MaterialScheme`):
The `MaterialScheme` struct contains exactly **19 semantic color roles** derived via CAM16:
- **Primary Roles**: `primary`, `on_primary`, `primary_container`, `on_primary_container`.
- **Secondary Roles**: `secondary`, `on_secondary`, `secondary_container`, `on_secondary_container`.
- **Tertiary Roles**: `tertiary`, `on_tertiary`.
- **Functional / Error Roles**: `error`, `on_error`.
- **Surface & Background Roles**: `surface`, `on_surface`, `surface_variant`, `on_surface_variant`, `background`, `on_background`.
- **Outline Role**: `outline`.
- **Terminal 16 ANSI Palette (`TerminalPalette`)**: Derived from HCT tonal slices to ensure high readability and contrast in terminal applications:
  - Normal (0..7): Black, Red, Green, Yellow, Blue, Magenta, Cyan, White.
  - Bright (8..15): Bright Black (Gray), Bright Red, Bright Green, Bright Yellow, Bright Blue, Bright Magenta, Bright Cyan, Bright White.

#### Engine Options (`SchemeVariant` & `PaletteOptions` in `src/core/palette.rs`):
- **`SchemeVariant`**: Supports all 9 single-source Material 3 dynamic algorithms (`Content` *(default)*, `TonalSpot`, `Vibrant`, `Expressive`, `Fidelity`, `Monochrome`, `Neutral`, `Rainbow`, `FruitSalad`), parsed case-insensitively with `tonal_spot`/`fruit_salad` underscore aliases.
- **`PaletteOptions`**: Carries `(variant: SchemeVariant, contrast_level: f64)` with `validate_contrast()` enforcing finite values in `-1.0..=1.0`, normalizing `-0.0` to `0.0`, and providing `contrast_milli()` (`i32`) for deterministic cache comparison.
- **Byte-for-Byte Compatibility at `(Content, 0.0)`**: `from_seed_color_with_options()` omits `.contrast_level()` on `ThemeBuilder` when `contrast == 0.0` so MD3 scheme roles match `material-colors`' exact default.
- **ANSI 16 Harmonization, Chroma Profile & Contrast Floor (`src/core/palette.rs`)**:
  - `ansi_chroma_profile(variant, seed_chroma)` scales chroma per variant (`Monochrome`: `0.0`; `Neutral`: `8.0..=18.0`; `Content`/`TonalSpot`: `24.0..=44.0`; `Fidelity`: `22.0..=52.0`; `Vibrant`/`Expressive`/`Rainbow`/`FruitSalad`: `36.0..=62.0`).
  - `harmonize_ansi_hues(seed_hue, variant)` shifts the 6 semantic base hues (`[24.0, 142.0, 92.0, 258.0, 316.0, 200.0]`) gently toward `seed_hue` while enforcing `MIN_HUE_GAP = 32.0` degrees around the hue ring.
  - `hct_with_contrast_floor()` binary-searches HCT tone (upward on dark backgrounds, downward on light backgrounds) until each slot satisfies `target_ansi_contrast(contrast)` (`4.5..=7.0` for `contrast >= 0.0`, `3.0..=4.5` for `contrast < 0.0`, `+0.5 <= 7.5` for bright slots, `comment_floor` = `3.0 + contrast * 1.5` / `2.4`).
  - On light backgrounds, bright slots are intentionally deeper than normal slots (`normal_tone_light = (41.0 - contrast * 13.0).clamp(22.0, 54.0)`, `bright_tone_light = (normal_tone_light - 6.0).clamp(16.0, 48.0)`) so they remain legible instead of washed out.
- **Top-5 Wallpaper Seed Candidates (`extract_seed_candidates` & `from_image_path_with_candidates`)**: Under `#[cfg(feature = "images")]`, `GeneratedPalette::extract_seed_candidates()` runs `QuantizerCelebi::quantize` + `Score::score(..., Some(5), ...)` and returns up to 5 deduplicated `MaterialRgb` candidates with index `0` guaranteed to match `extract_best_seed()` (prioritizing the first vibrant candidate with `HCT chroma >= 25.0`). `from_image_path_with_candidates()` decodes an image in a single pass and returns `(GeneratedPalette, Vec<RgbColor>)` for TUI v2 seed cycling and `state.toml` caching.
- **Unconditional WCAG 2.1 Contrast Math (`src/core/color.rs`)**: Compiled unconditionally (even under `--no-default-features`), `RgbColor::relative_luminance()` uses a 256-entry `LazyLock` sRGB linearization LUT, and `contrast_ratio()` / `wcag_level()` / `WcagLevel::from_ratio()` compute W3C WCAG 2.1 scores in a single pass returning `WcagLevel::{Aaa (>= 7.0), Aa (>= 4.5), AaLarge (>= 3.0), Fail (< 3.0)}` with compact badges (`AAA`, `AA`, `AA-L`, `LOW`).

#### Built-In & Local Dual-Mode Presets (`src/core/presets.rs`):
- **13 Curated Dual-Mode Built-Ins**: `catppuccin` (Mocha/Latte; aliases `catppuccin-mocha`, `catppuccin-latte`, `mocha`, `latte`), `dracula` (Dracula/Alucard; `dracula-dark`, `alucard`), `everforest` (Dark/Light Medium; `everforest-dark`, `everforest-light`), `gruvbox` (Dark/Light Medium; `gruvbox-dark`, `gruvbox-light`), `kanagawa` (Wave/Lotus; `kanagawa-wave`, `kanagawa-lotus`), `midnight-spark` (New Year Midnight/Champagne; `midnight_spark`, `champagne`, `nye`), `nord` (Polar Night/Snow Storm; `nord-dark`, `nord-light`), `one-dark` (One Dark/One Light; `onedark`, `one_dark`, `one-light`), `rose-pine` (Main/Dawn; `rosepine`, `rose_pine`, `rose-pine-dawn`), `solarized` (Dark/Light; `solarized-dark`, `solarized-light`), `spruce-gold` (New Year Evergreen/Frosty Pine; `spruce`, `spruce_gold`, `evergreen-gold`, `new-year`), `tokyo-night` (Night/Day; `tokyonight`, `tokyo_night`, `tokyo-night-day`), and `winter-frost` (New Year Polar Frost/Snow Crystal; `frost`, `winter_frost`, `winter-frost-dark`, `winter-frost-light`). Each provides full `dark`, `light`, `terminal`, and `terminal_light` palettes with authentic tinted Material 3 containers and WCAG-verified ANSI contrast. Holiday presets stay available year-round and are promoted into a top seasonal section inside `SourcePicker` whenever their matching `HolidayId` is active (`src/core/holiday.rs`).
- **Local TOML Partial-Override Loader**: Scans `~/.config/termonet/presets/*.toml` (`AppPaths::presets_dir()`) with `version = 1` and `#[serde(deny_unknown_fields)]`. Derives a base `GeneratedPalette` from `seed` (plus optional `variant`/`contrast`), then applies optional partial overrides in `[dark]`, `[light]`, `[terminal]`, and `[terminal_light]` (syncing terminal `background`/`foreground`/`cursor` when scheme roles are overridden). Local files take precedence over built-in presets of the same canonical ID. `list_resolved_presets_from()` loads and resolves all presets in a single pass so opening `SourcePicker` never parses local TOML files twice.
- **Validation & Content Fingerprinting**: `validate_preset_name()` normalizes ASCII lowercase, caps length at 64, reserves `"none"`/`"off"` for clearing, and rejects path traversal (`/`, `\`, `..`) and characters outside `[a-z0-9_-]`. Cache fingerprints use `"builtin:<id>:v2"` for built-ins and FNV-1a 64-bit raw-byte hashing (`"local:<id>:<fnv1a:016x>"`) for local files so any edit immediately invalidates `state.toml`.

---

### 3.5 Template Rendering, Master Backup & Marker Injection

Termonet avoids destructive configuration overwrites through pre-flight containment checks, lazy MiniJinja rendering (`PaletteContextObject` exposing `is_dark` and `mode` alongside `active`, `theme`, `dark`, `light`, `terminal`, `terminal_dark`, `terminal_light`, and `seed_color`), atomic writes, and structured config patching:

```mermaid
flowchart TD
    Rule["ProgramRule (primary, [[files]], [[patches]])"] --> PreFlight["validate() + PathSafetyContext pre-flight on all active paths"]
    PreFlight --> Primary{"Has primary template + output_path?"}
    Primary -- Yes --> WriteOut["Render MiniJinja (is_dark/mode) -> safe_write(output_path) + inject_target_import"]
    Primary -- No --> FilesLoop
    WriteOut --> FilesLoop["Iterate [[files]] where when.matches(is_dark)"]
    FilesLoop --> FileWrite["WriteMode::Overwrite | CreateIfMissing -> render template/content -> safe_write + optional import"]
    FileWrite --> PatchesLoop["Iterate [[patches]] where when.matches(is_dark)"]
    PatchesLoop --> PatchFmt{"PatchFormat?"}
    PatchFmt -- "ini" --> Ini["patch_ini: preserve comments/spacing, .original backup, safe_write"]
    PatchFmt -- "json" --> Json["patch_json: strip JSONC comments + serde_json check, deep-merge TextEdit, .original backup"]
    PatchFmt -- "marker_block" --> Marker["patch_marker: CommentStyle::begin/end_marker_for, #! shebang-safe, .original backup"]
    Ini & Json & Marker --> Done["Complete"]
```

#### Multi-File & Structured Patch Pipeline (`src/template/rules/`):
- **Pre-Flight Safety (`PathSafetyContext`)**: `apply_from_templates_dir_in_batch()` resolves canonicalized `$HOME` and `templates_dir` once per batch, then checks every active destination (primary, `[[files]]`, and `[[patches]]`) before mutating a single byte on disk.
- **Additional File Targets (`[[files]]`)**: Each `RuleFileTarget` renders either an external `template` or inline `content`, gated by `ThemeCondition` (`always`, `dark`, `light`) and `WriteMode` (`overwrite` or `create_if_missing`, checking `symlink_metadata()` to skip existing files without clobbering user customizations), with optional `target_config` + `import_line` injection.
- **INI Patcher (`patch_ini.rs`)**: Performs line-preserving updates inside an optional `[section]` (`[patches.set]`), preserving comments, blank lines, unrelated keys, `=` spacing, and CRLF/LF line endings. Inserts missing sections/keys cleanly, respects `create_if_missing`, creates `<file>.original` when `create_backups = true`, and skips `safe_write()` when `Cow::Borrowed` indicates byte-identity.
- **JSON / JSONC Patcher (`patch_json.rs`)**: Validates syntax via `strip_jsonc_to_json()` (`//`, `/* ... */`, trailing commas) and `serde_json`, renders string leaves through MiniJinja, treats all keys as literal JSON object keys (never splitting dotted keys) while recursively deep-merging nested TOML tables (`toml::Value::Table`) into nested JSON objects, and applies surgical byte-span `TextEdit` replacements directly to the original buffer—preserving comments, key order, and indentation while creating `.original` before first mutation.
- **Marker Block Patcher (`patch_marker.rs`)**: Wraps rendered multi-line `template` or inline `content` in `CommentStyle::begin_marker_for(label)` / `end_marker_for(label)` (`marker_id` defaults to `"termonet colors"`, allowing `[a-zA-Z0-9 _-]` from 1 to 48 chars). Preserves `#!` shebangs at line 0 for `ImportPosition::Top`, creates `.original` backups when enabled, and skips no-op writes.

---

## 4. Deep Dive: Wallpaper Detection & Multi-Monitor Resolution Subsystem

The wallpaper discovery subsystem (`src/wallpaper/`) is the most platform-sensitive and complex component of Termonet due to the extreme fragmentation of Linux display servers, Wayland compositors, desktop environments, and standalone wallpaper daemons.

### 4.1 The `WallpaperProvider` Trait Contract

All backend integrations implement the `WallpaperProvider` trait (`src/wallpaper/provider/mod.rs`):

```rust
pub trait WallpaperProvider: Send + Sync {
    /// Unique provider identifier (e.g. "awww", "hyprpaper", "gnome", "kde").
    fn id(&self) -> &'static str;

    /// Human-readable display label for TUI and diagnostics.
    fn display_name(&self) -> &'static str;

    /// Fast, non-blocking check whether this provider's service, socket, or binary exists.
    fn is_available(&self) -> bool;

    /// Queries the provider and returns active monitors mapped to validated wallpaper file paths.
    fn query(&self) -> Result<MonitorWallpapers>;

    /// Executes an in-depth diagnostic query for `--debug-wallpaper` reporting.
    fn query_diagnostic(&self) -> ProviderDiagnostic;
}
```

The provider registry is exposed via `all_providers() -> Vec<Box<dyn WallpaperProvider>>`, returning all registered integrations in priority order. `get_wallpaper_monitors()` dispatches all backends through the unified `provider::*Provider.query()` path, and `awww`, `hyprpaper`, `wpaperd`, and `gnome` share internal `query_*_detailed()` helpers returning `DetailedQueryResult` so `query()` and `query_diagnostic()` execute identical validation logic (`retain_existing`). `mpvpaper` and X11 (`feh`/`nitrogen`) share `tokenize_shell_words()` from `src/wallpaper/path.rs`, and `awww` resolves its runtime socket via `runtime_dir_or_fallback()`.

---

### 4.2 Backend Implementations & Query Mechanics

#### 1. `awww` / `swww` Daemon (`src/wallpaper/wayland/mod.rs`)
- **Query Strategy**:
  1. CLI query with `--all` flag: executes `awww query --all` (captures custom and default namespaces).
  2. Fallback CLI: executes `swww query`.
  3. Disk cache inspection: If runtime socket exists (`$XDG_RUNTIME_DIR/awww.sock` or `swww.sock`), scans `~/.cache/awww/` and `~/.cache/swww/` for output state files.
- **Parsing Mechanics**:
  - Handles multi-monitor strings such as `DP-1: 2560x1440, scale: 1, currently displaying: /path/to/img.png` and lines with filter prefixes like `currently displaying: crop:center Lanczos3 /path/to/img.png`.
  - Rejects solid color layers (e.g. `currently displaying: color: 000000`).
  - Distinguishes namespaces: lines starting with `: DP-1` belong to the default namespace; prefixed namespaces (e.g. `overlay: DP-1`) are segregated.

#### 2. `hyprpaper` Daemon (`src/wallpaper/wayland/mod.rs`)
- **Query Strategy**:
  1. **Direct UNIX Domain Socket IPC**:
     - Connects directly to `$XDG_RUNTIME_DIR/hypr/$HYPRLAND_INSTANCE_SIGNATURE/.hyprpaper.sock`.
     - Sets strict 150 ms initial read/write timeouts (`set_read_timeout`, `set_write_timeout`) and switches to a 25 ms follow-up drain timeout after the first newline so multi-monitor responses complete without hanging if the daemon keeps the socket open.
     - Transmits `listactive\n` and parses the socket response.
  2. **CLI Fallback**: Executes `hyprctl hyprpaper listactive`.
  3. **Static Config Fallback**: If the daemon is temporarily offline, parses `~/.config/hypr/hyprpaper.conf`.
- **Parsing Mechanics**:
  - Output formats: `DP-1 = /path/to/wall.png`, `eDP-1 = /path/to/wall.png (scale: 1.0)`, or single-line `/path/to/wall.png`.
  - Config parser supports both legacy syntax (`wallpaper = DP-1,/path/to/wall.png` or `wallpaper = ,/path/to/wall.png`) and modern block syntax:
    ```ini
    wallpaper {
        monitor = DP-1
        path = /path/to/wall.png
    }
    ```
  - Discards `preload = ...` statements and `#` inline comments.

#### 3. `swaybg` & 5. `mpvpaper` Combined `/proc` Scan (`src/wallpaper/wayland/mod.rs`)
- **Single-Pass Optimization**: In `auto` mode, `query_swaybg_and_mpvpaper()` scans `/proc/[0-9]*/` once (matching UID and checking `/proc/<pid>/comm`), collecting candidates for both `swaybg` and `mpvpaper` without traversing `/proc` twice.
- **`swaybg`**: Because `swaybg` does not expose an IPC socket or query command, Termonet extracts `-i` / `--image` and `-o` / `--output` from `cmdline`, assigning omitted outputs to `"default"`.

#### 4. `wpaperd` Daemon (`src/wallpaper/wayland/mod.rs`)
- **Query Strategy**:
  - Invokes CLI tool `wpaperctl all-wallpapers` and parses output formatted as `<monitor>: <path>`.
  - Fallback: Inspects state directory symlinks in `$XDG_STATE_HOME/wpaperd/wallpapers`, `~/.local/state/wpaperd/wallpapers`, and `~/.cache/wpaperd` to resolve active monitor wallpaper paths.

#### 5. `mpvpaper` Daemon (`src/wallpaper/wayland/mpvpaper.rs`)
- **Query Strategy**:
  - Scans `/proc/[0-9]*/` (UID match + 16-byte `/proc/<pid>/comm` check, ascending PID order) and parses `cmdline` with GNU `getopt_long` permutation (`hdvfpsa:n:l:o:Z:` and long flags anywhere before `--`).
  - Expands `*` / `ALL` / `all` outputs to `"default"` and splits space-separated output names; resolves relative/`~` paths against `/proc/<pid>/cwd`.
  - Queries live `input-ipc-server` Unix sockets (from `-o` / `--mpv-options`) using `{"command":["get_property","path"],"request_id":1}\n` within a `150 ms` / `64 KiB` budget while skipping async `{"event":...}` lines, falling back to `/proc/<pid>/fd` (descending numeric fd scan, max `4096`) when target is a directory or `.m3u`/`.m3u8`/`.pls` playlist. Ignores network/virtual URIs (`https://`, `ytdl://`, `-`) cleanly.

#### 6. GNOME Desktop Environment (`src/wallpaper/de.rs`)
- **Query Strategy**:
  1. **Option Check**: Runs `gsettings get org.gnome.desktop.background picture-options`. If set to `'none'`, wallpaper rendering is disabled and an error is returned immediately.
  2. **Theme Detection**: Runs `gsettings get org.gnome.desktop.interface color-scheme` to detect if dark mode is active (`prefer-dark`).
  3. **Key Query**:
     - If dark mode: queries `picture-uri-dark` first; if empty or file does not exist, falls back to `picture-uri`.
     - If light mode: queries `picture-uri` first; falls back to `picture-uri-dark`.
- **Unified Detailed Query**: `query_gnome_detailed()` runs `gsettings list-recursively org.gnome.desktop.background` and `color-scheme` concurrently across 2 threads so both `query()` and `query_diagnostic()` share the exact same fast path.

#### 7. KDE Plasma Desktop Environment (`src/wallpaper/de.rs`)
- **Query Strategy**:
  1. **Configuration Parsing**:
     - Inspects `kde_config_candidates()` (`$XDG_CONFIG_HOME/plasma-org.kde.plasma.desktop-appletsrc` and `~/.config/plasma-org.kde.plasma.desktop-appletsrc`), shared between `KdeProvider::is_available()` and `query_kde()`.
     - Parses desktop containment sections via `parse_kde_containments(&content)`: filters out panels, widgets, and disabled screens, and extracts configured image paths across desktop containments (including Plasma Folder View).
  2. **KDE Theme Package Resolution (`resolve_kde_theme_package`)**:
     - If the configured path points to a directory rather than an image file (standard for KDE wallpaper theme packages), Termonet inspects `contents/images/`.
     - Contextually selects dark vs light variant based on `is_system_dark()`.
     - Analyzes resolution filenames (e.g. `3840x2160.png`, `2560x1440.jpg`, `1920x1080.png`) and automatically picks the image with the highest pixel area.
  3. Validates that the resolved candidate is a regular file on disk and maps it to the respective monitor.

#### 8. X11 Tools (`feh` and `nitrogen`) (`src/wallpaper/provider/mod.rs`)
- **`feh`**: Parses the shell script at `~/.fehbg` for `feh --bg-scale /path/to/image`.
- **`nitrogen`**: Parses INI configuration at `~/.config/nitrogen/bg-saved.cfg` for `file=/path/to/image` under monitor headers (`[xin_0]`, `[xin_1]`).

---

### 4.3 Multi-Monitor Arbitration & Deduplication

In multi-monitor setups, monitors often display different wallpapers. Termonet encapsulates multi-monitor state in `MonitorWallpapers`:

```rust
pub struct MonitorWallpapers {
    pub outputs: HashMap<String, PathBuf>,
}

impl MonitorWallpapers {
    pub fn new() -> Self;
    pub fn single(path: PathBuf) -> Self;
    pub fn resolve_primary(&self, primary_monitor: Option<&str>) -> Option<PathBuf>;
    pub fn has_divergent_wallpapers(&self) -> bool;
    pub fn sorted_outputs(&self) -> Vec<(String, PathBuf)>;
}
```

#### Deterministic Resolution Algorithm (`MonitorWallpapers::resolve_primary`):
The resolution algorithm follows a deterministic 4-stage policy:

```mermaid
flowchart TD
    A["MonitorWallpapers with N outputs"] --> B{"All monitors share identical wallpaper path?"}
    B -- Yes --> C["Return common PathBuf"]
    B -- No --> D{"primary_monitor specified in config.toml?"}
    
    D -- Yes --> E{"outputs.get(primary_monitor) exists?"}
    E -- Yes --> F["Return primary monitor's PathBuf"]
    E -- No --> G["Check for generic 'default' key"]
    D -- No --> G
    
    G --> H{"outputs.get('default') exists?"}
    H -- Yes --> I["Return 'default' PathBuf"]
    H -- No --> J["Alphabetical Fallback: sort keys and take first active monitor"]
```

#### Multi-Monitor Helpers & UI Integration:
1. **`has_divergent_wallpapers(&self) -> bool`**: Returns `true` only if `outputs.len() > 1` and at least two monitors report different wallpaper file paths. If all monitors display the same image, returns `false` to avoid spurious prompts.
2. **`sorted_outputs(&self) -> Vec<(String, PathBuf)>`**: Returns `(monitor_name, path)` pairs deterministically sorted alphabetically by monitor name.
3. **`get_wallpaper_monitors(backend, manual_path)`**: Queries backends directly, returning `Result<MonitorWallpapers>` without collapsing into a single primary path upfront.
4. **First-Run Wizard Contextual Step 3.1 (`EnvSubStep::Monitors`)**: When advancing from `WizardStep::Environment`, Termonet probes the selected backend via `get_wallpaper_monitors`. If divergent wallpapers are detected, it enters `EnvSubStep::Monitors` (Step 3.1) showing a radio list of discovered screens and paths to configure `primary_monitor`. If no divergence exists or the daemon query fails, it advances smoothly to Step 4 (Programs).
5. **Main TUI Live Display Cycling (`[Tab]` / `[m]`)**: On Step 1 (`1. Theme`), when divergent monitors are active, a `Monitor` row with active display pills `[● DP-1]  [○ HDMI-A-1]` appears in `Theme Controls`. Pressing `Tab` or `m` cycles through active displays, immediately updating the palette in memory. The selection is saved when the theme is applied in Step 4.

---

### 4.4 Path Sanitization & Security Pipeline

Wallpaper paths retrieved from daemons or user inputs are untrusted and frequently malformed. The sanitization pipeline (`src/wallpaper/path.rs`) runs every candidate through 8 consecutive security and normalization filters:

```mermaid
flowchart TD
    In["Raw Candidate String"] --> F1["1. Trim surrounding quotes (' or \") and whitespace"]
    F1 --> F2["2. Strip 'file://' URI scheme prefix"]
    F2 --> F3["3. Strip trailing tags in parens: (scale: 1.0), (mode: fill)"]
    F3 --> F4["4. Percent-Decode: %20 -> space, %D0%BF%D1%80... -> UTF-8 Cyrillic"]
    F4 --> F5["5. Strip crop flags: 'crop:center Lanczos3 /path' -> '/path'"]
    F5 --> F6["6. Reject solid color strings: 'color: 000000', '#1a2b3c', '0x...'"]
    F6 --> F7["7. Expand environment variables ($HOME, ${HOME}) and tilde (~)"]
    F7 --> F8["8. Filesystem Validation: path.exists() && path.is_file()"]
    F8 --> Out["Validated PathBuf or None"]
```

#### Sanitization Features:
- **Filename Parenthesis Preservation**: Filenames containing parentheses (e.g. `wallpaper (1).png` or `wall (copy).jpg`) are preserved; only trailing geometry tags starting with keywords (e.g. `scale:`, `fit:`, `mode:`) are stripped.
- **Full UTF-8 Multibyte Support**: Custom percent decoder parses byte triplets without allocating external regex engines, handling Cyrillic, Asian, and special characters.
- **Physical Disk Existence**: Candidates that do not physically exist on disk as regular files are discarded.

---

### 4.5 Diagnostics Framework (`--debug-wallpaper`)

Running `termonet --debug-wallpaper` triggers `run_all_diagnostics()` across every registered provider. It outputs a formatted diagnostic report for troubleshooting:

```text
==============================================================================
                        Termonet Wallpaper Diagnostics
==============================================================================

Desktop Environment: Hyprland
Session Type:        wayland
------------------------------------------------------------------------------
[awww / swww]  [OK] ACTIVE & DETECTED
  Output / State:
    Command 'awww query --all':
      DP-1: 2560x1440, scale: 1, currently displaying: /home/user/Pictures/nature.png
  Active Monitors:
    • DP-1 => /home/user/Pictures/nature.png

[hyprpaper]  [WAIT] AVAILABLE (Daemon/binary present, no active wallpaper)

[swaybg]  [OFF] NOT FOUND / INACTIVE
```

---

## 5. Configuration & Persistence Architecture

### 5.1 XDG Path Management (`AppPaths`)

Termonet adheres strictly to the FreeDesktop XDG Base Directory Specification via `src/config/paths.rs`:

| Directory / File | Standard Linux Location | Purpose |
| :--- | :--- | :--- |
| **Config Directory** | `~/.config/termonet/` | Base directory for user configuration and overrides |
| **Config File** | `~/.config/termonet/config.toml` | Main user configuration (Schema v7) |
| **Presets Directory** | `~/.config/termonet/presets/` | Custom local dual-mode TOML color presets (`AppPaths::presets_dir()`) |
| **Repos Directory** | `~/.config/termonet/repos/` | Repository source definitions (`official.toml` + custom `*.toml`) |
| **Templates Directory** | `~/.config/termonet/templates/` | Installed or custom MiniJinja templates (`*.tmpl`) |
| **Rules Directory** | `~/.config/termonet/rules/` | Installed or custom program rules (`*.toml`) |
| **State Directory** | `~/.local/state/termonet/` | Runtime state and cache directory |
| **Registry Cache** | `~/.local/state/termonet/registry_cache/` | Cached `registry.toml` indexes per enabled repository |
| **Installed Manifest** | `~/.local/state/termonet/installed.toml` | Tracks registry-managed rules, versions, origin repo, and SHA-256 |
| **State Cache File** | `~/.local/state/termonet/state.toml` | Tracks last processed wallpaper, config fingerprint, and `last_registry_sync_at` |

#### Tilde Expansion (`AppPaths::expand_tilde`):
Paths starting with `~/` or bare `~` are expanded against the user's `$HOME` environment variable. Absolute paths (`/usr/...`) and relative paths are preserved without modification.

---

### 5.2 Configuration Schema Versioning & Migrations

Configuration persistence is managed in `src/config/settings/mod.rs` (with TOML rendering in `toml.rs`) under schema version:

```rust
const CONFIG_SCHEMA_VERSION: u32 = 7;
```

#### Configuration Structure (`AppConfig`):
```rust
pub struct AppConfig {
    pub language: Language,                      // "ru" | "en"
    pub tui_theme: TuiTheme,                     // "dark" | "light" | "system"
    pub tui_style: TuiStyle,                     // "expressive" | "classic"
    pub font_mode: FontMode,                     // "pixel" | "standard"
    pub holiday_mode: HolidayMode,               // "auto" | "off" | "new-year" (env: TERMONET_HOLIDAY)
    pub display_server: DisplayServer,           // "wayland" | "x11"
    pub wallpaper_backend: WallpaperBackend,     // "auto" | "swww" | "hyprpaper" | ...
    pub primary_monitor: Option<String>,         // e.g. Some("eDP-1")
    pub enabled_programs: Vec<String>,           // Installed IDs enabled by user (default: [])
    pub manual_wallpaper_path: Option<String>,   // Path override if backend = "manual"
    pub create_backups: bool,                    // true creates .original and .bak
    pub auto_update_rules: bool,                 // true checks registry every 7 days (default: true)
    pub scheme_variant: SchemeVariant,           // "content" | "tonal-spot" | "vibrant" | ... (default: Content)
    pub contrast_level: f64,                     // -1.0..=1.0 (default: 0.0)
    pub preset: Option<String>,                  // Optional static preset ID (default: None)
}
```

#### Validation & Automatic Migration:
- `AppConfig::validate()` runs on `load_from_path()` to enforce `contrast_level` in `-1.0..=1.0` (normalizing `-0.0` to `0.0`) and validate/normalize `preset` (empty strings or `"none"`/`"off"` normalize to `None`; invalid/traversal IDs return `TermonetError::Config`).
- When an outdated Termonet header schema (`Schema Version: N` with `N < 7`, covering v1..v6 -> v7) or missing configuration file is encountered, Termonet automatically upgrades to Schema v7 while preserving existing `enabled_programs` and settings (defaulting `tui_style` to `"expressive"` and `holiday_mode` to `"auto"`).
- Minimal custom user configs without the `# Termonet Configuration` header are left untouched (`needs_migration()` returns `false`).

#### Schema Stability Invariant Across Feature Flags:
- `AppConfig` and every configuration enum (`Language`, `TuiTheme`, `TuiStyle`, `FontMode`, `HolidayMode`, `DisplayServer`, `WallpaperBackend`, `SchemeVariant`) are **unconditionally compiled** regardless of active Cargo features.
- A `~/.config/termonet/config.toml` referencing any backend (e.g. `wallpaper_backend = "swww"`, `"kde"`, or `"feh"`) must always parse and serialize cleanly even under `--no-default-features`.
- Compile-time feature filtering happens solely in `DisplayServer::supported_backends(&self)` (using `cfg!(feature = ...)`) for UI/wizard choices and in `is_system_dark()` (probing `gsettings` / `dbus-send` only under `#[cfg(all(feature = "de", target_os = "linux"))]`, defaulting to `true` when `de` is disabled).

---

### 5.3 Cache & State Invalidation (`state.toml`)

The state caching layer (`src/config/state.rs`) prevents redundant processing:

```toml
# ~/.local/state/termonet/state.toml
last_wallpaper_path = "/home/user/Pictures/wallpaper.png"
last_wallpaper_hash = "123456:1730000000000000000:98765"
last_seed_color = "#385e72"
last_is_dark = true
last_config_fingerprint = "0123456789abcdef"
last_scheme_variant = "content"
last_contrast_level = 0.0
last_seed_candidates = ["#385e72", "#6a8a9c", "#2d4c5c"]
# In preset mode (CacheSource::Preset), wallpaper/engine fields are cleared and these are persisted:
# last_preset = "catppuccin"
# last_preset_fingerprint = "builtin:catppuccin:v2"
```

#### Validation Logic (`AppStateCache::is_up_to_date_with_options`):
1. **Strict Fingerprint, Source & Engine Check**:
   - `CacheSource::Wallpaper(path)`: requires matching `last_wallpaper_path` (direct or via `fs::canonicalize()`), a valid `last_wallpaper_hash` matching `(len:mtime_nanos:ino)`, and matching `last_scheme_variant` + `last_contrast_level` (via milli-unit comparison).
   - `CacheSource::Color(rgb)`: requires matching `last_seed_color` plus `last_scheme_variant` and `last_contrast_level` (and no active `last_preset`).
   - `CacheSource::Preset { name, fingerprint }`: requires matching `last_preset` and `last_preset_fingerprint` (`builtin:<id>:v2` or `local:<id>:<fnv1a>`), so editing a local preset TOML file automatically invalidates the cache.
2. **Theme & Config Fingerprint Match**: Verifies both `last_is_dark == is_dark` and `last_config_fingerprint == config_fingerprint` (derived from `enabled_programs`, rules, and templates so modifying rules or target selection invalidates cached state).
3. **Bypass Flag**: The `-f` / `--force` CLI flag bypasses all cache checks.

---

## 6. Core Invariants & Safety Contracts

Every modification to the Termonet codebase must preserve these 8 core invariants:

### 1. The Zero-Panic Invariant
- **Rule**: Production code must **never** call `.unwrap()`, `.expect()`, `panic!()`, `todo!()`, or `unimplemented!()`.
- **Enforcement**: All fallible operations return `crate::error::Result<T>`. Errors are converted into `TermonetError` via `?` or explicit mapping. Production non-test code contains exactly 0 calls to `.unwrap()` and `.expect()` across the entire codebase. `[profile.release]` uses `panic = "unwind"` so `std::panic::catch_unwind` safely isolates potential third-party `rusty_vp9` decoder panics on malformed video bitstreams. Unhandled errors display user-friendly contextual messages rather than stack traces.

### 2. Master Backup Immutability (`.original`)
- **Rule**: When `create_backups = true`, the initial modification of any user dotfile creates `<filename>.original`.
- **Contract**: `<filename>.original` is created **only once** (if it does not already exist). It is **never overwritten** on subsequent runs. This guarantees that the user can always restore their pristine configuration even after months of theme changes.

### 3. Marker Block Isolation
- **Rule**: Injected imports in user configuration files must strictly reside between the begin and end markers:
  ```
  # >>> termonet colors >>>
  include colors-termonet.conf
  # <<< termonet colors <<<
  ```
- **Contract**: Content outside of these markers must never be touched, reordered, or deleted.

### 4. Safe Atomic File Operations & Target Path Policy
- **Rule**: File writes must be atomic, collision-safe, and constrained to safe user configuration locations.
- **Contract**: `atomic_write_bytes()` creates temporary files exclusively (`O_CREAT | O_EXCL`), applies original POSIX permissions prior to writing, calls `sync_all()` + atomic `rename()`, and uses an RAII cleanup guard on failure. `ensure_master_backup()` uses atomic `O_CREAT | O_EXCL` temp staging + `hard_link`/`rename` to avoid TOCTOU races, and advisory file locking is centralized in `acquire_advisory_lock_with_timeout()` (`src/template/backup.rs`). `safe_write()` resolves symlinks via `fs::symlink_metadata()` + `fs::canonicalize()` (refusing dangling symlinks and directories) so symlinks themselves are never overwritten, skips writes when content matches byte-for-byte, and `PathSafetyContext::check_target_path()` enforces path safety across every active destination (primary, `[[files]]`, and `[[patches]]`) before any write occurs—confining writes inside `$HOME` while blocking sensitive files/dirs such as `~/.ssh`, `~/.gnupg`, shell profiles, autostart, systemd, and Termonet's own config/state. Structured `[[patches]]` (`ini`, `json`, `marker_block`) likewise invoke `ensure_master_backup()` prior to first mutation when `create_backups = true`.

### 5. Path Sanitization & Validation
- **Rule**: No wallpaper path from external daemons or user input may be passed to the image processing engine without full sanitization.
- **Contract**: All paths must pass through `clean_wallpaper_path()` / `validate_wallpaper_path()` (quote removal, byte-level percent-decoding preserving non-UTF-8 Unix paths via `OsString::from_vec`, URL stripping, `$HOME` / strict `~/` expansion, and physical disk verification) before being returned by providers. Non-existent files must be filtered out or return `TermonetError::WallpaperNotFound`.

### 6. Subprocess Decoupling & Non-Blocking IPC
- **Rule**: Probing external daemons, sockets, or reload hooks must never stall or hang the application.
- **Contract**: UNIX domain sockets enforce strict `150 ms` I/O timeouts (with a `25 ms` follow-up drain after newline to capture multi-monitor lines without waiting for EOF on persistent sockets). Subprocesses (`sh -c`, `gsettings`, `dbus-send`, wallpaper CLI queries) run via `src/process.rs` with bounded stdout/stderr caps (`1 MiB`), strict timeouts (`1.5s` for wallpaper/DE queries, `2s` for reload hooks), isolated process groups (`process_group(0)`), `EAGAIN`-safe pre-spawn thread handoff, and safe `libc::kill(-pgid, SIGKILL)` reaping without post-`wait()` PID reuse. TUI background hooks use a bounded 16-slot worker cap, and TUI registry network operations execute on background `std::thread` workers reporting over `mpsc::Receiver`.

### 7. Registry Transport, Pre-Flight Integrity & Universal Install Guard
- **Rule**: No remote repository asset or external rule hook may execute arbitrary payloads or corrupt local state.
- **Contract**:
  - **Transport & SSRF Bounds**: Remote repositories require case-insensitive HTTPS (`https_only(true)`). Plaintext HTTP is allowed solely for loopback hosts (`localhost`, `127.0.0.1`, `[::1]` with port `> 0`) via `is_allowed_local_http()` (rejecting `@` userinfo bypasses). Redirects are validated manually up to 3 hops (preventing HTTPS-to-HTTP downgrades). Payloads are capped at `2 MiB` (`registry.toml`) and `512 KiB` (assets), reject empty/whitespace bodies, enforce 5s connect / 10s read / 30s overall timeouts, parallelize multi-repo `sync_indexes` and multi-asset `prepare_install` fetches via `std::thread::scope` (capped at `6` concurrent HTTP requests reusing the thread-safe `ureq::Agent`), and redact userinfo/queries/fragments in errors (`sanitize_url_for_error`).
  - **Identifier & Path Sanitization**: All program IDs, rule IDs, and file references pass `validate_program_id()`, `sanitize_relative_repo_path()`, and `sanitize_single_filename()` (rejecting empty names, `.`, `..`, `/`, `\`, NUL, `%`, `?`, `#`, and control characters).
  - **Registry v2 (`schema_version` 1 | 2) & Pre-Flight Integrity**: `RegistryManifest` accepts `schema_version` `1` (requiring top-level `template` and `template_sha256`) and `2` (allowing optional primary template and `extra_templates: Vec<RegistryTemplateAsset>`). `prepare_install()` verifies `min_termonet_version`, downloads all assets into memory, verifies case-insensitive `sha256_hex()` digests, ensures every template referenced by `referenced_extra_template_names()` is declared by the package, validates MiniJinja syntax in `SemiStrict` mode (including inline `content` and `patch.set` leaves via `validate_toml_value_jinja()`), checks `PathSafetyContext` across all primary, `[[files]]`, and `[[patches]]` paths, and classifies `reload_cmd` via `classify_reload_cmd()` (unwrapping Linux wrappers `nice`, `ionice`, `timeout`, `setsid`, `stdbuf`, `chrt`) — hard-blocking `HookTrustLevel::Red` commands globally.
  - **Concurrency, Cross-Package Ownership & Multi-File Rollback**: Mutations to `installed.toml` and `state.toml` serialize on `.toml.lock` `flock` sidecars (`5s` timeout); corrupt `installed.toml` fails explicitly instead of resetting to default. `commit_install()` enforces exclusive ownership of every local filename under `templates/` across all installed packages (preventing cross-package collisions), prunes obsolete templates from older versions of the same package, and maintains a multi-file rollback journal restoring rules, templates, `extra_templates`, and `installed.toml` on any write/manifest failure (`remove_program()` uses the same multi-file rollback semantics).
  - **Universal Install Guard & Visual Yellow Warnings**: CLI (`--install` with `PreviewFileTarget`/`PreviewPatchTarget`, `--update-rules` reporting `skipped_hook_changed`), TUI `Step::Apps` (Details card in `views/programs.rs` and v2 modals), `Step::Apply` (`extra_targets`), and `WizardStep::Finish` display explicit `output_path`, `target_config`, extra files/patches, `reload_cmd`, and conflict warnings; non-standard `HookTrustLevel::Yellow` hooks and modified/`skipped_hook_changed` updates default TUI modal focus to **Cancel**.

### 8. Configuration Schema & Feature-Matrix Stability
- **Rule**: Toggling any subset of Cargo `[features]` must never break `config.toml` / `state.toml` compatibility or cause silent misbehavior.
- **Contract**: `AppConfig` and all config enums remain unconditionally compiled under `--no-default-features`. Invoking a disabled CLI flag (`-i`, `-w`, `--install`, `--debug-wallpaper`, etc.) or disabled `WallpaperBackend` returns an explicit contextual `TermonetError::Config` / `TermonetError::WallpaperNotFound` naming the required Cargo feature, while `--version` reports exact `+`/`-` states for all 8 flags.

---

## 7. Agent Extension & Modification Playbook

This playbook provides step-by-step implementation instructions for common agent tasks.

---

### 7.1 Adding a New Wallpaper Backend Provider

**Objective**: Integrate a new wallpaper manager (e.g. a hypothetical `mybg` daemon).

#### Steps:
1. **Define the Provider Struct**:
   In `src/wallpaper/provider/mod.rs` (using the internal `which()` `PATH` helper) or `src/wallpaper/wayland/mod.rs` (checking runtime socket/binary via `PATH` lookup without spawning `Command::new("which")`), share a `query_mybg_detailed()` helper between `query()` and `query_diagnostic()`:
   ```rust
   use crate::wallpaper::provider::{DetailedQueryResult, WallpaperProvider, ProviderDiagnostic, which};
   use crate::wallpaper::monitor::MonitorWallpapers;
   use crate::error::Result;

   pub struct MybgProvider;

   impl WallpaperProvider for MybgProvider {
       fn id(&self) -> &'static str { "mybg" }
       fn display_name(&self) -> &'static str { "mybg" }
       fn is_available(&self) -> bool {
           which("mybg") // pure-Rust PATH lookup in src/wallpaper/provider/mod.rs
       }
       fn query(&self) -> Result<MonitorWallpapers> {
           // Delegate to query_mybg_detailed() and sanitize paths via sanitize_wallpaper_path
       }
       fn query_diagnostic(&self) -> ProviderDiagnostic { ... }
   }
   ```
2. **Register in Provider Registry**:
   In `src/wallpaper/provider/mod.rs`, add the provider to `all_providers()`:
   ```rust
   pub fn all_providers() -> Vec<Box<dyn WallpaperProvider>> {
       vec![
           Box::new(AwwwProvider),
           Box::new(HyprpaperProvider),
           Box::new(MybgProvider), // <-- Add here
           ...
       ]
   }
   ```
3. **Add Backend Enum Variant & Wizard Mapping**:
   In `src/config/settings/mod.rs`, add the variant to `WallpaperBackend` and include it in `DisplayServer::supported_backends()` so it appears in the setup wizard:
   ```rust
   pub enum WallpaperBackend {
       Auto,
       Swww,
       Awww,
       Hyprpaper,
       Mybg, // <-- Add here
       ...
   }
   ```
4. **Wire Dispatch in `src/wallpaper/mod.rs`**:
   Add branches to `get_wallpaper_monitors()` (routing through `provider::MybgProvider.query()`) and `get_current_wallpaper()` (for display label formatting):
   ```rust
   WallpaperBackend::Mybg => provider::MybgProvider.query(),
   ```

---

### 7.2 Adding or Updating an Application Rule & Template

**Objective**: Add support for a new program (e.g. `foot` terminal or `fuzzel` launcher).

Default and community application configs are no longer embedded in the `termonet` binary; they live in the external [`Denxrc/termonet-apps`](https://github.com/Denxrc/termonet-apps) repository (or custom user repositories configured in `~/.config/termonet/repos/*.toml`).

#### Steps:
1. **Create the Template File in `termonet-apps`**:
   Create `templates/fuzzel.tmpl` with `# termonet-version: 1`:
   ```ini
   # termonet-version: 1
   [colors]
   background={{ active.surface.strip }}ff
   text={{ active.on_surface.strip }}ff
   match={{ active.primary.strip }}ff
   selection={{ active.primary_container.strip }}ff
   selection-text={{ active.on_primary_container.strip }}ff
   border={{ active.outline.strip }}ff
   ```
2. **Create the Rule TOML File in `termonet-apps`**:
   Create `rules/fuzzel.toml` with `template = "<id>.tmpl"` (or omit top-level `template` and `output_path` for rules using only `[[files]]` / `[[patches]]`; templates can also branch on `is_dark` and `mode`):
   ```toml
   version = 1
   name = "Fuzzel"
   template = "fuzzel.tmpl"
   output_path = "~/.config/fuzzel/colors-termonet.ini"
   target_config = "~/.config/fuzzel/fuzzel.ini"
   import_line = "include = ~/.config/fuzzel/colors-termonet.ini"
   import_position = "top"
   comment_style = "hash"
   ```
   For multi-file or structured patching rules (`[[files]]`, `[[patches]]` with `ini`/`json`/`marker_block`), declare any secondary templates in `registry.toml` (`schema_version = 2`) under `[[programs.extra_templates]]`.
3. **Regenerate & Validate `registry.toml`**:
   ```bash
   python3 scripts/generate_registry.py
   python3 scripts/generate_registry.py --check
   ```
4. **If Modifying an Existing Rule or Template**:
   - Increment `version` in `rules/<id>.toml` or `termonet-version:` in `templates/<id>.tmpl`, then regenerate `registry.toml`.
   - `termonet --update-rules` automatically compares versions and local SHA-256 digests, preserving user-edited files unless `--force` / `--reset-rules` is used.

---

### 7.3 Adding a New CLI Flag or Execution Mode

**Objective**: Add a new flag (e.g. a hypothetical `--export-json <PATH>`).

#### Steps:
1. **Update `CliArgs`**:
   In `src/cli/mod.rs`:
   ```rust
   pub struct CliArgs {
       ...
       pub export_json: Option<PathBuf>,
   }
   ```
2. **Update Argument Parsing in `src/cli/parser.rs`**:
   In `src/cli/parser.rs`, update `parse_cli_args()` to support both `--flag value` and `--flag=value` (and reject empty or missing values):
   ```rust
   "--export-json" => {
       let val = next_flag_value(&args, &mut i, "--export-json")?;
       cli_args.export_json = Some(PathBuf::from(val));
   }
   arg if let Some(val) = arg.strip_prefix("--export-json=") => {
       if val.trim().is_empty() {
           return Err(TermonetError::Config(
               "Option '--export-json' requires a non-empty path".into(),
           ));
       }
       cli_args.export_json = Some(PathBuf::from(val));
   }
   ```
   *(If a flag accepts negative numbers, do not reject values solely because they start with `'-'`.)*
3. **Update `--help` Text**:
   Add documentation to `format_help_string()` in `src/cli/help.rs`.

---

### 7.4 Adding a New TUI View, Setting, or Keybinding

**Objective**: Add a hotkey (e.g. `c` to toggle high contrast mode).

#### Steps:
1. **Handle Key in State Machine**:
   In `src/tui/app/input.rs`, add a branch to `AppState::handle_key`:
   ```rust
   KeyCode::Char('c') => {
       self.toggle_high_contrast();
   }
   ```
2. **Update Footer Bar**:
   In `src/tui/mod.rs`, add the key hint in `render_footer`:
   ```rust
   footer_spans.push(Span::styled(" [c] ", Style::default().fg(primary_color).add_modifier(Modifier::BOLD)));
   footer_spans.push(Span::styled("Contrast  ", Style::default().fg(text_muted)));
   ```
3. **Update Translations**:
   In the appropriate domain sub-catalog under `src/i18n/locales/` (`tui/`, `wizard/`, `cli/`, or `errors/`), add corresponding string fields to both `en.rs` and `ru.rs` (verified automatically for placeholder parity by `src/i18n/mod_test.rs`).

---

## 8. Testing, Benchmarking & Verification Standards

To maintain long-term codebase stability and prevent regressions in color extraction, file backups, or display protocols, Termonet enforces rigorous testing practices:

### 1. Test Suite Execution (`cargo test`)
Run the full test suite before committing changes:
```bash
cargo test
```
All tests must pass cleanly with zero warnings.

### 2. TUI Headless Testing (`TestBackend`)
When testing TUI widgets, views, and header layouts, **never** attempt to allocate an actual terminal device. Instead, use Ratatui's headless `TestBackend` with public view functions:
```rust
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use termonet::tui::views::render_header;
use termonet::tui::AppState;
use termonet::config::AppConfig;

#[test]
fn test_header_renders_correctly() {
    let backend = TestBackend::new(120, 30);
    let mut terminal = Terminal::new(backend).expect("Failed to create test terminal");
    let state = AppState::new(AppConfig::default());

    terminal.draw(|f| {
        render_header(f, f.area(), &state);
    }).expect("Draw failed");

    let buffer = terminal.backend().buffer();
    // Assert on buffer cell contents
}
```

### 3. Isolated Filesystem Tests
Tests that test file writes, backups, or marker injections must create an isolated temporary directory using unique paths (e.g. `std::env::temp_dir().join(format!("termonet_test_{}", std::process::id()))`) and clean up after execution to prevent interfering with user files or parallel test runners.

### 4. Zero Warning Linting & Feature-Matrix Verification
The codebase is audited with strict clippy checks and tested across the Cargo feature matrix:
```bash
./scripts/ci-check.sh --release
```
Or run individual feature-matrix checks manually:
```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo clippy --all-targets --no-default-features -- -D warnings
cargo clippy --all-targets --no-default-features --features tui -- -D warnings
cargo test --locked
cargo test --locked --no-default-features
cargo test --locked --no-default-features --features "tui,images"
cargo test --locked --no-default-features --features video
cargo test --locked --no-default-features --features wayland
cargo test --locked --no-default-features --features "wayland,video"
```
Code must compile cleanly with zero compiler warnings and zero clippy warnings across all supported feature combinations.

### 5. Fast Development Profiles
Because image decoding and color quantization can be slow in unoptimized debug builds, `Cargo.toml` configures package optimizations even for dev profile:
```toml
[profile.dev.package."*"]
opt-level = 3
```
This ensures tests and local runs execute with near-release speed while preserving debug symbols.

---
*End of Architecture Specification.*
