//! Built-in dual-mode color presets and local TOML preset loader.

use crate::config::AppPaths;
use crate::core::{
    GeneratedPalette, MaterialScheme, PaletteOptions, RgbColor, SchemeVariant, TerminalPalette,
};
use crate::error::{Result, TermonetError};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_PRESET_NAME_LEN: usize = 64;
const MAX_LOCAL_PRESET_BYTES: u64 = 512 * 1024;
const LOCAL_PRESET_SCHEMA_VERSION: u32 = 1;
const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

/// Indicates whether a preset originates from built-in definitions or a local TOML file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PresetOrigin {
    /// Embedded curated dual-mode preset.
    Builtin,
    /// User-defined preset loaded from `~/.config/termonet/presets/<id>.toml`.
    Local(PathBuf),
}

/// Public metadata describing an available color preset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PresetInfo {
    /// Canonical lowercase preset identifier (e.g. `"catppuccin"`, `"rose-pine"`).
    pub id: String,
    /// Human-readable display name.
    pub name: String,
    /// Short description of the preset palette.
    pub description: String,
    /// Optional lookup aliases mapped to this preset.
    pub aliases: Vec<String>,
    /// Source origin (built-in or local file path).
    pub origin: PresetOrigin,
}

/// Fully materialized color preset ready for template rendering and state caching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPreset {
    /// Preset metadata and origin.
    pub info: PresetInfo,
    /// Complete dual-mode Material + ANSI terminal palette.
    pub palette: GeneratedPalette,
    /// Deterministic cache fingerprint (`"builtin:<id>:v1"` or `"local:<id>:<fnv1a>"`).
    pub fingerprint: String,
}

/// Returns `true` if `raw` is a reserved keyword that clears an active preset (`"none"` or `"off"`).
#[must_use]
pub fn is_preset_clear_keyword(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.eq_ignore_ascii_case("none") || trimmed.eq_ignore_ascii_case("off")
}

/// Validates and normalizes a preset name or identifier.
///
/// Trims whitespace, lowercases ASCII characters, and rejects empty strings, lengths over 64,
/// reserved clear keywords (`"none"`, `"off"`), path traversal tokens (`/`, `\`, `..`), or any
/// character outside `[a-z0-9_-]`.
pub fn validate_preset_name(raw: &str) -> Result<String> {
    let normalized = raw.trim().to_ascii_lowercase();
    if normalized.is_empty() {
        return Err(TermonetError::Config(
            "Preset name cannot be empty".to_string(),
        ));
    }
    if normalized.len() > MAX_PRESET_NAME_LEN {
        return Err(TermonetError::Config(format!(
            "Preset name '{normalized}' is too long (maximum {MAX_PRESET_NAME_LEN} characters)"
        )));
    }
    if is_preset_clear_keyword(&normalized) {
        return Err(TermonetError::Config(format!(
            "Preset name '{normalized}' is reserved for clearing the active preset"
        )));
    }
    if normalized.contains("..") || normalized.contains('/') || normalized.contains('\\') {
        return Err(TermonetError::Config(format!(
            "Invalid preset name '{raw}': path separators and '..' are not allowed"
        )));
    }
    if !normalized
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
    {
        return Err(TermonetError::Config(format!(
            "Invalid preset name '{raw}': only ASCII letters, digits, '-' and '_' are allowed"
        )));
    }
    Ok(normalized)
}

/// Resolves a preset by name or alias using the default user presets directory (`~/.config/termonet/presets/`).
pub fn resolve_preset(name: &str) -> Result<ResolvedPreset> {
    let presets_dir = AppPaths::presets_dir().ok();
    resolve_preset_from(name, presets_dir.as_deref())
}

fn find_local_preset_file(dir: &Path, expected_id: &str) -> Option<PathBuf> {
    let direct_path = dir.join(format!("{expected_id}.toml"));
    if direct_path.is_file() {
        return Some(direct_path);
    }

    if !dir.is_dir() {
        return None;
    }

    let read_dir = std::fs::read_dir(dir).ok()?;
    let mut matches = Vec::new();
    for entry in read_dir.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("toml"))
            && path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .is_some_and(|stem| stem.eq_ignore_ascii_case(expected_id))
        {
            matches.push(path);
        }
    }
    matches.sort();
    matches.into_iter().next()
}

