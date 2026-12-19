<div align="center">

```text
▀█▀ █▀▀▀ █▀▀█ █▀▄▀█ █▀▀█ █▄ █ █▀▀▀ ▀█▀
 █  █▀▀  █▄▄▀ █ █ █ █  █ █ ▀█ █▀▀   █ 
 █  █▄▄▄ █  █ █   █ █▄▄█ █  █ █▄▄▄  █ 
```

**Fast, dynamic Material You system theme and palette generator for Linux**

[![CI](https://img.shields.io/github/actions/workflow/status/Denxrc/termonet/ci.yml?branch=master&label=CI&logo=githubactions&logoColor=white)](https://github.com/Denxrc/termonet/actions/workflows/ci.yml)
[![Release](https://img.shields.io/badge/release-v2.3.0-blue?logo=github&logoColor=white)](https://github.com/Denxrc/termonet/releases)
[![Rust](https://img.shields.io/badge/rust-edition_2024-orange?logo=rust&logoColor=white)](Cargo.toml)
[![Platform](https://img.shields.io/badge/linux-wayland_%7C_x11-blueviolet?logo=linux&logoColor=white)]()
[![License](https://img.shields.io/badge/license-MIT-green)](LICENSE)
[![XERJ Corpus Hub](https://hub.xerj.org/contributors/Denxrc/badge.svg)](https://hub.xerj.org/contributors/Denxrc)

[English](README.md) · [Русский](README.ru.md) · [Architecture](ARCHITECTURE.md) · [Releases](https://github.com/Denxrc/termonet/releases) · [Report Bug](.github/ISSUE_TEMPLATE/bug_report.md)

</div>

---

## ▸ Overview

**Termonet** extracts dominant colors from your active desktop wallpaper (or a direct HEX seed), derives harmonized **Material You (Material 3)** light/dark schemes alongside 16-color ANSI terminal palettes, and injects them safely into your application dotfiles without altering custom settings. It runs with zero root privileges and zero Python/Node runtime dependencies, exposing both an interactive `ratatui` dashboard and a sub-5ms headless CLI.

> **Status (`v2.3.0`)**: Interactive 4-workspace **TUI v2** (`Theme`, `Preview`, `Apps`, `Apply`) with live-preview source/variant pickers, top-5 seed candidates, WCAG 2.1 contrast audit, compact system settings modal & first-run onboarding wizard, external template registry ([`Denxrc/termonet-apps`](https://github.com/Denxrc/termonet-apps) + custom `~/.config/termonet/repos/*.toml`), multi-monitor wallpaper discovery (`awww`, `swww`, `hyprpaper`, `wpaperd`, `swaybg`, `mpvpaper`, GNOME, KDE Plasma, `feh`, `nitrogen`), pure-Rust first-frame video decoding (`MP4`, `M4V`, `MOV`, `MKV`, `WebM` across `H.264`, `H.265/HEVC`, `VP9`, `AV1`), Material 3 scheme variants & contrast tuning (`--variant`, `--contrast`), built-in & custom dual-mode presets (`--preset`, `--list-presets`, `~/.config/termonet/presets/*.toml`), MiniJinja templating, headless CLI (`--apply`, `--toggle-theme`, `--theme`, `-c/--color`, `--save`, `--install`), and modular compile-time Cargo feature flags (down to a minimal headless CLI binary) are production-ready. Static Linux `x86_64` and `aarch64` builds are published on [GitHub Releases](https://github.com/Denxrc/termonet/releases).

---

## ▸ Installation

### Prebuilt Static Binary

Download the prebuilt static Linux archive (`x86_64` or `aarch64`, zero `glibc` version lock-in, built with all 8 default features enabled), verify `SHA256SUMS.txt`, and install to `~/.local/bin`:

```bash
VERSION="v2.3.0" ARCH="$(uname -m)"
curl -LO "https://github.com/Denxrc/termonet/releases/download/${VERSION}/termonet-${VERSION}-linux-${ARCH}.tar.gz"
curl -LO "https://github.com/Denxrc/termonet/releases/download/${VERSION}/SHA256SUMS.txt"
sha256sum --ignore-missing -c SHA256SUMS.txt
mkdir -p termonet-pkg && tar -xzf "termonet-${VERSION}-linux-${ARCH}.tar.gz" -C termonet-pkg
install -Dm755 termonet-pkg/termonet ~/.local/bin/termonet
```

### Build from Source & Feature Flags

Requires Linux (Wayland or X11) and Rust (`edition = "2024"`, `1.97+`). A standard release build includes all features:

```bash
git clone https://github.com/Denxrc/termonet.git && cd termonet
cargo build --release --locked
install -Dm755 target/release/termonet ~/.local/bin/termonet
```

All optional subsystems can be toggled at compile time via Cargo `[features]` (without breaking `config.toml` Schema v6 compatibility):

| Feature | Default | Transitive / Optional Dependencies | Enabled Capabilities |
| :--- | :---: | :--- | :--- |
| `tui` | Yes | `ratatui`, `crossterm` (+ `registry::types` catalog structs) | Interactive 4-step TUI, onboarding wizard (`-i`/`--wizard`), TUI controls |
| `registry` | Yes | `ureq`, `sha2` | External HTTPS template registry (`--list-rules`, `--install`, `--remove-rule`, `--update-rules`, `--reset-rules`, `--sync-repos`, `-y`/`--yes`) & weekly auto-update |
| `images` | Yes | `image`, `material-colors/quantize` | Raster decoding (`PNG`, `JPG`, `GIF`, `WebP`), Celebi quantization, `-w/--wallpaper`, `[WALLPAPER_PATH]`, and `manual` backend |
| `video` | Yes | `images`, `matroska-demuxer`, `rust_h264`, `rusty_h265`, `rusty_vp9`, `rav1d` | Pure-Rust first-frame video decoding (`MP4`, `M4V`, `MOV`, `MKV`, `WebM` — `H.264`, `H.265/HEVC`, `VP9`, `AV1`) with zero external binaries (`ffmpeg`/`mpv`) |
| `wallpaper` | Yes | `images` | Active wallpaper monitoring framework (`WallpaperProvider`, `MonitorWallpapers`, `auto` detection, `--debug-wallpaper`) |
| `wayland` | Yes | `wallpaper` | Wayland wallpaper backends (`awww`, `swww`, `hyprpaper`, `wpaperd`, `swaybg`, `mpvpaper`) |
| `x11` | Yes | `wallpaper` | X11 wallpaper backends (`feh`, `nitrogen`) |
| `de` | Yes | `wallpaper` | Desktop environment wallpaper & dark-mode probing (GNOME `gsettings`/portal, KDE Plasma `appletsrc`) |

Common custom feature recipes with `--no-default-features`:

```bash
# Minimal headless CLI (-c/--color, --variant, --contrast, --preset, --list-presets, --save, --apply, --toggle-theme, --theme, MiniJinja; no TUI/HTTP/image decoding)
cargo build --release --locked --no-default-features

# Headless CLI + manual wallpaper extraction (-w <PATH>, no TUI/registry/daemon probing)
cargo build --release --locked --no-default-features --features images

# Wayland-only workstation (TUI + registry + Wayland daemons, excluding X11 and GNOME/KDE)
cargo build --release --locked --no-default-features --features "tui,registry,wayland"

# TUI + Wayland local-only setup (excludes HTTP registry client)
cargo build --release --locked --no-default-features --features "tui,wayland"
```

### First Launch

```bash
termonet --version       # termonet 2.3.0 (+tui +registry +images +video +wallpaper +wayland +x11 +de)
termonet                 # Launch interactive TUI (opens onboarding wizard on first run)
termonet --apply         # Headless: apply theme from active wallpaper and exit
termonet --toggle-theme  # Instantly toggle dark/light theme (< 5 ms from cache)
```

<details>
<summary>Contributor QA checks</summary>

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

</details>

---

## ▸ Design & Capabilities

| Pillar | Implementation (`v2.3.0`) |
| :--- | :--- |
| **Material You Core** | `material-colors` with 9 Material 3 variants (`content`..`fruit-salad`), continuous contrast (`-1.0..=1.0`), 19 MD3 semantic roles + contrast/monochrome-aware light/dark ANSI 16 palettes via HCT. |
| **Dual-Mode Presets** | 13 built-in dual-mode presets (`catppuccin`, `dracula`, `everforest`, `gruvbox`, `kanagawa`, `midnight-spark`, `nord`, `one-dark`, `rose-pine`, `solarized`, `spruce-gold`, `tokyo-night`, `winter-frost`) plus custom partial-override TOML presets in `~/.config/termonet/presets/*.toml`. |
| **Fast Image Pipeline** | In-memory 128×128 downscaling (`image`), frame-0 GIF/WebP extraction, Celebi quantization, and stack-allocated HEX/RGB serialization. |
| **External Apps Registry** | Zero built-in templates in the binary; official [`termonet-apps`](https://github.com/Denxrc/termonet-apps) + custom `repos/*.toml` with `ureq`/`rustls`, SHA-256 verification, in-memory pre-validation, and weekly auto-updates. |
| **Responsive TUI v2 & Atmosphere** | `ratatui` 4-workspace dashboard (`Theme`, `Preview`, `Apps`, `Apply`) with `BorderType::Rounded` Material cards, extensible seasonal/holiday header atmosphere (`Dec 15 – Jan 15` New Year snowfall & garland with zero idle CPU when inactive, `TERMONET_HOLIDAY` override), live-preview `Source`/`Variant` pickers (`Esc` lossless rollback, seasonal section highlight), top-5 wallpaper seed candidate cycling, terminal/code/UI mockup + WCAG 2.1 contrast audit (`[AAA]`/`[AA]`/`[AA-L]`/`[LOW]`), unified Apps + Details card (`x` hook toggle), compact `s`/`F2` System Settings modal vs First-Run Wizard, `?` Help overlay, and `EN`/`RU` localization. |
| **Broad Wallpaper Discovery** | Concurrent `std::thread::scope` probing across Wayland (`awww`, `swww`, `hyprpaper` socket/conf, `wpaperd`, `swaybg` `/proc`, `mpvpaper` `/proc` + IPC/`fd`), GNOME, KDE Plasma, X11 (`feh`, `nitrogen`), and universal relative/`~` path resolution. |
| **Non-Destructive Templates** | Embedded MiniJinja engine with `[[files]]` multi-file rules, isolated marker blocks (`>>> termonet colors >>>`), structured `ini`/`json` (comment-preserving JSONC via `serde_json`)/`marker_block` `[[patches]]`, legacy Pywal replacement, and `.original` master backups. |
| **Symlink-Safe & Idempotent** | `safe_write()` resolves symlinks, preserves POSIX permissions, skips no-op writes, and `state.toml` fingerprints prevent idle reloads (`< 5 ms` on `--toggle-theme`). |
| **Modular Feature Flags** | 8 compile-time Cargo flags (`tui`, `registry`, `images`, `video`, `wallpaper`, `wayland`, `x11`, `de`) surfaced via `--version` (`+`/`-`) while keeping `config.toml` Schema v6 invariant across all builds (color engine, holiday registry & presets work even with `--no-default-features`). |

---

## ▸ Architecture

```text
Wallpaper Daemon / -w PATH / -c #HEX / --preset NAME
        │
        ▼
┌─────────────────────────────────────────────┐
│  Termonet Core (src/core · src/wallpaper)   │  Pure Rust · No Root · ~10 MB
│  · Concurrent providers + path sanitizer    │
│  · 128x128 -> Celebi -> MD3 Variant/Contrast│
│  · Built-in & local dual-mode presets       │
│  · state.toml fingerprint idempotency guard │
└─────────────────────────────────────────────┘
        │
        ├──► Interactive TUI v2 (src/tui: Theme -> Preview -> Apps -> Apply)
        └──► Headless CLI (src/cli: --apply / --toggle-theme / --theme / --save)
                │
                ▼
     MiniJinja -> safe_write() + Markers / Structured Patches -> Detached Reload Hooks
```

> [!TIP]
> For subsystem breakdowns, Cargo feature-flag boundaries, Mermaid lifecycle diagrams, IPC timeouts, the 8 safety invariants, and contributor playbooks, read **[ARCHITECTURE.md](ARCHITECTURE.md)** ([Русский](ARCHITECTURE.ru.md)).

<details>
<summary>Repository & subsystem layout (8 modular subsystems)</summary>

```text
termonet/
├── Cargo.toml                  # Package manifest (Edition 2024, MSRV 1.97, 8 Cargo features, LTO, strip = true, panic = "abort")
└── src/
    ├── main.rs                 # Entry point, CLI/registry/TUI dispatch, weekly update check
    ├── lib.rs & error.rs       # Crate root, feature-gated module exports, and typed TermonetError (thiserror)
    ├── cli/                    # Strict CLI parser, help/version formatting, headless apply & registry commands
    ├── config/                 # XDG paths (presets/, repos/), Schema v6 config.toml, system dark detector, state.toml
    ├── core/                   # Image/video preprocessing ("images", "video"), holiday registry, RgbColor, MD3 + ANSI 16, 13 presets
    ├── registry/               # Remote registry client (feature "registry"; types shared with "tui")
    ├── wallpaper/              # WallpaperProvider trait, Wayland/DE/X11 backends (features "wallpaper", "wayland", "x11", "de")
    ├── template/               # MiniJinja (SemiStrict), symlink-safe safe_write(), path/hook safety policies, marker & INI/JSON patching
    ├── process.rs              # Bounded subprocess runner (5s timeout, process-group SIGKILL, 16-slot detached pool)
    ├── tui/                    # Event-driven Ratatui loop, TerminalGuard panic-hook RAII, non-blocking mpsc registry worker
    └── i18n/                   # English and Russian localization catalogs
```

</details>

---

## ▸ CLI, TUI & Compositor Integration

### Common Commands

```bash
termonet                                # Launch interactive TUI (auto-detects wallpaper)
termonet --apply                        # Headless: apply theme from active wallpaper and exit
termonet --toggle-theme                 # Instantly flip dark/light mode (< 5 ms from cache)
termonet --theme dark                   # Set and apply explicit theme mode ('dark' or 'light')
termonet -c "#385e72" -a                # Generate & apply palette directly from HEX color
termonet --apply -w ~/Pictures/wall.png # Apply specific wallpaper in headless mode
termonet --variant vibrant --contrast 0.5 -a         # One-shot Material 3 variant + contrast override
termonet --variant vibrant --contrast 0.5 -a --save  # Apply and transactionally save to config.toml
termonet --list-presets                 # List built-in and local custom presets
termonet --preset catppuccin -a         # Apply dual-mode Catppuccin (Mocha/Latte via --toggle-theme)
termonet --preset nord --save           # Save Nord as default preset without applying yet
termonet --preset none --save           # Clear active preset and return to dynamic generation
termonet --list-rules                   # List installed, local, and remote repository programs
termonet --install kitty                # Preview warnings, verify SHA-256, and install Kitty
termonet --update-rules                 # Sync repos and update unmodified installed programs
termonet --debug-wallpaper              # Inspect raw outputs from all wallpaper providers
```

### Material 3 Engine, Presets & Unified CLI Contract

- **Material 3 engine tuning**: Pass `--variant <VARIANT>` (`content` *(default)*, `tonal-spot`, `vibrant`, `expressive`, `fidelity`, `monochrome`, `neutral`, `rainbow`, `fruit-salad`) and `--contrast <LEVEL>` (`-1.0..=1.0`, supporting negative values like `--contrast -0.5` or `--contrast=-0.5`).
- **Built-in dual-mode presets (13 themes)**: `catppuccin` (`catppuccin-mocha`, `catppuccin-latte`, `mocha`, `latte`), `dracula` (`dracula-dark`, `alucard`), `everforest` (`everforest-dark`, `everforest-light`), `gruvbox` (`gruvbox-dark`, `gruvbox-light`), `kanagawa` (`kanagawa-wave`, `kanagawa-lotus`), `midnight-spark` (`midnight_spark`, `champagne`, `nye` — *New Year*), `nord` (`nord-dark`, `nord-light`), `one-dark` (`onedark`, `one_dark`, `one-light`), `rose-pine` (`rosepine`, `rose_pine`, `rose-pine-dawn`), `solarized` (`solarized-dark`, `solarized-light`), `spruce-gold` (`spruce`, `spruce_gold`, `evergreen-gold`, `new-year` — *New Year*), `tokyo-night` (`tokyonight`, `tokyo_night`, `tokyo-night-day`), and `winter-frost` (`frost`, `winter_frost`, `winter-frost-dark`, `winter-frost-light` — *New Year*). Every preset ships both dark and light schemes, remains available year-round, and seasonal presets are promoted at the top of `SourcePicker` during active holidays (`holiday_mode = "auto" | "off" | "new-year"`, or `TERMONET_HOLIDAY=new-year` / `off`). Use `--list-presets` to inspect all built-in and local presets, or `--preset none` / `--preset off` to return to dynamic generation.
- **Unified CLI flag contract & `--save`**:
  - Headless CLI overrides (`--variant`, `--contrast`, `--preset`, `--backup`/`--no-backup`) are **one-shot by default** and never mutate `config.toml` unless `--save` is passed (e.g. `termonet --variant vibrant --contrast 0.5 -a --save` applies and saves transactionally only on zero errors; `termonet --preset nord --save` or `termonet --preset none --save` updates `config.toml` without applying).
  - Ordinary interactive TUI (`termonet` without flags) continues to save `config.toml` automatically without needing `--save`.
  - `--variant`, `--contrast`, `--preset`, `--list-presets`, and `--save` are always compiled and work even under `--no-default-features`.

<details>
<summary>Full CLI options reference (--help)</summary>

```text
Usage: termonet [OPTIONS] [WALLPAPER_PATH]

Headless / Automation Options:
  -a, --apply              Headless mode: apply theme from active wallpaper and exit
  -f, --force              Force re-application or overwrite locally edited rules
  -c, --color <HEX>        Generate palette directly from seed HEX color (e.g. '#385e72')
      --toggle-theme       Instantly toggle between dark and light themes and apply
      --theme <MODE>       Set and apply theme mode ('dark' or 'light')
      --save               Persist passed settings (--variant, --contrast, --preset, --backup/--no-backup, --theme) to config.toml

Color Engine & Presets:
      --variant <VARIANT>  Material 3 scheme variant (content, tonal-spot, vibrant, expressive, fidelity, monochrome, neutral, rainbow, fruit-salad)
      --contrast <LEVEL>   Material 3 contrast level in [-1.0, 1.0] (default: 0.0)
      --preset <NAME|none> Apply a built-in/local preset, or 'none'/'off' to clear
      --list-presets       List built-in and local custom presets and exit

Registry & Template Management:
      --list-rules         List installed, local custom, and repository programs
      --install <ID>       Install rule & template from repository (supports repo/id)
      --remove-rule <ID>   Uninstall a registry-managed rule & template
      --update-rules       Sync repositories and update unmodified installed rules
      --reset-rules        Force-reset tracked rules to upstream (creates .bak)
      --sync-repos         Refresh cached repository indexes without installing
  -y, --yes                Confirm install/remove prompts non-interactively

General Options:
  -w, --wallpaper <PATH>   Path to wallpaper image (PNG, JPG, GIF, WebP)
  -i, --wizard, --init     Launch first-run configuration wizard
      --no-backup          Disable creation of backup copies (.bak, .original)
      --backup             Enable creation of backup copies (.bak, .original)
      --debug-wallpaper    Print active wallpaper managers diagnostic report
  -V, --version            Print version information
  -h, --help               Print help information

TUI Controls:
  Left / Right (h / l)     Switch between tabs (1. Theme .. 4. Apply)
  1, 2, 3, 4               Jump directly to Theme / Preview / Apps / Apply
  Up / Down (k / j)        Navigate controls, apps, pickers, or summary
  Enter / Space            Activate option, toggle app, or install [↓] app
  Tab                      Toggle WCAG 2.1 Contrast / 16 ANSI table (in Preview)
  x                        Toggle reload hook for selected app (in Apps)
  u                        Sync repositories and update installed rules (in Apps)
  d / Delete               Remove downloaded registry program files (in Apps)
  r                        Auto-detect wallpaper from active daemon (in Theme)
  s / F2                   Open compact System Settings modal
  ?                        Show keyboard shortcuts help overlay
  q / Esc                  Close modal or quit
```

</details>

<details>
<summary>TUI v2 workflow & keyboard shortcuts</summary>

| Tab | Workspace | Purpose |
| :---: | :--- | :--- |
| **1** | **Theme** | Focusable Material controls (`Mode`, `Source`, and dynamic `Monitor` / `Seed` top-5 candidates / `Variant` / `Contrast`) paired with the live Active Palette card & 16 ANSI swatch strip |
| **2** | **Preview** | Live terminal, Rust code syntax, and UI mockup paired with a real-time **WCAG 2.1** contrast audit (`[AAA]`/`[AA]`/`[AA-L]`/`[LOW]` badges); press `Tab` to toggle the full 16-color ANSI HEX/RGB table |
| **3** | **Apps** | Clean installed/local/registry application list paired with a dynamic Details card showing primary + `[[files]]`/`[[patches]]` targets and reload hook status (`x` toggles hook) |
| **4** | **Apply** | Active theme summary (source, mode, variant/contrast, pending file writes & detached hooks) with `Enter` confirmation |

**Modals & Live Preview**:
- **`SourcePicker` & `VariantPicker`**: Opened from `Source` / `Variant` in `1. Theme`. Navigating with `↑`/`↓` previews changes live across the UI; `Enter` persists to `config.toml`; `Esc` rolls back losslessly without touching disk.
- **Compact System Settings (`s` / `F2`) vs First-Run Wizard**: `s` / `F2` opens a 7-row modal for non-duplicated system settings (Language, Header Font, Holiday Effects, Display Server, Wallpaper Backend, Backups, Auto-update rules) plus `Run Initial Setup Wizard…` for full onboarding.
- **Help Overlay (`?`)**: Displays all contextual shortcuts at any time.

| Shortcut | Action |
| :--- | :--- |
| `Left` / `Right` (`h` / `l`) | Switch between tabs (`1. Theme` .. `4. Apply`) on the main screen, or step values inside `Settings` |
| `[` / `]` (and `-` / `+` for `Contrast`) | Step inline controls (`Mode`, `Monitor`, `Seed`, `Contrast`) in `1. Theme` |
| `1`, `2`, `3`, `4` | Jump directly to `Theme` / `Preview` / `Apps` / `Apply` |
| `Up` / `Down` (`k` / `j`) | Navigate controls, apps, live pickers, settings, or summary |
| `Enter` / `Space` | Activate control / open live picker, toggle app, or install `[↓]` app (`Enter` applies theme in `4. Apply`; Yellow hooks focus Cancel first) |
| `Tab` | Toggle WCAG 2.1 Contrast Audit / 16 ANSI HEX+RGB table (in `2. Preview`) |
| `x` | Toggle reload hook for the selected app (in `3. Apps`) |
| `u` | Sync repositories and update installed rules (in `3. Apps`; confirms modified/changed hooks) |
| `d` / `Delete` | Remove downloaded registry program files (in `3. Apps`) |
| `r` | Auto-detect wallpaper from active daemon (in `1. Theme`) |
| `s` / `F2` | Open compact System Settings modal |
| `?` | Show keyboard shortcuts help overlay |
| `q` / `Esc` / `Ctrl+C` | Close active modal (rolling back live pickers) or quit Termonet |

</details>

<details>
<summary>Compositor bindings, wallpaper hooks & systemd service (Hyprland, Sway, waypaper, systemd)</summary>

Because Termonet has no background daemon and uses `~/.local/state/termonet/state.toml` to skip redundant work, you can bind it directly to hotkeys, hooks, or a timer:

#### Hyprland (`~/.config/hypr/hyprland.conf` / `hyprland.lua`)

```ini
exec-once = termonet --apply
bind = $mainMod, T, exec, termonet --toggle-theme
```

#### Sway (`~/.config/sway/config`)

```ini
exec termonet --apply
bindsym $mod+t exec termonet --toggle-theme
```

#### Wallpaper Switch Script / `waypaper`

```bash
# Shell wrapper for awww / swww
awww img "$1" && termonet --apply -w "$1"
```

```ini
# ~/.config/waypaper/config.ini
post_command = termonet --apply -w $wallpaper
```

#### `systemd` User Service & Timer

```ini
# ~/.config/systemd/user/termonet.service
[Unit]
Description=Update Material You theme from active desktop wallpaper

[Service]
Type=oneshot
ExecStart=%h/.local/bin/termonet --apply
```

```ini
# ~/.config/systemd/user/termonet.timer
[Unit]
Description=Periodically check active wallpaper for Termonet

[Timer]
OnBootSec=10s
OnUnitActiveSec=30s

[Install]
WantedBy=timers.target
```

```bash
systemctl --user enable --now termonet.timer
```

</details>

---

## ▸ Configuration, Repositories & Custom Templates

Termonet stores its commented configuration at `~/.config/termonet/config.toml` (Schema v6; missing keys use defaults, and minimal user configs without the generated header are preserved untouched), custom color presets in `~/.config/termonet/presets/*.toml`, repository sources in `~/.config/termonet/repos/*.toml`, and registry state/cache in `~/.local/state/termonet/installed.toml` and `~/.local/state/termonet/registry_cache/`:

```toml
language = "en"              # "ru" | "en"
tui_theme = "dark"           # "dark" | "light" | "system"
font_mode = "pixel"          # "pixel" | "standard"
holiday_mode = "auto"        # "auto" | "off" | "new-year" (override via TERMONET_HOLIDAY)
display_server = "wayland"   # "wayland" | "x11"
wallpaper_backend = "auto"   # "auto", "awww", "swww", "hyprpaper", "wpaperd", "swaybg", "mpvpaper", "gnome", "kde", "feh", "nitrogen", "manual"
scheme_variant = "content"   # "content" | "tonal-spot" | "vibrant" | "expressive" | "fidelity" | "monochrome" | "neutral" | "rainbow" | "fruit-salad"
contrast_level = 0.0         # -1.0..=1.0
# preset = "catppuccin"      # Optional static preset (overrides dynamic wallpaper/seed generation)
enabled_programs = []
auto_update_rules = true     # Weekly check (7 days) on TUI startup or plain --apply
create_backups = false
```

<details>
<summary>Full commented config.toml reference (Schema v6), custom presets & repositories</summary>

```toml
# ==============================================================================
# Termonet Configuration
# Path: ~/.config/termonet/config.toml
# Schema Version: 6
# ==============================================================================

language = "en"
tui_theme = "dark"
font_mode = "pixel"
holiday_mode = "auto"
display_server = "wayland"
wallpaper_backend = "auto"

# Primary monitor name (uncomment to specify)
# primary_monitor = "eDP-1"

# Manual path to a wallpaper image file (used when wallpaper_backend = "manual" or as fallback)
# manual_wallpaper_path = "/path/to/wallpaper.png"

scheme_variant = "content"
contrast_level = 0.0
# preset = "catppuccin"

enabled_programs = []
auto_update_rules = true
create_backups = false
```

To author a custom local preset (or override a built-in preset of the same ID), create `~/.config/termonet/presets/<id>.toml` (Schema v1). Unspecified slots are derived automatically from `seed` (plus optional `variant` / `contrast`), and optional `[dark]`, `[light]`, `[terminal]`, and `[terminal_light]` tables override individual colors:

```toml
# ~/.config/termonet/presets/rose-pine.toml
version = 1
name = "Rosé Pine"
description = "All natural pine, faux fur and a bit of soho vibes"
seed = "#c4a7e7"

[dark]
background = "#191724"
surface = "#1f1d2e"
on_surface = "#e0def4"
primary = "#c4a7e7"

[light]
background = "#faf4ed"
surface = "#fffaf3"
on_surface = "#575279"
primary = "#907aa9"

[terminal]
color1 = "#eb6f92"
color2 = "#31748f"
```

To add a custom template repository, place a `.toml` file inside `~/.config/termonet/repos/` (e.g. `my-rice.toml`):

```toml
name = "my-rice"
url = "https://raw.githubusercontent.com/<user>/<repo>/main"
priority = 100
enabled = true
```

</details>

<details>
<summary>Creating custom rules, templates, variables & non-destructive backups</summary>

Each custom target consists of a rule file (`~/.config/termonet/rules/<app>.toml`) and a MiniJinja template (`~/.config/termonet/templates/<app>.tmpl`):

1. **Rule file (`~/.config/termonet/rules/foot.toml`)**:
   ```toml
   version = 2
   name = "Foot"
   template = "foot.tmpl"
   output_path = "~/.config/foot/colors-termonet.ini"
   target_config = "~/.config/foot/foot.ini"
   import_line = "include = ~/.config/foot/colors-termonet.ini"
   import_position = "bottom"   # "top" | "bottom"
   comment_style = "hash"       # optional: "hash" | "blockcss" | "slash" | "doubledash"
   reload_cmd = ""
   ```

2. **Template file (`~/.config/termonet/templates/foot.tmpl`)**:
   ```ini
   # termonet-version: 4
   [colors]
   background = {{ terminal.background.strip }}
   foreground = {{ terminal.foreground.strip }}
   regular0 = {{ terminal.color0.strip }}
   regular1 = {{ terminal.color1.strip }}
   ...
   bright7 = {{ terminal.color15.strip }}
   ```

3. **Available template variables & filters**:
   - **Active theme (`active.*` / `theme.*`)** plus explicit **`dark.*`** & **`light.*`**: `primary`, `on_primary`, `primary_container`, `on_primary_container`, `secondary`, `on_secondary`, `secondary_container`, `on_secondary_container`, `tertiary`, `on_tertiary`, `error`, `on_error`, `surface`, `on_surface`, `surface_variant`, `on_surface_variant`, `background`, `on_background`, `outline`.
   - **Terminal ANSI (`terminal.*`, `terminal_dark.*`, `terminal_light.*`)**: `color0`..`color15`, `background`, `foreground`, `cursor`, plus **`seed_color`**.
   - **Theme mode context**: **`is_dark`** (`bool`: `true` / `false`) and **`mode`** (`"dark"` | `"light"`) for conditional logic (`{% if is_dark %}...{% endif %}`) and string interpolation.
   - **Color properties & filters**: `.hex` (`#adc6ff`), `.strip` (`adc6ff`), `.rgb` (`173, 198, 255`), `.r`/`.g`/`.b`, and filters `| hex`, `| strip` (`stripped`), `| rgb`, `| hypr_rgb` (`rgb(adc6ff)`), `| hypr_rgba("ee")` (`rgba(adc6ffee)`).

4. **Multi-file targets (`[[files]]`) & structured patches (`[[patches]]`)**:
   Top-level `template` and `output_path` are optional when a rule defines at least one `[[files]]` or `[[patches]]` entry:
   - **`[[files]]`**: writes additional template files (`template = "..."` or inline `content = "..."`) to `output_path` with `write_mode = "overwrite" | "create_if_missing"`, `when = "always" | "dark" | "light"`, and optional `target_config` / `import_line` / `import_position` / `comment_style`.
   - **`[[patches]]`**: updates existing config files in place via `format = "ini" | "json" | "marker_block"`, `path`, `create_if_missing = true | false`, and `when = "always" | "dark" | "light"`:
     - `ini`: line- and comment-preserving key/value updates inside optional `section` using `[patches.set]` (values support MiniJinja expressions).
     - `json`: comment-preserving JSON / JSONC patching via `set`, where keys are treated as literal JSON object keys (dotted keys like `"workbench.colorTheme"` are never split and require no escaping) and nested TOML tables (`[patches.set."..."]`) are recursively deep-merged into nested JSON objects.
     - `marker_block`: multi-line `template` or inline `content` wrapped in `CommentStyle` markers (`marker_id` optional, defaults to `"termonet colors"`, allowing `[a-zA-Z0-9 _-]` up to 48 chars).

   ```toml
   # Example: ~/.config/termonet/rules/vscodium.toml (pure [[patches]] rule)
   version = 1
   name = "VSCodium"

   [[patches]]
   format = "json"
   path = "~/.config/VSCodium/User/settings.json"
   create_if_missing = false

   [patches.set]
   "workbench.colorTheme" = "{% if is_dark %}Default Dark Modern{% else %}Default Light Modern{% endif %}"

   [patches.set."workbench.colorCustomizations"]
   "editor.background" = "{{ active.surface.hex }}"
   ```

   ```toml
   # Example: GTK 3 multi-file CSS + INI patch
   version = 1
   name = "GTK 3"

   [[files]]
   template = "gtk3.tmpl"
   output_path = "~/.config/gtk-3.0/colors-termonet.css"
   target_config = "~/.config/gtk-3.0/gtk.css"
   import_line = "@import 'colors-termonet.css';"
   import_position = "top"

   [[patches]]
   format = "ini"
   path = "~/.config/gtk-3.0/settings.ini"
   section = "Settings"

   [patches.set]
   gtk-application-prefer-dark-theme = "{% if is_dark %}1{% else %}0{% endif %}"
   ```

5. **Non-destructive safety**:
   - All active destinations (primary, `[[files]]`, `[[patches]]`) pass pre-flight `PathSafetyContext` containment checks before any file is touched.
   - When `create_backups = true`, Termonet creates an immutable `<file>.original` once before the first `target_config` or `[[patches]]` mutation and `<file>.bak` prior to rule updates; generated palette files (`output_path`) are written atomically via `safe_write()` without `.bak` clutter.
   - Imports and `marker_block` patches are isolated between language-aware markers (`# >>> termonet colors >>> ... # <<< termonet colors <<<`), replacing legacy Pywal imports cleanly in place.

</details>

---

## ▸ Roadmap

Released versions (`v0.1.0` – `v2.3.0`) and detailed changelogs are available on [GitHub Releases](https://github.com/Denxrc/termonet/releases).

- [x] **v2.0 — Advanced Color Science, Presets & Visual UX**
  - [x] Extended multi-file rules (`[[files]]`), `is_dark`/`mode` template context, structured `ini` / `json` (JSONC) / `marker_block` `[[patches]]`, and Registry v2 `extra_templates`
  - [x] Material 3 scheme variant customization (all 9 variants: `content`..`fruit-salad`) & continuous contrast (`-1.0..=1.0`) via Schema v4 config, `--variant`, `--contrast`, and `--save`
  - [x] Built-in dual-mode presets (13 themes including seasonal `winter-frost`, `spruce-gold`, `midnight-spark`), extensible holiday registry (`holiday_mode`, `TERMONET_HOLIDAY`), TUI atmosphere header, and custom `~/.config/termonet/presets/*.toml` partial overrides via `--preset <name|none>` and `--list-presets`
  - [x] Interactive TUI v2 (`Theme`, `Preview`, `Apps`, `Apply`) with live-preview engine/preset pickers, top-5 wallpaper seed candidate cycling, terminal/code/UI mockup with WCAG 2.1 contrast audit, compact `s`/`F2` System Settings modal, and `?` Help overlay
- [x] **v2.3 — `mpvpaper` & Pure-Rust Video Wallpapers**
  - [x] `mpvpaper` Wayland backend (`/proc` + GNU `getopt_long` permutation, `-o` options parser, `request_id` JSON IPC, `/proc/<pid>/fd` fallback for directories/playlists, network URI filtering)
  - [x] Optional pure-Rust `video` Cargo feature (enabled by default) decoding first frame of `MP4`, `M4V`, `MOV`, `MKV`, `WebM` (`H.264`, `H.265/HEVC`, `VP9`, `AV1`) with zero external binaries (`ffmpeg`/`mpv`)
  - [x] Universal relative/`~` path resolution (`cwd` and `/proc/<pid>/cwd`), Config Schema v6 (`v1..v5 -> v6` migration), and MSRV `1.97` / musl CI checks
- [ ] **v3.0+ — Desktop Ecosystem & Bold Ideas**
  - [ ] XDG Desktop Portal synchronization (`org.freedesktop.appearance.color-scheme`) via D-Bus
  - [ ] Independent per-monitor theme profiles for distinct wallpapers
  - [ ] Palette export to `base16`, `json`, and `css`
  - [ ] *[Experimental / Planned]* Windows port (Win32 wallpaper query, Windows Terminal `settings.json`, PowerShell `$PROFILE`, GlazeWM/Zebar)

---

<div align="center">

<sub>MIT License · Crafted in Rust for Linux · <a href="ARCHITECTURE.md">Architecture</a> · <a href="README.ru.md">Русская версия</a></sub>

</div>