/// Resolves a preset by name or alias, checking `presets_dir` first before built-in presets.
///
/// Lookup precedence:
/// 1. `<presets_dir>/<validated>.toml` (exact lowercase fast-path, then case-insensitive `.toml` match)
/// 2. `<presets_dir>/<canonical>.toml` (when `validated` is a built-in alias)
/// 3. Built-in preset matching `canonical`
pub fn resolve_preset_from(name: &str, presets_dir: Option<&Path>) -> Result<ResolvedPreset> {
    let validated = validate_preset_name(name)?;
    let canonical = resolve_builtin_alias(&validated);

    if let Some(dir) = presets_dir {
        if let Some(direct_path) = find_local_preset_file(dir, &validated) {
            return load_local_preset(&validated, &direct_path);
        }

        if canonical != validated
            && let Some(canonical_path) = find_local_preset_file(dir, canonical)
        {
            return load_local_preset(canonical, &canonical_path);
        }
    }

    if let Some(builtin) = resolve_builtin(canonical) {
        return Ok(builtin);
    }

    Err(TermonetError::Config(format!(
        "Unknown preset '{}'. Run `termonet --list-presets` to view available presets.",
        name.trim()
    )))
}

/// Lists all built-in and local presets from the default user presets directory.
///
/// Returns `(presets, warnings)` where `presets` is sorted by canonical ID and `warnings`
/// captures non-fatal errors from malformed local `.toml` files.
#[must_use]
pub fn list_presets() -> (Vec<PresetInfo>, Vec<String>) {
    let presets_dir = AppPaths::presets_dir().ok();
    list_presets_from(presets_dir.as_deref())
}

/// Lists all built-in and local presets from `presets_dir`.
///
/// Local presets override built-in presets with the same canonical ID. Malformed local `.toml`
/// files are reported as warnings rather than aborting the listing.
#[must_use]
pub fn list_presets_from(presets_dir: Option<&Path>) -> (Vec<PresetInfo>, Vec<String>) {
    let mut entries: BTreeMap<String, PresetInfo> = BTreeMap::new();
    let mut warnings = Vec::new();

    for spec in BUILTIN_SPECS {
        entries.insert(spec.id.to_string(), spec.to_info());
    }

    let Some(dir) = presets_dir else {
        return (entries.into_values().collect(), warnings);
    };

    if !dir.is_dir() {
        return (entries.into_values().collect(), warnings);
    }

    let read_dir = match std::fs::read_dir(dir) {
        Ok(iter) => iter,
        Err(err) => {
            warnings.push(format!(
                "Failed to read presets directory '{}': {err}",
                dir.display()
            ));
            return (entries.into_values().collect(), warnings);
        }
    };

    let mut candidate_paths: Vec<PathBuf> = Vec::new();
    for entry_res in read_dir {
        match entry_res {
            Ok(entry) => {
                let path = entry.path();
                if path.is_file()
                    && path
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("toml"))
                {
                    candidate_paths.push(path);
                }
            }
            Err(err) => {
                warnings.push(format!(
                    "Failed to inspect entry in '{}': {err}",
                    dir.display()
                ));
            }
        }
    }

    candidate_paths.sort();

    for path in candidate_paths {
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            warnings.push(format!(
                "Skipping preset '{}': filename is not valid UTF-8",
                path.display()
            ));
            continue;
        };

        let id = match validate_preset_name(stem) {
            Ok(valid) => valid,
            Err(err) => {
                warnings.push(format!("Skipping preset '{}': {err}", path.display()));
                continue;
            }
        };

        match load_local_preset(&id, &path) {
            Ok(resolved) => {
                entries.insert(resolved.info.id.clone(), resolved.info);
            }
            Err(err) => {
                warnings.push(format!("Skipping preset '{}': {err}", path.display()));
            }
        }
    }

    (entries.into_values().collect(), warnings)
}

/// Formats a deterministic human-readable preset listing table with optional warnings.
#[must_use]
pub fn format_preset_list(presets: &[PresetInfo], warnings: &[String]) -> String {
    let mut out = String::new();
    let max_id_width = presets
        .iter()
        .map(|p| p.id.len())
        .max()
        .unwrap_or(10)
        .max(10);

    let _ = writeln!(out, "Available color presets:");
    for preset in presets {
        let origin_tag = match preset.origin {
            PresetOrigin::Builtin => "[built-in]",
            PresetOrigin::Local(_) => "[local]   ",
        };
        let _ = write!(
            out,
            "  {:<width$}  {}  {}",
            preset.id,
            origin_tag,
            preset.name,
            width = max_id_width
        );
        if !preset.description.is_empty() {
            let _ = write!(out, " — {}", preset.description);
        }
        let _ = writeln!(out);
        if !preset.aliases.is_empty() {
            let _ = writeln!(
                out,
                "  {:<width$}              aliases: {}",
                "",
                preset.aliases.join(", "),
                width = max_id_width
            );
        }
    }

    if !warnings.is_empty() {
        let _ = writeln!(out);
        let _ = writeln!(out, "Warnings:");
        for warning in warnings {
            let _ = writeln!(out, "  - {warning}");
        }
    }

    out
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LocalPresetFile {
    version: u32,
    id: Option<String>,
    name: String,
    description: Option<String>,
    seed: String,
    variant: Option<SchemeVariant>,
    contrast: Option<f64>,
    dark: Option<SchemeOverrides>,
    light: Option<SchemeOverrides>,
    terminal: Option<TerminalOverrides>,
    terminal_light: Option<TerminalOverrides>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SchemeOverrides {
    primary: Option<String>,
    on_primary: Option<String>,
    primary_container: Option<String>,
    on_primary_container: Option<String>,
    secondary: Option<String>,
    on_secondary: Option<String>,
    secondary_container: Option<String>,
    on_secondary_container: Option<String>,
    tertiary: Option<String>,
    on_tertiary: Option<String>,
    error: Option<String>,
    on_error: Option<String>,
    surface: Option<String>,
    on_surface: Option<String>,
    surface_variant: Option<String>,
    on_surface_variant: Option<String>,
    background: Option<String>,
    on_background: Option<String>,
    outline: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct TerminalOverrides {
    color0: Option<String>,
    color1: Option<String>,
    color2: Option<String>,
    color3: Option<String>,
    color4: Option<String>,
    color5: Option<String>,
    color6: Option<String>,
    color7: Option<String>,
    color8: Option<String>,
    color9: Option<String>,
    color10: Option<String>,
    color11: Option<String>,
    color12: Option<String>,
    color13: Option<String>,
    color14: Option<String>,
    color15: Option<String>,
    background: Option<String>,
    foreground: Option<String>,
    cursor: Option<String>,
}

fn load_local_preset(expected_id: &str, path: &Path) -> Result<ResolvedPreset> {
    let meta = std::fs::metadata(path).map_err(|err| {
        TermonetError::Config(format!(
            "Failed to inspect local preset '{}': {err}",
            path.display()
        ))
    })?;
    if !meta.is_file() {
        return Err(TermonetError::Config(format!(
            "Local preset '{}' is not a regular file",
            path.display()
        )));
    }
    if meta.len() > MAX_LOCAL_PRESET_BYTES {
        return Err(TermonetError::Config(format!(
            "Local preset '{}' is too large ({} bytes, maximum {} bytes)",
            path.display(),
            meta.len(),
            MAX_LOCAL_PRESET_BYTES
        )));
    }

    let file = std::fs::File::open(path).map_err(|err| {
        TermonetError::Config(format!(
            "Failed to open local preset '{}': {err}",
            path.display()
        ))
    })?;
    let mut raw_bytes =
        Vec::with_capacity(usize::try_from(meta.len().min(MAX_LOCAL_PRESET_BYTES)).unwrap_or(0));
    file.take(MAX_LOCAL_PRESET_BYTES + 1)
        .read_to_end(&mut raw_bytes)
        .map_err(|err| {
            TermonetError::Config(format!(
                "Failed to read local preset '{}': {err}",
                path.display()
            ))
        })?;
    if raw_bytes.len() as u64 > MAX_LOCAL_PRESET_BYTES {
        return Err(TermonetError::Config(format!(
            "Local preset '{}' exceeds maximum size of {} bytes",
            path.display(),
            MAX_LOCAL_PRESET_BYTES
        )));
    }

    let raw_text = std::str::from_utf8(&raw_bytes).map_err(|err| {
        TermonetError::Config(format!(
            "Local preset '{}' is not valid UTF-8: {err}",
            path.display()
        ))
    })?;

    let parsed: LocalPresetFile = toml::from_str(raw_text).map_err(|err| {
        TermonetError::Config(format!("Invalid local preset '{}': {err}", path.display()))
    })?;

    if parsed.version != LOCAL_PRESET_SCHEMA_VERSION {
        return Err(TermonetError::Config(format!(
            "Unsupported preset schema version {} in '{}' (expected {})",
            parsed.version,
            path.display(),
            LOCAL_PRESET_SCHEMA_VERSION
        )));
    }

    if let Some(ref declared_id) = parsed.id {
        let validated_declared = validate_preset_name(declared_id)?;
        if validated_declared != expected_id {
            return Err(TermonetError::Config(format!(
                "Preset id '{}' in '{}' does not match filename stem '{expected_id}'",
                declared_id,
                path.display()
            )));
        }
    }

    let name = parsed.name.trim().to_string();
    if name.is_empty() {
        return Err(TermonetError::Config(format!(
            "Preset '{}' has an empty 'name' field",
            path.display()
        )));
    }

    let seed = RgbColor::from_hex(&parsed.seed).map_err(|err| {
        TermonetError::Config(format!(
            "Invalid 'seed' color in '{}': {err}",
            path.display()
        ))
    })?;

    let options = PaletteOptions::normalized(
        parsed.variant.unwrap_or_default(),
        parsed.contrast.unwrap_or(0.0),
    )?;

    let mut palette = GeneratedPalette::from_seed_color_with_options(seed.into(), options);

    if let Some(ref dark_overrides) = parsed.dark {
        apply_scheme_overrides(&mut palette.dark, dark_overrides, path, "dark")?;
        // Sync terminal special slots to overridden dark scheme roles before explicit terminal overrides.
        if dark_overrides.background.is_some() {
            palette.terminal.background = palette.dark.background;
        }
        if dark_overrides.on_surface.is_some() {
            palette.terminal.foreground = palette.dark.on_surface;
        }
        if dark_overrides.primary.is_some() {
            palette.terminal.cursor = palette.dark.primary;
        }
    }

    if let Some(ref light_overrides) = parsed.light {
        apply_scheme_overrides(&mut palette.light, light_overrides, path, "light")?;
        // Sync light terminal special slots to overridden light scheme roles before explicit overrides.
        if light_overrides.background.is_some() {
            palette.terminal_light.background = palette.light.background;
        }
        if light_overrides.on_surface.is_some() {
            palette.terminal_light.foreground = palette.light.on_surface;
        }
        if light_overrides.primary.is_some() {
            palette.terminal_light.cursor = palette.light.primary;
        }
    }

    if let Some(ref term_overrides) = parsed.terminal {
        apply_terminal_overrides(&mut palette.terminal, term_overrides, path, "terminal")?;
    }

    if let Some(ref term_light_overrides) = parsed.terminal_light {
        apply_terminal_overrides(
            &mut palette.terminal_light,
            term_light_overrides,
            path,
            "terminal_light",
        )?;
    }

    let hash = fnv1a_64(&raw_bytes);
    let fingerprint = format!("local:{expected_id}:{hash:016x}");

    Ok(ResolvedPreset {
        info: PresetInfo {
            id: expected_id.to_string(),
            name,
            description: parsed
                .description
                .map(|d| d.trim().to_string())
                .unwrap_or_default(),
            aliases: Vec::new(),
            origin: PresetOrigin::Local(path.to_path_buf()),
        },
        palette,
        fingerprint,
    })
}

fn apply_hex_override(
    slot: &mut RgbColor,
    raw: &Option<String>,
    path: &Path,
    section: &str,
    field: &str,
) -> Result<()> {
    if let Some(hex) = raw {
        *slot = RgbColor::from_hex(hex).map_err(|err| {
            TermonetError::Config(format!(
                "Invalid color for '{section}.{field}' in '{}': {err}",
                path.display()
            ))
        })?;
    }
    Ok(())
}

fn apply_scheme_overrides(
    scheme: &mut MaterialScheme,
    overrides: &SchemeOverrides,
    path: &Path,
    section: &str,
) -> Result<()> {
    apply_hex_override(
        &mut scheme.primary,
        &overrides.primary,
        path,
        section,
        "primary",
    )?;
    apply_hex_override(
        &mut scheme.on_primary,
        &overrides.on_primary,
        path,
        section,
        "on_primary",
    )?;
    apply_hex_override(
        &mut scheme.primary_container,
        &overrides.primary_container,
        path,
        section,
        "primary_container",
    )?;
    apply_hex_override(
        &mut scheme.on_primary_container,
        &overrides.on_primary_container,
        path,
        section,
        "on_primary_container",
    )?;
    apply_hex_override(
        &mut scheme.secondary,
        &overrides.secondary,
        path,
        section,
        "secondary",
    )?;
    apply_hex_override(
        &mut scheme.on_secondary,
        &overrides.on_secondary,
        path,
        section,
        "on_secondary",
    )?;
    apply_hex_override(
        &mut scheme.secondary_container,
        &overrides.secondary_container,
        path,
        section,
        "secondary_container",
    )?;
    apply_hex_override(
        &mut scheme.on_secondary_container,
        &overrides.on_secondary_container,
        path,
        section,
        "on_secondary_container",
    )?;
    apply_hex_override(
        &mut scheme.tertiary,
        &overrides.tertiary,
        path,
        section,
        "tertiary",
    )?;
    apply_hex_override(
        &mut scheme.on_tertiary,
        &overrides.on_tertiary,
        path,
        section,
        "on_tertiary",
    )?;
    apply_hex_override(&mut scheme.error, &overrides.error, path, section, "error")?;
    apply_hex_override(
        &mut scheme.on_error,
        &overrides.on_error,
        path,
        section,
        "on_error",
    )?;
    apply_hex_override(
        &mut scheme.surface,
        &overrides.surface,
        path,
        section,
        "surface",
    )?;
    apply_hex_override(
        &mut scheme.on_surface,
        &overrides.on_surface,
        path,
        section,
        "on_surface",
    )?;
    apply_hex_override(
        &mut scheme.surface_variant,
        &overrides.surface_variant,
        path,
        section,
        "surface_variant",
    )?;
    apply_hex_override(
        &mut scheme.on_surface_variant,
        &overrides.on_surface_variant,
        path,
        section,
        "on_surface_variant",
    )?;
    apply_hex_override(
        &mut scheme.background,
        &overrides.background,
        path,
        section,
        "background",
    )?;
    apply_hex_override(
        &mut scheme.on_background,
        &overrides.on_background,
        path,
        section,
        "on_background",
    )?;
    apply_hex_override(
        &mut scheme.outline,
        &overrides.outline,
        path,
        section,
        "outline",
    )?;
    Ok(())
}

fn apply_terminal_overrides(
    term: &mut TerminalPalette,
    overrides: &TerminalOverrides,
    path: &Path,
    section: &str,
) -> Result<()> {
    apply_hex_override(&mut term.color0, &overrides.color0, path, section, "color0")?;
    apply_hex_override(&mut term.color1, &overrides.color1, path, section, "color1")?;
    apply_hex_override(&mut term.color2, &overrides.color2, path, section, "color2")?;
    apply_hex_override(&mut term.color3, &overrides.color3, path, section, "color3")?;
    apply_hex_override(&mut term.color4, &overrides.color4, path, section, "color4")?;
    apply_hex_override(&mut term.color5, &overrides.color5, path, section, "color5")?;
    apply_hex_override(&mut term.color6, &overrides.color6, path, section, "color6")?;
    apply_hex_override(&mut term.color7, &overrides.color7, path, section, "color7")?;
    apply_hex_override(&mut term.color8, &overrides.color8, path, section, "color8")?;
    apply_hex_override(&mut term.color9, &overrides.color9, path, section, "color9")?;
    apply_hex_override(
        &mut term.color10,
        &overrides.color10,
        path,
        section,
        "color10",
    )?;
    apply_hex_override(
        &mut term.color11,
        &overrides.color11,
        path,
        section,
        "color11",
    )?;
    apply_hex_override(
        &mut term.color12,
        &overrides.color12,
        path,
        section,
        "color12",
    )?;
    apply_hex_override(
        &mut term.color13,
        &overrides.color13,
        path,
        section,
        "color13",
    )?;
    apply_hex_override(
        &mut term.color14,
        &overrides.color14,
        path,
        section,
        "color14",
    )?;
    apply_hex_override(
        &mut term.color15,
        &overrides.color15,
        path,
        section,
        "color15",
    )?;
    apply_hex_override(
        &mut term.background,
        &overrides.background,
        path,
        section,
        "background",
    )?;
    apply_hex_override(
        &mut term.foreground,
        &overrides.foreground,
        path,
        section,
        "foreground",
    )?;
    apply_hex_override(&mut term.cursor, &overrides.cursor, path, section, "cursor")?;
    Ok(())
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = FNV_OFFSET_BASIS;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

struct BuiltinPresetSpec {
    id: &'static str,
    name: &'static str,
    description: &'static str,
    aliases: &'static [&'static str],
    build: fn() -> GeneratedPalette,
}

impl BuiltinPresetSpec {
    fn to_info(&self) -> PresetInfo {
        PresetInfo {
            id: self.id.to_string(),
            name: self.name.to_string(),
            description: self.description.to_string(),
            aliases: self.aliases.iter().map(|s| (*s).to_string()).collect(),
            origin: PresetOrigin::Builtin,
        }
    }
}

const BUILTIN_SPECS: &[BuiltinPresetSpec] = &[
    BuiltinPresetSpec {
        id: "catppuccin",
        name: "Catppuccin",
        description: "Soothing pastel theme (Mocha dark / Latte light)",
        aliases: &["catppuccin-mocha", "catppuccin-latte", "mocha", "latte"],
        build: build_catppuccin,
    },
    BuiltinPresetSpec {
        id: "nord",
        name: "Nord",
        description: "Arctic, north-bluish palette (Polar Night / Snow Storm)",
        aliases: &["nord-dark", "nord-light"],
        build: build_nord,
    },
    BuiltinPresetSpec {
        id: "gruvbox",
        name: "Gruvbox",
        description: "Retro groove color scheme (Dark Medium / Light Medium)",
        aliases: &["gruvbox-dark", "gruvbox-light"],
        build: build_gruvbox,
    },
    BuiltinPresetSpec {
        id: "tokyo-night",
        name: "Tokyo Night",
        description: "Clean theme inspired by Tokyo's neon lights (Night / Day)",
        aliases: &["tokyonight", "tokyo_night", "tokyo-night-day"],
        build: build_tokyo_night,
    },
];

fn resolve_builtin_alias(normalized: &str) -> &str {
    for spec in BUILTIN_SPECS {
        if spec.id == normalized || spec.aliases.contains(&normalized) {
            return spec.id;
        }
    }
    normalized
}

fn resolve_builtin(canonical_id: &str) -> Option<ResolvedPreset> {
    let spec = BUILTIN_SPECS.iter().find(|s| s.id == canonical_id)?;
    Some(ResolvedPreset {
        info: spec.to_info(),
        palette: (spec.build)(),
        fingerprint: format!("builtin:{}:v1", spec.id),
    })
}

const fn rgb(hex: u32) -> RgbColor {
    RgbColor::new(
        ((hex >> 16) & 0xff) as u8,
        ((hex >> 8) & 0xff) as u8,
        (hex & 0xff) as u8,
    )
}

fn build_catppuccin() -> GeneratedPalette {
    GeneratedPalette {
        seed_color: rgb(0xcba6f7),
        dark: MaterialScheme {
            primary: rgb(0xcba6f7),
            on_primary: rgb(0x11111b),
            primary_container: rgb(0x313244),
            on_primary_container: rgb(0xcdd6f4),
            secondary: rgb(0xb4befe),
            on_secondary: rgb(0x11111b),
            secondary_container: rgb(0x313244),
            on_secondary_container: rgb(0xcdd6f4),
            tertiary: rgb(0x94e2d5),
            on_tertiary: rgb(0x11111b),
            error: rgb(0xf38ba8),
            on_error: rgb(0x11111b),
            surface: rgb(0x181825),
            on_surface: rgb(0xcdd6f4),
            surface_variant: rgb(0x313244),
            on_surface_variant: rgb(0xbac2de),
            background: rgb(0x1e1e2e),
            on_background: rgb(0xcdd6f4),
            outline: rgb(0x6c7086),
        },
        light: MaterialScheme {
            primary: rgb(0x8839ef),
            on_primary: rgb(0xeff1f5),
            primary_container: rgb(0xccd0da),
            on_primary_container: rgb(0x4c4f69),
            secondary: rgb(0x7287fd),
            on_secondary: rgb(0xeff1f5),
            secondary_container: rgb(0xccd0da),
            on_secondary_container: rgb(0x4c4f69),
            tertiary: rgb(0x179299),
            on_tertiary: rgb(0xeff1f5),
            error: rgb(0xd20f39),
            on_error: rgb(0xeff1f5),
            surface: rgb(0xe6e9ef),
            on_surface: rgb(0x4c4f69),
            surface_variant: rgb(0xccd0da),
            on_surface_variant: rgb(0x5c5f77),
            background: rgb(0xeff1f5),
            on_background: rgb(0x4c4f69),
            outline: rgb(0x9ca0b0),
        },
        terminal: TerminalPalette {
            color0: rgb(0x45475a),
            color1: rgb(0xf38ba8),
            color2: rgb(0xa6e3a1),
            color3: rgb(0xf9e2af),
            color4: rgb(0x89b4fa),
            color5: rgb(0xf5c2e7),
            color6: rgb(0x94e2d5),
            color7: rgb(0xbac2de),
            color8: rgb(0x585b70),
            color9: rgb(0xf38ba8),
            color10: rgb(0xa6e3a1),
            color11: rgb(0xf9e2af),
            color12: rgb(0x89b4fa),
            color13: rgb(0xf5c2e7),
            color14: rgb(0x94e2d5),
            color15: rgb(0xa6adc8),
            background: rgb(0x1e1e2e),
            foreground: rgb(0xcdd6f4),
            cursor: rgb(0xf5e0dc),
        },
        terminal_light: TerminalPalette {
            color0: rgb(0x5c5f77),
            color1: rgb(0xd20f39),
            color2: rgb(0x40a02b),
            color3: rgb(0xdf8e1d),
            color4: rgb(0x1e66f5),
            color5: rgb(0xea76cb),
            color6: rgb(0x179299),
            color7: rgb(0xacb0be),
            color8: rgb(0x6c6f85),
            color9: rgb(0xd20f39),
            color10: rgb(0x40a02b),
            color11: rgb(0xdf8e1d),
            color12: rgb(0x1e66f5),
            color13: rgb(0xea76cb),
            color14: rgb(0x179299),
            color15: rgb(0xbcc0cc),
            background: rgb(0xeff1f5),
            foreground: rgb(0x4c4f69),
            cursor: rgb(0xdc8a78),
        },
    }
}

fn build_nord() -> GeneratedPalette {
    GeneratedPalette {
        seed_color: rgb(0x88c0d0),
        dark: MaterialScheme {
            primary: rgb(0x88c0d0),
            on_primary: rgb(0x2e3440),
            primary_container: rgb(0x434c5e),
            on_primary_container: rgb(0xeceff4),
            secondary: rgb(0x81a1c1),
            on_secondary: rgb(0x2e3440),
            secondary_container: rgb(0x3b4252),
            on_secondary_container: rgb(0xe5e9f0),
            tertiary: rgb(0x8fbcbb),
            on_tertiary: rgb(0x2e3440),
            error: rgb(0xbf616a),
            on_error: rgb(0xeceff4),
            surface: rgb(0x3b4252),
            on_surface: rgb(0xeceff4),
            surface_variant: rgb(0x434c5e),
            on_surface_variant: rgb(0xd8dee9),
            background: rgb(0x2e3440),
            on_background: rgb(0xeceff4),
            outline: rgb(0x4c566a),
        },
        light: MaterialScheme {
            primary: rgb(0x5e81ac),
            on_primary: rgb(0xeceff4),
            primary_container: rgb(0xd8dee9),
            on_primary_container: rgb(0x2e3440),
            secondary: rgb(0x81a1c1),
            on_secondary: rgb(0xeceff4),
            secondary_container: rgb(0xe5e9f0),
            on_secondary_container: rgb(0x2e3440),
            tertiary: rgb(0x4c7a79),
            on_tertiary: rgb(0xeceff4),
            error: rgb(0xbf616a),
            on_error: rgb(0xeceff4),
            surface: rgb(0xe5e9f0),
            on_surface: rgb(0x2e3440),
            surface_variant: rgb(0xd8dee9),
            on_surface_variant: rgb(0x4c566a),
            background: rgb(0xeceff4),
            on_background: rgb(0x2e3440),
            outline: rgb(0x9aa5b8),
        },
        terminal: TerminalPalette {
            color0: rgb(0x3b4252),
            color1: rgb(0xbf616a),
            color2: rgb(0xa3be8c),
            color3: rgb(0xebcb8b),
            color4: rgb(0x81a1c1),
            color5: rgb(0xb48ead),
            color6: rgb(0x88c0d0),
            color7: rgb(0xe5e9f0),
            color8: rgb(0x4c566a),
            color9: rgb(0xbf616a),
            color10: rgb(0xa3be8c),
            color11: rgb(0xebcb8b),
            color12: rgb(0x81a1c1),
            color13: rgb(0xb48ead),
            color14: rgb(0x8fbcbb),
            color15: rgb(0xeceff4),
            background: rgb(0x2e3440),
            foreground: rgb(0xd8dee9),
            cursor: rgb(0xd8dee9),
        },
        terminal_light: TerminalPalette {
            color0: rgb(0x2e3440),
            color1: rgb(0xbf616a),
            color2: rgb(0x6b8f5e),
            color3: rgb(0xb58938),
            color4: rgb(0x5e81ac),
            color5: rgb(0x9b6b94),
            color6: rgb(0x4c7a79),
            color7: rgb(0xd8dee9),
            color8: rgb(0x4c566a),
            color9: rgb(0xa54242),
            color10: rgb(0x58784d),
            color11: rgb(0x9e7328),
            color12: rgb(0x4c6b94),
            color13: rgb(0x85577f),
            color14: rgb(0x3d6665),
            color15: rgb(0xeceff4),
            background: rgb(0xeceff4),
            foreground: rgb(0x2e3440),
            cursor: rgb(0x5e81ac),
        },
    }
}

fn build_gruvbox() -> GeneratedPalette {
    GeneratedPalette {
        seed_color: rgb(0xfabd2f),
        dark: MaterialScheme {
            primary: rgb(0xfabd2f),
            on_primary: rgb(0x282828),
            primary_container: rgb(0x504945),
            on_primary_container: rgb(0xfbf1c7),
            secondary: rgb(0x83a598),
            on_secondary: rgb(0x282828),
            secondary_container: rgb(0x3c3836),
            on_secondary_container: rgb(0xebdbb2),
            tertiary: rgb(0x8ec07c),
            on_tertiary: rgb(0x282828),
            error: rgb(0xfb4934),
            on_error: rgb(0x282828),
            surface: rgb(0x3c3836),
            on_surface: rgb(0xebdbb2),
            surface_variant: rgb(0x504945),
            on_surface_variant: rgb(0xd5c4a1),
            background: rgb(0x282828),
            on_background: rgb(0xebdbb2),
            outline: rgb(0x7c6f64),
        },
        light: MaterialScheme {
            primary: rgb(0xb57614),
            on_primary: rgb(0xfbf1c7),
            primary_container: rgb(0xebdbb2),
            on_primary_container: rgb(0x3c3836),
            secondary: rgb(0x076678),
            on_secondary: rgb(0xfbf1c7),
            secondary_container: rgb(0xd5c4a1),
            on_secondary_container: rgb(0x3c3836),
            tertiary: rgb(0x427b58),
            on_tertiary: rgb(0xfbf1c7),
            error: rgb(0x9d0006),
            on_error: rgb(0xfbf1c7),
            surface: rgb(0xebdbb2),
            on_surface: rgb(0x3c3836),
            surface_variant: rgb(0xd5c4a1),
            on_surface_variant: rgb(0x504945),
            background: rgb(0xfbf1c7),
            on_background: rgb(0x3c3836),
            outline: rgb(0x928374),
        },
        terminal: TerminalPalette {
            color0: rgb(0x282828),
            color1: rgb(0xcc241d),
            color2: rgb(0x98971a),
            color3: rgb(0xd79921),
            color4: rgb(0x458588),
            color5: rgb(0xb16286),
            color6: rgb(0x689d6a),
            color7: rgb(0xa89984),
            color8: rgb(0x928374),
            color9: rgb(0xfb4934),
            color10: rgb(0xb8bb26),
            color11: rgb(0xfabd2f),
            color12: rgb(0x83a598),
            color13: rgb(0xd3869b),
            color14: rgb(0x8ec07c),
            color15: rgb(0xebdbb2),
            background: rgb(0x282828),
            foreground: rgb(0xebdbb2),
            cursor: rgb(0xfabd2f),
        },
        terminal_light: TerminalPalette {
            color0: rgb(0xfbf1c7),
            color1: rgb(0xcc241d),
            color2: rgb(0x98971a),
            color3: rgb(0xd79921),
            color4: rgb(0x458588),
            color5: rgb(0xb16286),
            color6: rgb(0x689d6a),
            color7: rgb(0x7c6f64),
            color8: rgb(0x928374),
            color9: rgb(0x9d0006),
            color10: rgb(0x79740e),
            color11: rgb(0xb57614),
            color12: rgb(0x076678),
            color13: rgb(0x8f3f71),
            color14: rgb(0x427b58),
            color15: rgb(0x3c3836),
            background: rgb(0xfbf1c7),
            foreground: rgb(0x3c3836),
            cursor: rgb(0xb57614),
        },
    }
}

fn build_tokyo_night() -> GeneratedPalette {
    GeneratedPalette {
        seed_color: rgb(0x7aa2f7),
        dark: MaterialScheme {
            primary: rgb(0x7aa2f7),
            on_primary: rgb(0x15161e),
            primary_container: rgb(0x292e42),
            on_primary_container: rgb(0xc0caf5),
            secondary: rgb(0xbb9af7),
            on_secondary: rgb(0x15161e),
            secondary_container: rgb(0x24283b),
            on_secondary_container: rgb(0xc0caf5),
            tertiary: rgb(0x7dcfff),
            on_tertiary: rgb(0x15161e),
            error: rgb(0xf7768e),
            on_error: rgb(0x15161e),
            surface: rgb(0x16161e),
            on_surface: rgb(0xc0caf5),
            surface_variant: rgb(0x292e42),
            on_surface_variant: rgb(0xa9b1d6),
            background: rgb(0x1a1b26),
            on_background: rgb(0xc0caf5),
            outline: rgb(0x565f89),
        },
        light: MaterialScheme {
            primary: rgb(0x2e7de9),
            on_primary: rgb(0xe1e2e7),
            primary_container: rgb(0xc4c8da),
            on_primary_container: rgb(0x3760bf),
            secondary: rgb(0x9854f1),
            on_secondary: rgb(0xe1e2e7),
            secondary_container: rgb(0xd0d5e3),
            on_secondary_container: rgb(0x3760bf),
            tertiary: rgb(0x007197),
            on_tertiary: rgb(0xe1e2e7),
            error: rgb(0xf52a65),
            on_error: rgb(0xe1e2e7),
            surface: rgb(0xd0d5e3),
            on_surface: rgb(0x3760bf),
            surface_variant: rgb(0xc4c8da),
            on_surface_variant: rgb(0x6172b0),
            background: rgb(0xe1e2e7),
            on_background: rgb(0x3760bf),
            outline: rgb(0x848cb5),
        },
        terminal: TerminalPalette {
            color0: rgb(0x15161e),
            color1: rgb(0xf7768e),
            color2: rgb(0x9ece6a),
            color3: rgb(0xe0af68),
            color4: rgb(0x7aa2f7),
            color5: rgb(0xbb9af7),
            color6: rgb(0x7dcfff),
            color7: rgb(0xa9b1d6),
            color8: rgb(0x414868),
            color9: rgb(0xf7768e),
            color10: rgb(0x9ece6a),
            color11: rgb(0xe0af68),
            color12: rgb(0x7aa2f7),
            color13: rgb(0xbb9af7),
            color14: rgb(0x7dcfff),
            color15: rgb(0xc0caf5),
            background: rgb(0x1a1b26),
            foreground: rgb(0xc0caf5),
            cursor: rgb(0xc0caf5),
        },
        terminal_light: TerminalPalette {
            color0: rgb(0xb4b5b9),
            color1: rgb(0xf52a65),
            color2: rgb(0x587539),
            color3: rgb(0x8c6c3e),
            color4: rgb(0x2e7de9),
            color5: rgb(0x9854f1),
            color6: rgb(0x007197),
            color7: rgb(0x6172b0),
            color8: rgb(0xa1a6c5),
            color9: rgb(0xf52a65),
            color10: rgb(0x587539),
            color11: rgb(0x8c6c3e),
            color12: rgb(0x2e7de9),
            color13: rgb(0x9854f1),
            color14: rgb(0x007197),
            color15: rgb(0x3760bf),
            background: rgb(0xe1e2e7),
            foreground: rgb(0x3760bf),
            cursor: rgb(0x3760bf),
        },
    }
}

#[cfg(test)]
#[path = "presets_tests.rs"]
mod tests;
