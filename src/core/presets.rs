//! Built-in dual-mode color presets and local TOML preset loader.

use crate::config::AppPaths;
use crate::core::holiday::HolidayId;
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
const BUILTIN_PRESET_VERSION: &str = "v2";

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
    /// Optional built-in holiday association used for seasonal promotion.
    pub holiday: Option<HolidayId>,
}

/// Fully materialized color preset ready for template rendering and state caching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPreset {
    /// Preset metadata and origin.
    pub info: PresetInfo,
    /// Complete dual-mode Material + ANSI terminal palette.
    pub palette: GeneratedPalette,
    /// Deterministic cache fingerprint (`"builtin:<id>:v2"` or `"local:<id>:<fnv1a>"`).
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
    let ce = &crate::i18n::current().err.core;
    let normalized = raw.trim().to_ascii_lowercase();
    if normalized.is_empty() {
        return Err(TermonetError::Config(ce.preset_name_empty.to_string()));
    }
    if normalized.len() > MAX_PRESET_NAME_LEN {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            ce.preset_name_too_long,
            &[
                ("{name}", &normalized),
                ("{max}", &MAX_PRESET_NAME_LEN.to_string()),
            ],
        )));
    }
    if is_preset_clear_keyword(&normalized) {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            ce.preset_name_reserved,
            &[("{name}", &normalized)],
        )));
    }
    if normalized.contains("..") || normalized.contains('/') || normalized.contains('\\') {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            ce.preset_name_path_chars,
            &[("{name}", raw)],
        )));
    }
    if !normalized
        .bytes()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
    {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            ce.preset_name_charset,
            &[("{name}", raw)],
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

    Err(TermonetError::Config(crate::i18n::render_tpl(
        crate::i18n::current().err.core.preset_unknown,
        &[("{name}", name.trim())],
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
/// files are reported as warnings rather than aborting the listing. Validates local metadata
/// without materializing unused palettes.
#[must_use]
pub fn list_presets_from(presets_dir: Option<&Path>) -> (Vec<PresetInfo>, Vec<String>) {
    let mut entries: BTreeMap<String, PresetInfo> = BTreeMap::new();
    let mut warnings = Vec::new();

    for spec in BUILTIN_SPECS {
        entries.insert(spec.id.to_string(), spec.to_info());
    }

    let (candidates, scan_warnings) = collect_local_preset_candidates(presets_dir);
    warnings.extend(scan_warnings);

    for (id, path) in candidates {
        match parse_local_preset_file(&id, &path) {
            Ok(parsed) => {
                if let Err(err) = validate_local_preset_overrides(&parsed, &path) {
                    warnings.push(crate::i18n::render_tpl(
                        crate::i18n::current().err.core.preset_warn_skip,
                        &[
                            ("{path}", &path.display().to_string()),
                            ("{err}", &err.display_current().to_string()),
                        ],
                    ));
                    continue;
                }
                entries.insert(parsed.info.id.clone(), parsed.info);
            }
            Err(err) => {
                warnings.push(crate::i18n::render_tpl(
                    crate::i18n::current().err.core.preset_warn_skip,
                    &[
                        ("{path}", &path.display().to_string()),
                        ("{err}", &err.display_current().to_string()),
                    ],
                ));
            }
        }
    }

    (entries.into_values().collect(), warnings)
}

/// Lists and materializes all built-in and local presets from `presets_dir` in a single pass.
///
/// Local presets override built-in presets before built-in palettes are constructed, and each
/// local `.toml` file is read, validated, and materialized exactly once.
#[must_use]
pub fn list_resolved_presets_from(
    presets_dir: Option<&Path>,
) -> (Vec<ResolvedPreset>, Vec<String>) {
    enum PresetSource {
        Builtin(&'static BuiltinPresetSpec),
        Local(Box<ResolvedPreset>),
    }

    let mut entries: BTreeMap<String, PresetSource> = BTreeMap::new();
    let mut warnings = Vec::new();

    for spec in BUILTIN_SPECS {
        entries.insert(spec.id.to_string(), PresetSource::Builtin(spec));
    }

    let (candidates, scan_warnings) = collect_local_preset_candidates(presets_dir);
    warnings.extend(scan_warnings);

    for (id, path) in candidates {
        match load_local_preset(&id, &path) {
            Ok(resolved) => {
                entries.insert(
                    resolved.info.id.clone(),
                    PresetSource::Local(Box::new(resolved)),
                );
            }
            Err(err) => {
                warnings.push(crate::i18n::render_tpl(
                    crate::i18n::current().err.core.preset_warn_skip,
                    &[
                        ("{path}", &path.display().to_string()),
                        ("{err}", &err.display_current().to_string()),
                    ],
                ));
            }
        }
    }

    let resolved = entries
        .into_values()
        .map(|src| match src {
            PresetSource::Builtin(spec) => ResolvedPreset {
                info: spec.to_info(),
                palette: (spec.build)(),
                fingerprint: format!("builtin:{}:{BUILTIN_PRESET_VERSION}", spec.id),
            },
            PresetSource::Local(preset) => *preset,
        })
        .collect();

    (resolved, warnings)
}

fn collect_local_preset_candidates(
    presets_dir: Option<&Path>,
) -> (Vec<(String, PathBuf)>, Vec<String>) {
    let mut candidates = Vec::new();
    let mut warnings = Vec::new();

    let Some(dir) = presets_dir else {
        return (candidates, warnings);
    };
    if !dir.is_dir() {
        return (candidates, warnings);
    }

    let read_dir = match std::fs::read_dir(dir) {
        Ok(iter) => iter,
        Err(err) => {
            warnings.push(crate::i18n::render_tpl(
                crate::i18n::current().err.core.preset_warn_read_dir,
                &[
                    ("{dir}", &dir.display().to_string()),
                    ("{err}", &err.to_string()),
                ],
            ));
            return (candidates, warnings);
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
                warnings.push(crate::i18n::render_tpl(
                    crate::i18n::current().err.core.preset_warn_inspect_entry,
                    &[
                        ("{dir}", &dir.display().to_string()),
                        ("{err}", &err.to_string()),
                    ],
                ));
            }
        }
    }

    candidate_paths.sort();

    for path in candidate_paths {
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            warnings.push(crate::i18n::render_tpl(
                crate::i18n::current().err.core.preset_warn_non_utf8,
                &[("{path}", &path.display().to_string())],
            ));
            continue;
        };

        let id = match validate_preset_name(stem) {
            Ok(valid) => valid,
            Err(err) => {
                warnings.push(crate::i18n::render_tpl(
                    crate::i18n::current().err.core.preset_warn_skip,
                    &[
                        ("{path}", &path.display().to_string()),
                        ("{err}", &err.display_current().to_string()),
                    ],
                ));
                continue;
            }
        };
        candidates.push((id, path));
    }

    (candidates, warnings)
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
        if let Some(holiday) = preset.holiday {
            let _ = write!(out, " [holiday: {}]", holiday.slug());
        }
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

struct ParsedLocalPreset {
    info: PresetInfo,
    seed: RgbColor,
    options: PaletteOptions,
    parsed: LocalPresetFile,
    raw_hash: u64,
}

fn parse_local_preset_file(expected_id: &str, path: &Path) -> Result<ParsedLocalPreset> {
    let ce = &crate::i18n::current().err.core;
    let path_str = path.display().to_string();
    let meta = std::fs::metadata(path).map_err(|err| {
        TermonetError::Config(crate::i18n::render_tpl(
            ce.preset_inspect_failed,
            &[("{path}", &path_str), ("{err}", &err.to_string())],
        ))
    })?;
    if !meta.is_file() {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            ce.preset_not_regular_file,
            &[("{path}", &path_str)],
        )));
    }
    if meta.len() > MAX_LOCAL_PRESET_BYTES {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            ce.preset_too_large,
            &[
                ("{path}", &path_str),
                ("{size}", &meta.len().to_string()),
                ("{max}", &MAX_LOCAL_PRESET_BYTES.to_string()),
            ],
        )));
    }

    let file = std::fs::File::open(path).map_err(|err| {
        TermonetError::Config(crate::i18n::render_tpl(
            ce.preset_open_failed,
            &[("{path}", &path_str), ("{err}", &err.to_string())],
        ))
    })?;
    let mut raw_bytes =
        Vec::with_capacity(usize::try_from(meta.len().min(MAX_LOCAL_PRESET_BYTES)).unwrap_or(0));
    file.take(MAX_LOCAL_PRESET_BYTES + 1)
        .read_to_end(&mut raw_bytes)
        .map_err(|err| {
            TermonetError::Config(crate::i18n::render_tpl(
                ce.preset_read_failed,
                &[("{path}", &path_str), ("{err}", &err.to_string())],
            ))
        })?;
    if raw_bytes.len() as u64 > MAX_LOCAL_PRESET_BYTES {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            ce.preset_exceeds_max_size,
            &[
                ("{path}", &path_str),
                ("{max}", &MAX_LOCAL_PRESET_BYTES.to_string()),
            ],
        )));
    }

    let raw_text = std::str::from_utf8(&raw_bytes).map_err(|err| {
        TermonetError::Config(crate::i18n::render_tpl(
            ce.preset_invalid_utf8,
            &[("{path}", &path_str), ("{err}", &err.to_string())],
        ))
    })?;

    let parsed: LocalPresetFile = toml::from_str(raw_text).map_err(|err| {
        TermonetError::Config(crate::i18n::render_tpl(
            ce.preset_invalid_toml,
            &[("{path}", &path_str), ("{err}", &err.to_string())],
        ))
    })?;

    if parsed.version != LOCAL_PRESET_SCHEMA_VERSION {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            ce.preset_unsupported_version,
            &[
                ("{found}", &parsed.version.to_string()),
                ("{path}", &path_str),
                ("{expected}", &LOCAL_PRESET_SCHEMA_VERSION.to_string()),
            ],
        )));
    }

    if let Some(ref declared_id) = parsed.id {
        let validated_declared = validate_preset_name(declared_id)?;
        if validated_declared != expected_id {
            return Err(TermonetError::Config(crate::i18n::render_tpl(
                ce.preset_id_mismatch,
                &[
                    ("{declared}", declared_id),
                    ("{path}", &path_str),
                    ("{expected}", expected_id),
                ],
            )));
        }
    }

    let name = parsed.name.trim().to_string();
    if name.is_empty() {
        return Err(TermonetError::Config(crate::i18n::render_tpl(
            ce.preset_empty_name,
            &[("{path}", &path_str)],
        )));
    }

    let seed = RgbColor::from_hex(&parsed.seed).map_err(|err| {
        TermonetError::Config(crate::i18n::render_tpl(
            ce.preset_invalid_seed,
            &[
                ("{path}", &path_str),
                ("{err}", &err.display_current().to_string()),
            ],
        ))
    })?;

    let options = PaletteOptions::normalized(
        parsed.variant.unwrap_or_default(),
        parsed.contrast.unwrap_or(0.0),
    )?;

    let description = parsed
        .description
        .as_deref()
        .map(|d| d.trim().to_string())
        .unwrap_or_default();

    Ok(ParsedLocalPreset {
        info: PresetInfo {
            id: expected_id.to_string(),
            name,
            description,
            aliases: Vec::new(),
            origin: PresetOrigin::Local(path.to_path_buf()),
            holiday: None,
        },
        seed,
        options,
        parsed,
        raw_hash: fnv1a_64(&raw_bytes),
    })
}

fn validate_hex_override(
    raw: &Option<String>,
    path: &Path,
    section: &str,
    field: &str,
) -> Result<()> {
    if let Some(hex) = raw {
        RgbColor::from_hex(hex).map_err(|err| {
            TermonetError::Config(crate::i18n::render_tpl(
                crate::i18n::current().err.core.preset_invalid_slot_color,
                &[
                    ("{section}", section),
                    ("{field}", field),
                    ("{path}", &path.display().to_string()),
                    ("{err}", &err.display_current().to_string()),
                ],
            ))
        })?;
    }
    Ok(())
}

fn validate_scheme_overrides(
    overrides: &SchemeOverrides,
    path: &Path,
    section: &str,
) -> Result<()> {
    for (field, val) in [
        ("primary", &overrides.primary),
        ("on_primary", &overrides.on_primary),
        ("primary_container", &overrides.primary_container),
        ("on_primary_container", &overrides.on_primary_container),
        ("secondary", &overrides.secondary),
        ("on_secondary", &overrides.on_secondary),
        ("secondary_container", &overrides.secondary_container),
        ("on_secondary_container", &overrides.on_secondary_container),
        ("tertiary", &overrides.tertiary),
        ("on_tertiary", &overrides.on_tertiary),
        ("error", &overrides.error),
        ("on_error", &overrides.on_error),
        ("surface", &overrides.surface),
        ("on_surface", &overrides.on_surface),
        ("surface_variant", &overrides.surface_variant),
        ("on_surface_variant", &overrides.on_surface_variant),
        ("background", &overrides.background),
        ("on_background", &overrides.on_background),
        ("outline", &overrides.outline),
    ] {
        validate_hex_override(val, path, section, field)?;
    }
    Ok(())
}

fn validate_terminal_overrides(
    overrides: &TerminalOverrides,
    path: &Path,
    section: &str,
) -> Result<()> {
    for (field, val) in [
        ("color0", &overrides.color0),
        ("color1", &overrides.color1),
        ("color2", &overrides.color2),
        ("color3", &overrides.color3),
        ("color4", &overrides.color4),
        ("color5", &overrides.color5),
        ("color6", &overrides.color6),
        ("color7", &overrides.color7),
        ("color8", &overrides.color8),
        ("color9", &overrides.color9),
        ("color10", &overrides.color10),
        ("color11", &overrides.color11),
        ("color12", &overrides.color12),
        ("color13", &overrides.color13),
        ("color14", &overrides.color14),
        ("color15", &overrides.color15),
        ("background", &overrides.background),
        ("foreground", &overrides.foreground),
        ("cursor", &overrides.cursor),
    ] {
        validate_hex_override(val, path, section, field)?;
    }
    Ok(())
}

fn validate_local_preset_overrides(data: &ParsedLocalPreset, path: &Path) -> Result<()> {
    if let Some(ref dark_overrides) = data.parsed.dark {
        validate_scheme_overrides(dark_overrides, path, "dark")?;
    }
    if let Some(ref light_overrides) = data.parsed.light {
        validate_scheme_overrides(light_overrides, path, "light")?;
    }
    if let Some(ref term_overrides) = data.parsed.terminal {
        validate_terminal_overrides(term_overrides, path, "terminal")?;
    }
    if let Some(ref term_light_overrides) = data.parsed.terminal_light {
        validate_terminal_overrides(term_light_overrides, path, "terminal_light")?;
    }
    Ok(())
}

fn materialize_local_preset(
    expected_id: &str,
    path: &Path,
    data: ParsedLocalPreset,
) -> Result<ResolvedPreset> {
    let ParsedLocalPreset {
        info,
        seed,
        options,
        parsed,
        raw_hash,
    } = data;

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

    let fingerprint = format!("local:{expected_id}:{raw_hash:016x}");

    Ok(ResolvedPreset {
        info,
        palette,
        fingerprint,
    })
}

fn load_local_preset(expected_id: &str, path: &Path) -> Result<ResolvedPreset> {
    let data = parse_local_preset_file(expected_id, path)?;
    materialize_local_preset(expected_id, path, data)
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
            TermonetError::Config(crate::i18n::render_tpl(
                crate::i18n::current().err.core.preset_invalid_slot_color,
                &[
                    ("{section}", section),
                    ("{field}", field),
                    ("{path}", &path.display().to_string()),
                    ("{err}", &err.display_current().to_string()),
                ],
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
    holiday: Option<HolidayId>,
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
            holiday: self.holiday,
        }
    }
}

const BUILTIN_SPECS: &[BuiltinPresetSpec] = &[
    BuiltinPresetSpec {
        id: "catppuccin",
        name: "Catppuccin",
        description: "Soothing pastel theme (Mocha dark / Latte light)",
        aliases: &["catppuccin-mocha", "catppuccin-latte", "mocha", "latte"],
        holiday: None,
        build: build_catppuccin,
    },
    BuiltinPresetSpec {
        id: "dracula",
        name: "Dracula",
        description: "High-contrast dark classic with Alucard light companion",
        aliases: &["dracula-dark", "alucard"],
        holiday: None,
        build: build_dracula,
    },
    BuiltinPresetSpec {
        id: "everforest",
        name: "Everforest",
        description: "Comfortable warm green forest palette (Dark / Light Medium)",
        aliases: &["everforest-dark", "everforest-light"],
        holiday: None,
        build: build_everforest,
    },
    BuiltinPresetSpec {
        id: "gruvbox",
        name: "Gruvbox",
        description: "Retro groove color scheme (Dark Medium / Light Medium)",
        aliases: &["gruvbox-dark", "gruvbox-light"],
        holiday: None,
        build: build_gruvbox,
    },
    BuiltinPresetSpec {
        id: "kanagawa",
        name: "Kanagawa",
        description: "Hokusai ink & paper inspired palette (Wave dark / Lotus light)",
        aliases: &["kanagawa-wave", "kanagawa-lotus"],
        holiday: None,
        build: build_kanagawa,
    },
    BuiltinPresetSpec {
        id: "midnight-spark",
        name: "Midnight Spark",
        description: "New Year midnight velvet & champagne spark palette (Midnight / Champagne)",
        aliases: &["midnight_spark", "champagne", "nye"],
        holiday: Some(HolidayId::NewYear),
        build: build_midnight_spark,
    },
    BuiltinPresetSpec {
        id: "nord",
        name: "Nord",
        description: "Arctic, north-bluish palette (Polar Night / Snow Storm)",
        aliases: &["nord-dark", "nord-light"],
        holiday: None,
        build: build_nord,
    },
    BuiltinPresetSpec {
        id: "one-dark",
        name: "One Dark",
        description: "Balanced Atom editor theme (One Dark / One Light)",
        aliases: &["onedark", "one_dark", "one-light"],
        holiday: None,
        build: build_one_dark,
    },
    BuiltinPresetSpec {
        id: "rose-pine",
        name: "Rosé Pine",
        description: "All natural pine, faux fur and soho vibes (Main dark / Dawn light)",
        aliases: &["rosepine", "rose_pine", "rose-pine-dawn"],
        holiday: None,
        build: build_rose_pine,
    },
    BuiltinPresetSpec {
        id: "solarized",
        name: "Solarized",
        description: "Precision 16-color symmetric palette (Dark / Light)",
        aliases: &["solarized-dark", "solarized-light"],
        holiday: None,
        build: build_solarized,
    },
    BuiltinPresetSpec {
        id: "spruce-gold",
        name: "Spruce & Gold",
        description: "Festive evergreen & warm garland gold palette (Evergreen / Frosty Pine)",
        aliases: &["spruce", "spruce_gold", "evergreen-gold", "new-year"],
        holiday: Some(HolidayId::NewYear),
        build: build_spruce_gold,
    },
    BuiltinPresetSpec {
        id: "tokyo-night",
        name: "Tokyo Night",
        description: "Clean theme inspired by Tokyo's neon lights (Night / Day)",
        aliases: &["tokyonight", "tokyo_night", "tokyo-night-day"],
        holiday: None,
        build: build_tokyo_night,
    },
    BuiltinPresetSpec {
        id: "winter-frost",
        name: "Winter Frost",
        description: "Crisp arctic midnight & glacial cyan palette (Polar Frost / Snow Crystal)",
        aliases: &[
            "frost",
            "winter_frost",
            "winter-frost-dark",
            "winter-frost-light",
        ],
        holiday: Some(HolidayId::NewYear),
        build: build_winter_frost,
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
        fingerprint: format!("builtin:{}:{BUILTIN_PRESET_VERSION}", spec.id),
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
            primary_container: rgb(0x473f5e),
            on_primary_container: rgb(0xf0e6ff),
            secondary: rgb(0xb4befe),
            on_secondary: rgb(0x11111b),
            secondary_container: rgb(0x3c425f),
            on_secondary_container: rgb(0xe4e8ff),
            tertiary: rgb(0x94e2d5),
            on_tertiary: rgb(0x11111b),
            error: rgb(0xf38ba8),
            on_error: rgb(0x11111b),
            surface: rgb(0x1e1e2e),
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
            primary_container: rgb(0xdcd0f2),
            on_primary_container: rgb(0x33185c),
            secondary: rgb(0x4e62d6),
            on_secondary: rgb(0xeff1f5),
            secondary_container: rgb(0xd7dcf5),
            on_secondary_container: rgb(0x1e2860),
            tertiary: rgb(0x127c82),
            on_tertiary: rgb(0xeff1f5),
            error: rgb(0xd20f39),
            on_error: rgb(0xeff1f5),
            surface: rgb(0xeff1f5),
            on_surface: rgb(0x4c4f69),
            surface_variant: rgb(0xdce0e8),
            on_surface_variant: rgb(0x5c5f77),
            background: rgb(0xeff1f5),
            on_background: rgb(0x4c4f69),
            outline: rgb(0x8c8fa1),
        },
        terminal: TerminalPalette {
            color0: rgb(0x313244),
            color1: rgb(0xf38ba8),
            color2: rgb(0xa6e3a1),
            color3: rgb(0xf9e2af),
            color4: rgb(0x89b4fa),
            color5: rgb(0xf5c2e7),
            color6: rgb(0x94e2d5),
            color7: rgb(0xa6adc8),
            color8: rgb(0x6c7086),
            color9: rgb(0xf37799),
            color10: rgb(0x89d88b),
            color11: rgb(0xebd391),
            color12: rgb(0x74a8fc),
            color13: rgb(0xf2aede),
            color14: rgb(0x6bd7ca),
            color15: rgb(0xbac2de),
            background: rgb(0x1e1e2e),
            foreground: rgb(0xcdd6f4),
            cursor: rgb(0xf5e0dc),
        },
        terminal_light: TerminalPalette {
            color0: rgb(0xbcc0cc),
            color1: rgb(0xd20f39),
            color2: rgb(0x3a9227),
            color3: rgb(0xb06c06),
            color4: rgb(0x1e66f5),
            color5: rgb(0xc948a8),
            color6: rgb(0x179299),
            color7: rgb(0x5c5f77),
            color8: rgb(0x6c6f85),
            color9: rgb(0xb00a2d),
            color10: rgb(0x2d781d),
            color11: rgb(0x945904),
            color12: rgb(0x124ecc),
            color13: rgb(0x8839ef),
            color14: rgb(0x0d7178),
            color15: rgb(0x4c4f69),
            background: rgb(0xeff1f5),
            foreground: rgb(0x4c4f69),
            cursor: rgb(0xdc8a78),
        },
    }
}

fn build_dracula() -> GeneratedPalette {
    GeneratedPalette {
        seed_color: rgb(0xbd93f9),
        dark: MaterialScheme {
            primary: rgb(0xbd93f9),
            on_primary: rgb(0x1e1f29),
            primary_container: rgb(0x4c4266),
            on_primary_container: rgb(0xf0e6ff),
            secondary: rgb(0xff79c6),
            on_secondary: rgb(0x1e1f29),
            secondary_container: rgb(0x573a53),
            on_secondary_container: rgb(0xffe4f4),
            tertiary: rgb(0x8be9fd),
            on_tertiary: rgb(0x1e1f29),
            error: rgb(0xff5555),
            on_error: rgb(0x1e1f29),
            surface: rgb(0x282a36),
            on_surface: rgb(0xf8f8f2),
            surface_variant: rgb(0x44475a),
            on_surface_variant: rgb(0xd6d9e8),
            background: rgb(0x282a36),
            on_background: rgb(0xf8f8f2),
            outline: rgb(0x6272a4),
        },
        light: MaterialScheme {
            primary: rgb(0x644ac9),
            on_primary: rgb(0xfffbeb),
            primary_container: rgb(0xddd4f5),
            on_primary_container: rgb(0x2b1d61),
            secondary: rgb(0xa3144d),
            on_secondary: rgb(0xfffbeb),
            secondary_container: rgb(0xf4d3df),
            on_secondary_container: rgb(0x4a0721),
            tertiary: rgb(0x036a96),
            on_tertiary: rgb(0xfffbeb),
            error: rgb(0xcb3a2a),
            on_error: rgb(0xfffbeb),
            surface: rgb(0xfffbeb),
            on_surface: rgb(0x1f1f1f),
            surface_variant: rgb(0xece8d8),
            on_surface_variant: rgb(0x4f4b3c),
            background: rgb(0xfffbeb),
            on_background: rgb(0x1f1f1f),
            outline: rgb(0x7d7761),
        },
        terminal: TerminalPalette {
            color0: rgb(0x21222c),
            color1: rgb(0xff5555),
            color2: rgb(0x50fa7b),
            color3: rgb(0xf1fa8c),
            color4: rgb(0xbd93f9),
            color5: rgb(0xff79c6),
            color6: rgb(0x8be9fd),
            color7: rgb(0xe2e2dc),
            color8: rgb(0x6272a4),
            color9: rgb(0xff6e6e),
            color10: rgb(0x69ff94),
            color11: rgb(0xffffa5),
            color12: rgb(0xd6acff),
            color13: rgb(0xff92df),
            color14: rgb(0xa4ffff),
            color15: rgb(0xffffff),
            background: rgb(0x282a36),
            foreground: rgb(0xf8f8f2),
            cursor: rgb(0xf8f8f2),
        },
        terminal_light: TerminalPalette {
            color0: rgb(0xe6e1ce),
            color1: rgb(0xcb3a2a),
            color2: rgb(0x14710a),
            color3: rgb(0x846e15),
            color4: rgb(0x644ac9),
            color5: rgb(0xa3144d),
            color6: rgb(0x036a96),
            color7: rgb(0x4a473d),
            color8: rgb(0x6c664b),
            color9: rgb(0xb02819),
            color10: rgb(0x0f5c07),
            color11: rgb(0x6e5a0b),
            color12: rgb(0x5037b0),
            color13: rgb(0x870c3d),
            color14: rgb(0x025478),
            color15: rgb(0x1f1f1f),
            background: rgb(0xfffbeb),
            foreground: rgb(0x1f1f1f),
            cursor: rgb(0x644ac9),
        },
    }
}

fn build_everforest() -> GeneratedPalette {
    GeneratedPalette {
        seed_color: rgb(0xa7c080),
        dark: MaterialScheme {
            primary: rgb(0xa7c080),
            on_primary: rgb(0x232a2e),
            primary_container: rgb(0x425047),
            on_primary_container: rgb(0xddecc6),
            secondary: rgb(0x7fbbb3),
            on_secondary: rgb(0x232a2e),
            secondary_container: rgb(0x3a515d),
            on_secondary_container: rgb(0xd2ece8),
            tertiary: rgb(0x83c092),
            on_tertiary: rgb(0x232a2e),
            error: rgb(0xe67e80),
            on_error: rgb(0x232a2e),
            surface: rgb(0x2d353b),
            on_surface: rgb(0xd3c6aa),
            surface_variant: rgb(0x3d484d),
            on_surface_variant: rgb(0xb9ad92),
            background: rgb(0x2d353b),
            on_background: rgb(0xd3c6aa),
            outline: rgb(0x7a8478),
        },
        light: MaterialScheme {
            primary: rgb(0x5b7300),
            on_primary: rgb(0xfdf6e3),
            primary_container: rgb(0xe2ebd0),
            on_primary_container: rgb(0x283500),
            secondary: rgb(0x28789e),
            on_secondary: rgb(0xfdf6e3),
            secondary_container: rgb(0xd9e8ee),
            on_secondary_container: rgb(0x133b4f),
            tertiary: rgb(0x24825f),
            on_tertiary: rgb(0xfdf6e3),
            error: rgb(0xc93734),
            on_error: rgb(0xfdf6e3),
            surface: rgb(0xfdf6e3),
            on_surface: rgb(0x5c6a72),
            surface_variant: rgb(0xefebd4),
            on_surface_variant: rgb(0x6f7d84),
            background: rgb(0xfdf6e3),
            on_background: rgb(0x5c6a72),
            outline: rgb(0x829181),
        },
        terminal: TerminalPalette {
            color0: rgb(0x343f44),
            color1: rgb(0xe67e80),
            color2: rgb(0xa7c080),
            color3: rgb(0xdbbc7f),
            color4: rgb(0x7fbbb3),
            color5: rgb(0xd699b6),
            color6: rgb(0x83c092),
            color7: rgb(0xd3c6aa),
            color8: rgb(0x859289),
            color9: rgb(0xf28f91),
            color10: rgb(0xb8d192),
            color11: rgb(0xebd094),
            color12: rgb(0x92ccc4),
            color13: rgb(0xe3acc7),
            color14: rgb(0x98d4a6),
            color15: rgb(0xe6dcc3),
            background: rgb(0x2d353b),
            foreground: rgb(0xd3c6aa),
            cursor: rgb(0xd3c6aa),
        },
        terminal_light: TerminalPalette {
            color0: rgb(0xefebd4),
            color1: rgb(0xd94340),
            color2: rgb(0x667d00),
            color3: rgb(0xa67600),
            color4: rgb(0x2c7ea8),
            color5: rgb(0xb84696),
            color6: rgb(0x24825f),
            color7: rgb(0x5c6a72),
            color8: rgb(0x7c8a7b),
            color9: rgb(0xb82b28),
            color10: rgb(0x516300),
            color11: rgb(0x875f00),
            color12: rgb(0x1f6287),
            color13: rgb(0x99327a),
            color14: rgb(0x18694a),
            color15: rgb(0x3c474d),
            background: rgb(0xfdf6e3),
            foreground: rgb(0x5c6a72),
            cursor: rgb(0x5c6a72),
        },
    }
}

fn build_gruvbox() -> GeneratedPalette {
    GeneratedPalette {
        seed_color: rgb(0xfabd2f),
        dark: MaterialScheme {
            primary: rgb(0xfabd2f),
            on_primary: rgb(0x282828),
            primary_container: rgb(0x574524),
            on_primary_container: rgb(0xfbf1c7),
            secondary: rgb(0x83a598),
            on_secondary: rgb(0x282828),
            secondary_container: rgb(0x374a44),
            on_secondary_container: rgb(0xebdbb2),
            tertiary: rgb(0x8ec07c),
            on_tertiary: rgb(0x282828),
            error: rgb(0xfb4934),
            on_error: rgb(0x282828),
            surface: rgb(0x282828),
            on_surface: rgb(0xebdbb2),
            surface_variant: rgb(0x3c3836),
            on_surface_variant: rgb(0xd5c4a1),
            background: rgb(0x282828),
            on_background: rgb(0xebdbb2),
            outline: rgb(0x7c6f64),
        },
        light: MaterialScheme {
            primary: rgb(0xb57614),
            on_primary: rgb(0x1d2021),
            primary_container: rgb(0xecd99e),
            on_primary_container: rgb(0x3c2602),
            secondary: rgb(0x076678),
            on_secondary: rgb(0xfbf1c7),
            secondary_container: rgb(0xd4dfcf),
            on_secondary_container: rgb(0x073842),
            tertiary: rgb(0x427b58),
            on_tertiary: rgb(0xfbf1c7),
            error: rgb(0x9d0006),
            on_error: rgb(0xfbf1c7),
            surface: rgb(0xfbf1c7),
            on_surface: rgb(0x3c3836),
            surface_variant: rgb(0xebdbb2),
            on_surface_variant: rgb(0x504945),
            background: rgb(0xfbf1c7),
            on_background: rgb(0x3c3836),
            outline: rgb(0x7c6f64),
        },
        terminal: TerminalPalette {
            color0: rgb(0x1d2021),
            color1: rgb(0xe04637),
            color2: rgb(0x98971a),
            color3: rgb(0xd79921),
            color4: rgb(0x56999c),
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
            color0: rgb(0xebdbb2),
            color1: rgb(0xcc241d),
            color2: rgb(0x7e7d12),
            color3: rgb(0xb57614),
            color4: rgb(0x367073),
            color5: rgb(0x9c4a72),
            color6: rgb(0x4e8050),
            color7: rgb(0x504945),
            color8: rgb(0x7c6f64),
            color9: rgb(0x9d0006),
            color10: rgb(0x5f5b08),
            color11: rgb(0x8f5b0b),
            color12: rgb(0x076678),
            color13: rgb(0x8f3f71),
            color14: rgb(0x427b58),
            color15: rgb(0x282828),
            background: rgb(0xfbf1c7),
            foreground: rgb(0x3c3836),
            cursor: rgb(0xb57614),
        },
    }
}

fn build_kanagawa() -> GeneratedPalette {
    GeneratedPalette {
        seed_color: rgb(0x7e9cd8),
        dark: MaterialScheme {
            primary: rgb(0x7e9cd8),
            on_primary: rgb(0x16161d),
            primary_container: rgb(0x2d4f67),
            on_primary_container: rgb(0xdcd7ba),
            secondary: rgb(0x957fb8),
            on_secondary: rgb(0x16161d),
            secondary_container: rgb(0x3a344c),
            on_secondary_container: rgb(0xe2d9f3),
            tertiary: rgb(0x7aa89f),
            on_tertiary: rgb(0x16161d),
            error: rgb(0xe46876),
            on_error: rgb(0x16161d),
            surface: rgb(0x1f1f28),
            on_surface: rgb(0xdcd7ba),
            surface_variant: rgb(0x2a2a37),
            on_surface_variant: rgb(0xc8c093),
            background: rgb(0x1f1f28),
            on_background: rgb(0xdcd7ba),
            outline: rgb(0x54546d),
        },
        light: MaterialScheme {
            primary: rgb(0x4d699b),
            on_primary: rgb(0xf2ecbc),
            primary_container: rgb(0xc7d7e0),
            on_primary_container: rgb(0x25344f),
            secondary: rgb(0x624c83),
            on_secondary: rgb(0xf2ecbc),
            secondary_container: rgb(0xd8d0e3),
            on_secondary_container: rgb(0x35274a),
            tertiary: rgb(0x487a8c),
            on_tertiary: rgb(0xf2ecbc),
            error: rgb(0xc84053),
            on_error: rgb(0xf2ecbc),
            surface: rgb(0xf2ecbc),
            on_surface: rgb(0x43436c),
            surface_variant: rgb(0xe5ddb0),
            on_surface_variant: rgb(0x545464),
            background: rgb(0xf2ecbc),
            on_background: rgb(0x43436c),
            outline: rgb(0x8a8980),
        },
        terminal: TerminalPalette {
            color0: rgb(0x16161d),
            color1: rgb(0xd24b4e),
            color2: rgb(0x76946a),
            color3: rgb(0xc0a36e),
            color4: rgb(0x7e9cd8),
            color5: rgb(0x957fb8),
            color6: rgb(0x6a9589),
            color7: rgb(0xc8c093),
            color8: rgb(0x727169),
            color9: rgb(0xe82424),
            color10: rgb(0x98bb6c),
            color11: rgb(0xe6c384),
            color12: rgb(0x7fb4ca),
            color13: rgb(0xb09bd4),
            color14: rgb(0x7aa89f),
            color15: rgb(0xdcd7ba),
            background: rgb(0x1f1f28),
            foreground: rgb(0xdcd7ba),
            cursor: rgb(0xc8c093),
        },
        terminal_light: TerminalPalette {
            color0: rgb(0xd5cea3),
            color1: rgb(0xc84053),
            color2: rgb(0x6f894e),
            color3: rgb(0x77713f),
            color4: rgb(0x4d699b),
            color5: rgb(0xb35b79),
            color6: rgb(0x597b75),
            color7: rgb(0x545464),
            color8: rgb(0x716e61),
            color9: rgb(0xa82e40),
            color10: rgb(0x59733b),
            color11: rgb(0x635d2c),
            color12: rgb(0x3b5584),
            color13: rgb(0x994361),
            color14: rgb(0x456660),
            color15: rgb(0x43436c),
            background: rgb(0xf2ecbc),
            foreground: rgb(0x43436c),
            cursor: rgb(0x43436c),
        },
    }
}

fn build_nord() -> GeneratedPalette {
    GeneratedPalette {
        seed_color: rgb(0x88c0d0),
        dark: MaterialScheme {
            primary: rgb(0x88c0d0),
            on_primary: rgb(0x2e3440),
            primary_container: rgb(0x3d5260),
            on_primary_container: rgb(0xe5eff4),
            secondary: rgb(0x81a1c1),
            on_secondary: rgb(0x2e3440),
            secondary_container: rgb(0x3d4859),
            on_secondary_container: rgb(0xe5e9f0),
            tertiary: rgb(0x8fbcbb),
            on_tertiary: rgb(0x2e3440),
            error: rgb(0xd06f79),
            on_error: rgb(0x232831),
            surface: rgb(0x2e3440),
            on_surface: rgb(0xeceff4),
            surface_variant: rgb(0x3b4252),
            on_surface_variant: rgb(0xd8dee9),
            background: rgb(0x2e3440),
            on_background: rgb(0xeceff4),
            outline: rgb(0x4c566a),
        },
        light: MaterialScheme {
            primary: rgb(0x5e81ac),
            on_primary: rgb(0x171c26),
            primary_container: rgb(0xcfdae8),
            on_primary_container: rgb(0x233347),
            secondary: rgb(0x4c6f91),
            on_secondary: rgb(0xeceff4),
            secondary_container: rgb(0xd3dde8),
            on_secondary_container: rgb(0x233347),
            tertiary: rgb(0x42706f),
            on_tertiary: rgb(0xeceff4),
            error: rgb(0xb34b55),
            on_error: rgb(0xeceff4),
            surface: rgb(0xeceff4),
            on_surface: rgb(0x2e3440),
            surface_variant: rgb(0xd8dee9),
            on_surface_variant: rgb(0x434c5e),
            background: rgb(0xeceff4),
            on_background: rgb(0x2e3440),
            outline: rgb(0x7b88a1),
        },
        terminal: TerminalPalette {
            color0: rgb(0x3b4252),
            color1: rgb(0xbf616a),
            color2: rgb(0xa3be8c),
            color3: rgb(0xebcb8b),
            color4: rgb(0x81a1c1),
            color5: rgb(0xb48ead),
            color6: rgb(0x88c0d0),
            color7: rgb(0xd8dee9),
            color8: rgb(0x687691),
            color9: rgb(0xd6747e),
            color10: rgb(0xb4cf9d),
            color11: rgb(0xf5db9d),
            color12: rgb(0x95b5d4),
            color13: rgb(0xc8a3c1),
            color14: rgb(0x8fbcbb),
            color15: rgb(0xeceff4),
            background: rgb(0x2e3440),
            foreground: rgb(0xd8dee9),
            cursor: rgb(0xd8dee9),
        },
        terminal_light: TerminalPalette {
            color0: rgb(0xd8dee9),
            color1: rgb(0xb34b55),
            color2: rgb(0x5b7c4f),
            color3: rgb(0x8f6b24),
            color4: rgb(0x5e81ac),
            color5: rgb(0x8f5b87),
            color6: rgb(0x42706f),
            color7: rgb(0x434c5e),
            color8: rgb(0x4c566a),
            color9: rgb(0x993842),
            color10: rgb(0x47633c),
            color11: rgb(0x755517),
            color12: rgb(0x46668f),
            color13: rgb(0x75456e),
            color14: rgb(0x305958),
            color15: rgb(0x2e3440),
            background: rgb(0xeceff4),
            foreground: rgb(0x2e3440),
            cursor: rgb(0x5e81ac),
        },
    }
}

fn build_one_dark() -> GeneratedPalette {
    GeneratedPalette {
        seed_color: rgb(0x61afef),
        dark: MaterialScheme {
            primary: rgb(0x61afef),
            on_primary: rgb(0x1e2127),
            primary_container: rgb(0x2f4358),
            on_primary_container: rgb(0xd7ecfc),
            secondary: rgb(0xc678dd),
            on_secondary: rgb(0x1e2127),
            secondary_container: rgb(0x473752),
            on_secondary_container: rgb(0xf2dcf9),
            tertiary: rgb(0x56b6c2),
            on_tertiary: rgb(0x1e2127),
            error: rgb(0xe06c75),
            on_error: rgb(0x1e2127),
            surface: rgb(0x282c34),
            on_surface: rgb(0xabb2bf),
            surface_variant: rgb(0x333842),
            on_surface_variant: rgb(0x9da5b4),
            background: rgb(0x282c34),
            on_background: rgb(0xabb2bf),
            outline: rgb(0x5c6370),
        },
        light: MaterialScheme {
            primary: rgb(0x4078f2),
            on_primary: rgb(0xfafafa),
            primary_container: rgb(0xd8e4fc),
            on_primary_container: rgb(0x163370),
            secondary: rgb(0xa626a4),
            on_secondary: rgb(0xfafafa),
            secondary_container: rgb(0xeed6ee),
            on_secondary_container: rgb(0x4d0d4c),
            tertiary: rgb(0x0184bc),
            on_tertiary: rgb(0xfafafa),
            error: rgb(0xca1243),
            on_error: rgb(0xfafafa),
            surface: rgb(0xfafafa),
            on_surface: rgb(0x383a42),
            surface_variant: rgb(0xeaeaeb),
            on_surface_variant: rgb(0x5c5f6b),
            background: rgb(0xfafafa),
            on_background: rgb(0x383a42),
            outline: rgb(0xa0a1a7),
        },
        terminal: TerminalPalette {
            color0: rgb(0x21252b),
            color1: rgb(0xe06c75),
            color2: rgb(0x98c379),
            color3: rgb(0xe5c07b),
            color4: rgb(0x61afef),
            color5: rgb(0xc678dd),
            color6: rgb(0x56b6c2),
            color7: rgb(0xabb2bf),
            color8: rgb(0x636b78),
            color9: rgb(0xe88388),
            color10: rgb(0xa8d28b),
            color11: rgb(0xefd093),
            color12: rgb(0x7bc0f7),
            color13: rgb(0xd48ee8),
            color14: rgb(0x6ec8d3),
            color15: rgb(0xd7dae0),
            background: rgb(0x282c34),
            foreground: rgb(0xabb2bf),
            cursor: rgb(0x528bff),
        },
        terminal_light: TerminalPalette {
            color0: rgb(0xe5e5e6),
            color1: rgb(0xe45649),
            color2: rgb(0x50a14f),
            color3: rgb(0x986801),
            color4: rgb(0x4078f2),
            color5: rgb(0xa626a4),
            color6: rgb(0x0184bc),
            color7: rgb(0x4f525e),
            color8: rgb(0x696c77),
            color9: rgb(0xca1243),
            color10: rgb(0x3b853a),
            color11: rgb(0x7d5400),
            color12: rgb(0x255cd4),
            color13: rgb(0x851883),
            color14: rgb(0x006b99),
            color15: rgb(0x24262b),
            background: rgb(0xfafafa),
            foreground: rgb(0x383a42),
            cursor: rgb(0x526fff),
        },
    }
}

fn build_rose_pine() -> GeneratedPalette {
    GeneratedPalette {
        seed_color: rgb(0xc4a7e7),
        dark: MaterialScheme {
            primary: rgb(0xc4a7e7),
            on_primary: rgb(0x191724),
            primary_container: rgb(0x3e3552),
            on_primary_container: rgb(0xece4fa),
            secondary: rgb(0xebbcba),
            on_secondary: rgb(0x191724),
            secondary_container: rgb(0x473944),
            on_secondary_container: rgb(0xfae8e7),
            tertiary: rgb(0x9ccfd8),
            on_tertiary: rgb(0x191724),
            error: rgb(0xeb6f92),
            on_error: rgb(0x191724),
            surface: rgb(0x191724),
            on_surface: rgb(0xe0def4),
            surface_variant: rgb(0x26233a),
            on_surface_variant: rgb(0x908caa),
            background: rgb(0x191724),
            on_background: rgb(0xe0def4),
            outline: rgb(0x6e6a86),
        },
        light: MaterialScheme {
            primary: rgb(0x785d99),
            on_primary: rgb(0xfaf4ed),
            primary_container: rgb(0xe5dcf0),
            on_primary_container: rgb(0x3b2b50),
            secondary: rgb(0x286983),
            on_secondary: rgb(0xfaf4ed),
            secondary_container: rgb(0xd4e3e8),
            on_secondary_container: rgb(0x143b4a),
            tertiary: rgb(0x3f7e8a),
            on_tertiary: rgb(0xfaf4ed),
            error: rgb(0xb4637a),
            on_error: rgb(0xfaf4ed),
            surface: rgb(0xfaf4ed),
            on_surface: rgb(0x575279),
            surface_variant: rgb(0xf2e9e1),
            on_surface_variant: rgb(0x797593),
            background: rgb(0xfaf4ed),
            on_background: rgb(0x575279),
            outline: rgb(0x9893a5),
        },
        terminal: TerminalPalette {
            color0: rgb(0x26233a),
            color1: rgb(0xeb6f92),
            color2: rgb(0x3e8fb0),
            color3: rgb(0xf6c177),
            color4: rgb(0x9ccfd8),
            color5: rgb(0xc4a7e7),
            color6: rgb(0xebbcba),
            color7: rgb(0xc8c4df),
            color8: rgb(0x6e6a86),
            color9: rgb(0xf28ba8),
            color10: rgb(0x56a5c4),
            color11: rgb(0xfad195),
            color12: rgb(0xb4e0e8),
            color13: rgb(0xd4bdf0),
            color14: rgb(0xf5d0ce),
            color15: rgb(0xe0def4),
            background: rgb(0x191724),
            foreground: rgb(0xe0def4),
            cursor: rgb(0x908caa),
        },
        terminal_light: TerminalPalette {
            color0: rgb(0xf2e9e1),
            color1: rgb(0xb4637a),
            color2: rgb(0x286983),
            color3: rgb(0xb5731a),
            color4: rgb(0x47838f),
            color5: rgb(0x7f6699),
            color6: rgb(0xb86662),
            color7: rgb(0x6e698c),
            color8: rgb(0x797593),
            color9: rgb(0x9b4860),
            color10: rgb(0x1c5066),
            color11: rgb(0x945b0e),
            color12: rgb(0x346873),
            color13: rgb(0x644b7d),
            color14: rgb(0x9c4d49),
            color15: rgb(0x433f61),
            background: rgb(0xfaf4ed),
            foreground: rgb(0x575279),
            cursor: rgb(0x907aa9),
        },
    }
}

fn build_solarized() -> GeneratedPalette {
    GeneratedPalette {
        seed_color: rgb(0x268bd2),
        dark: MaterialScheme {
            primary: rgb(0x268bd2),
            on_primary: rgb(0x001f27),
            primary_container: rgb(0x0b485b),
            on_primary_container: rgb(0xd5eefc),
            secondary: rgb(0x2aa198),
            on_secondary: rgb(0x002b36),
            secondary_container: rgb(0x0d4b51),
            on_secondary_container: rgb(0xd2f3f0),
            tertiary: rgb(0xb58900),
            on_tertiary: rgb(0x002b36),
            error: rgb(0xdc322f),
            on_error: rgb(0xfdf6e3),
            surface: rgb(0x002b36),
            on_surface: rgb(0x93a1a1),
            surface_variant: rgb(0x073642),
            on_surface_variant: rgb(0x839496),
            background: rgb(0x002b36),
            on_background: rgb(0x93a1a1),
            outline: rgb(0x586e75),
        },
        light: MaterialScheme {
            primary: rgb(0x2076b3),
            on_primary: rgb(0xfdf6e3),
            primary_container: rgb(0xd6e7ec),
            on_primary_container: rgb(0x0b3a54),
            secondary: rgb(0x1f8079),
            on_secondary: rgb(0xfdf6e3),
            secondary_container: rgb(0xd6ebe6),
            on_secondary_container: rgb(0x0c3d39),
            tertiary: rgb(0x947000),
            on_tertiary: rgb(0xfdf6e3),
            error: rgb(0xc92825),
            on_error: rgb(0xfdf6e3),
            surface: rgb(0xfdf6e3),
            on_surface: rgb(0x586e75),
            surface_variant: rgb(0xeee8d5),
            on_surface_variant: rgb(0x657b83),
            background: rgb(0xfdf6e3),
            on_background: rgb(0x586e75),
            outline: rgb(0x839496),
        },
        terminal: TerminalPalette {
            color0: rgb(0x073642),
            color1: rgb(0xdc322f),
            color2: rgb(0x859900),
            color3: rgb(0xb58900),
            color4: rgb(0x268bd2),
            color5: rgb(0xd33682),
            color6: rgb(0x2aa198),
            color7: rgb(0xeee8d5),
            color8: rgb(0x586e75),
            color9: rgb(0xcb4b16),
            color10: rgb(0x9db30c),
            color11: rgb(0xcca00e),
            color12: rgb(0x49a4e6),
            color13: rgb(0x6c71c4),
            color14: rgb(0x42bfb6),
            color15: rgb(0xfdf6e3),
            background: rgb(0x002b36),
            foreground: rgb(0x93a1a1),
            cursor: rgb(0x93a1a1),
        },
        terminal_light: TerminalPalette {
            color0: rgb(0xeee8d5),
            color1: rgb(0xdc322f),
            color2: rgb(0x728500),
            color3: rgb(0x997400),
            color4: rgb(0x268bd2),
            color5: rgb(0xd33682),
            color6: rgb(0x1f857d),
            color7: rgb(0x657b83),
            color8: rgb(0x657b83),
            color9: rgb(0xcb4b16),
            color10: rgb(0x5c6b00),
            color11: rgb(0x7d5f00),
            color12: rgb(0x1a6da8),
            color13: rgb(0x6c71c4),
            color14: rgb(0x156b64),
            color15: rgb(0x073642),
            background: rgb(0xfdf6e3),
            foreground: rgb(0x586e75),
            cursor: rgb(0x586e75),
        },
    }
}

fn build_tokyo_night() -> GeneratedPalette {
    GeneratedPalette {
        seed_color: rgb(0x7aa2f7),
        dark: MaterialScheme {
            primary: rgb(0x7aa2f7),
            on_primary: rgb(0x15161e),
            primary_container: rgb(0x283b60),
            on_primary_container: rgb(0xd7e3ff),
            secondary: rgb(0xbb9af7),
            on_secondary: rgb(0x15161e),
            secondary_container: rgb(0x373152),
            on_secondary_container: rgb(0xe8ddff),
            tertiary: rgb(0x7dcfff),
            on_tertiary: rgb(0x15161e),
            error: rgb(0xf7768e),
            on_error: rgb(0x15161e),
            surface: rgb(0x1a1b26),
            on_surface: rgb(0xc0caf5),
            surface_variant: rgb(0x292e42),
            on_surface_variant: rgb(0xa9b1d6),
            background: rgb(0x1a1b26),
            on_background: rgb(0xc0caf5),
            outline: rgb(0x565f89),
        },
        light: MaterialScheme {
            primary: rgb(0x2e7de9),
            on_primary: rgb(0xffffff),
            primary_container: rgb(0xb7c9ec),
            on_primary_container: rgb(0x163063),
            secondary: rgb(0x9854f1),
            on_secondary: rgb(0xffffff),
            secondary_container: rgb(0xd4c4ee),
            on_secondary_container: rgb(0x3e1973),
            tertiary: rgb(0x007197),
            on_tertiary: rgb(0xe1e2e7),
            error: rgb(0xe02058),
            on_error: rgb(0xffffff),
            surface: rgb(0xe1e2e7),
            on_surface: rgb(0x2c3556),
            surface_variant: rgb(0xd0d3e0),
            on_surface_variant: rgb(0x4d5d96),
            background: rgb(0xe1e2e7),
            on_background: rgb(0x2c3556),
            outline: rgb(0x71799e),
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
            color8: rgb(0x565f89),
            color9: rgb(0xff899d),
            color10: rgb(0xb2df82),
            color11: rgb(0xf0c27d),
            color12: rgb(0x94b5fc),
            color13: rgb(0xccaefc),
            color14: rgb(0x9be0ff),
            color15: rgb(0xc0caf5),
            background: rgb(0x1a1b26),
            foreground: rgb(0xc0caf5),
            cursor: rgb(0xc0caf5),
        },
        terminal_light: TerminalPalette {
            color0: rgb(0xc4c8da),
            color1: rgb(0xd92359),
            color2: rgb(0x4c6631),
            color3: rgb(0x7c5e32),
            color4: rgb(0x2e7de9),
            color5: rgb(0x8a44e3),
            color6: rgb(0x007197),
            color7: rgb(0x4d5d96),
            color8: rgb(0x6172b0),
            color9: rgb(0xb81444),
            color10: rgb(0x3b5224),
            color11: rgb(0x614822),
            color12: rgb(0x1d5fc2),
            color13: rgb(0x6f2cc7),
            color14: rgb(0x005878),
            color15: rgb(0x2c3556),
            background: rgb(0xe1e2e7),
            foreground: rgb(0x2c3556),
            cursor: rgb(0x3760bf),
        },
    }
}

fn build_winter_frost() -> GeneratedPalette {
    GeneratedPalette {
        seed_color: rgb(0x7ce0f7),
        dark: MaterialScheme {
            primary: rgb(0x7ce0f7),
            on_primary: rgb(0x0a141d),
            primary_container: rgb(0x1b3c4f),
            on_primary_container: rgb(0xdbf6ff),
            secondary: rgb(0x9fc5f8),
            on_secondary: rgb(0x0b1522),
            secondary_container: rgb(0x273a58),
            on_secondary_container: rgb(0xe4efff),
            tertiary: rgb(0x88ecd4),
            on_tertiary: rgb(0x091916),
            error: rgb(0xf48da0),
            on_error: rgb(0x180a0e),
            surface: rgb(0x0f1722),
            on_surface: rgb(0xe2eef9),
            surface_variant: rgb(0x1c2a3a),
            on_surface_variant: rgb(0xb8cde0),
            background: rgb(0x0f1722),
            on_background: rgb(0xe2eef9),
            outline: rgb(0x637b94),
        },
        light: MaterialScheme {
            primary: rgb(0x0b6796),
            on_primary: rgb(0xffffff),
            primary_container: rgb(0xc4e5f5),
            on_primary_container: rgb(0x062f47),
            secondary: rgb(0x3b5998),
            on_secondary: rgb(0xffffff),
            secondary_container: rgb(0xcfdaf0),
            on_secondary_container: rgb(0x18274c),
            tertiary: rgb(0x0d746d),
            on_tertiary: rgb(0xffffff),
            error: rgb(0xc22749),
            on_error: rgb(0xffffff),
            surface: rgb(0xf3f8fc),
            on_surface: rgb(0x162433),
            surface_variant: rgb(0xdce7f2),
            on_surface_variant: rgb(0x3b5066),
            background: rgb(0xf3f8fc),
            on_background: rgb(0x162433),
            outline: rgb(0x6a8096),
        },
        terminal: TerminalPalette {
            color0: rgb(0x1c2a3a),
            color1: rgb(0xf48da0),
            color2: rgb(0x88e2b8),
            color3: rgb(0xf2d08a),
            color4: rgb(0x7ce0f7),
            color5: rgb(0xb8b8f8),
            color6: rgb(0x88ecd4),
            color7: rgb(0xc7daed),
            color8: rgb(0x637b94),
            color9: rgb(0xffa6b6),
            color10: rgb(0xa3f0cc),
            color11: rgb(0xf9dfa6),
            color12: rgb(0x9ceaff),
            color13: rgb(0xceceff),
            color14: rgb(0xa6f7e4),
            color15: rgb(0xeaf4fc),
            background: rgb(0x0f1722),
            foreground: rgb(0xe2eef9),
            cursor: rgb(0x7ce0f7),
        },
        terminal_light: TerminalPalette {
            color0: rgb(0xd0deeb),
            color1: rgb(0xb82244),
            color2: rgb(0x1b6e4b),
            color3: rgb(0x855c14),
            color4: rgb(0x0b6796),
            color5: rgb(0x5248a8),
            color6: rgb(0x0d746d),
            color7: rgb(0x3b5066),
            color8: rgb(0x546b82),
            color9: rgb(0x961634),
            color10: rgb(0x125438),
            color11: rgb(0x69470b),
            color12: rgb(0x064f75),
            color13: rgb(0x3d348a),
            color14: rgb(0x075953),
            color15: rgb(0x162433),
            background: rgb(0xf3f8fc),
            foreground: rgb(0x162433),
            cursor: rgb(0x0b6796),
        },
    }
}

fn build_spruce_gold() -> GeneratedPalette {
    GeneratedPalette {
        seed_color: rgb(0xf2c566),
        dark: MaterialScheme {
            primary: rgb(0xf2c566),
            on_primary: rgb(0x1d1607),
            primary_container: rgb(0x47391a),
            on_primary_container: rgb(0xfef0cb),
            secondary: rgb(0x8fd1a6),
            on_secondary: rgb(0x0b1c12),
            secondary_container: rgb(0x213c2d),
            on_secondary_container: rgb(0xdcf5e4),
            tertiary: rgb(0xf08a8a),
            on_tertiary: rgb(0x210a0b),
            error: rgb(0xf48484),
            on_error: rgb(0x210909),
            surface: rgb(0x101c18),
            on_surface: rgb(0xe8efe9),
            surface_variant: rgb(0x1d2e28),
            on_surface_variant: rgb(0xbacbc0),
            background: rgb(0x101c18),
            on_background: rgb(0xe8efe9),
            outline: rgb(0x688074),
        },
        light: MaterialScheme {
            primary: rgb(0x1e6b45),
            on_primary: rgb(0xffffff),
            primary_container: rgb(0xc8e3d2),
            on_primary_container: rgb(0x0b331f),
            secondary: rgb(0x875400),
            on_secondary: rgb(0xffffff),
            secondary_container: rgb(0xeedbbb),
            on_secondary_container: rgb(0x3b2300),
            tertiary: rgb(0xa82d3e),
            on_tertiary: rgb(0xffffff),
            error: rgb(0xba2538),
            on_error: rgb(0xffffff),
            surface: rgb(0xf6f4ec),
            on_surface: rgb(0x192820),
            surface_variant: rgb(0xe3e6da),
            on_surface_variant: rgb(0x3f5448),
            background: rgb(0xf6f4ec),
            on_background: rgb(0x192820),
            outline: rgb(0x6d7d73),
        },
        terminal: TerminalPalette {
            color0: rgb(0x1d2e28),
            color1: rgb(0xf08a8a),
            color2: rgb(0x8fd1a6),
            color3: rgb(0xf2c566),
            color4: rgb(0x7cc4cf),
            color5: rgb(0xd7a8df),
            color6: rgb(0x84d8c4),
            color7: rgb(0xcad9cf),
            color8: rgb(0x688074),
            color9: rgb(0xffa4a4),
            color10: rgb(0xabe3be),
            color11: rgb(0xfbd888),
            color12: rgb(0x98dae4),
            color13: rgb(0xe7c2ee),
            color14: rgb(0xa1ead9),
            color15: rgb(0xf0f6f1),
            background: rgb(0x101c18),
            foreground: rgb(0xe8efe9),
            cursor: rgb(0xf2c566),
        },
        terminal_light: TerminalPalette {
            color0: rgb(0xd8ddd0),
            color1: rgb(0xa82d3e),
            color2: rgb(0x1e6b45),
            color3: rgb(0x875400),
            color4: rgb(0x1b5e7a),
            color5: rgb(0x7a3e82),
            color6: rgb(0x166b63),
            color7: rgb(0x3f5448),
            color8: rgb(0x586e62),
            color9: rgb(0x871f2e),
            color10: rgb(0x144f32),
            color11: rgb(0x693f00),
            color12: rgb(0x11475e),
            color13: rgb(0x5e2b66),
            color14: rgb(0x0d524c),
            color15: rgb(0x192820),
            background: rgb(0xf6f4ec),
            foreground: rgb(0x192820),
            cursor: rgb(0x1e6b45),
        },
    }
}

fn build_midnight_spark() -> GeneratedPalette {
    GeneratedPalette {
        seed_color: rgb(0xf5cf7a),
        dark: MaterialScheme {
            primary: rgb(0xf5cf7a),
            on_primary: rgb(0x1d1708),
            primary_container: rgb(0x473a20),
            on_primary_container: rgb(0xfff1cf),
            secondary: rgb(0xb4a7f5),
            on_secondary: rgb(0x141029),
            secondary_container: rgb(0x342f59),
            on_secondary_container: rgb(0xeae6ff),
            tertiary: rgb(0xf394a6),
            on_tertiary: rgb(0x210c11),
            error: rgb(0xf58496),
            on_error: rgb(0x21090e),
            surface: rgb(0x131426),
            on_surface: rgb(0xeaebf8),
            surface_variant: rgb(0x232542),
            on_surface_variant: rgb(0xc2c4df),
            background: rgb(0x131426),
            on_background: rgb(0xeaebf8),
            outline: rgb(0x6f7296),
        },
        light: MaterialScheme {
            primary: rgb(0x4642a8),
            on_primary: rgb(0xffffff),
            primary_container: rgb(0xd3d1f4),
            on_primary_container: rgb(0x1b1957),
            secondary: rgb(0x825408),
            on_secondary: rgb(0xffffff),
            secondary_container: rgb(0xf0dfc2),
            on_secondary_container: rgb(0x382200),
            tertiary: rgb(0xa82e4a),
            on_tertiary: rgb(0xffffff),
            error: rgb(0xbd2442),
            on_error: rgb(0xffffff),
            surface: rgb(0xf8f4ee),
            on_surface: rgb(0x1c1d33),
            surface_variant: rgb(0xe8e0d8),
            on_surface_variant: rgb(0x4a4c6b),
            background: rgb(0xf8f4ee),
            on_background: rgb(0x1c1d33),
            outline: rgb(0x78768f),
        },
        terminal: TerminalPalette {
            color0: rgb(0x232542),
            color1: rgb(0xf394a6),
            color2: rgb(0x95dcaf),
            color3: rgb(0xf5cf7a),
            color4: rgb(0x8eb8f8),
            color5: rgb(0xb4a7f5),
            color6: rgb(0x84dfea),
            color7: rgb(0xcfd1eb),
            color8: rgb(0x6f7296),
            color9: rgb(0xffaebd),
            color10: rgb(0xb0ecc6),
            color11: rgb(0xfde19c),
            color12: rgb(0xabccff),
            color13: rgb(0xcbc1ff),
            color14: rgb(0xa2edf7),
            color15: rgb(0xf3f4fc),
            background: rgb(0x131426),
            foreground: rgb(0xeaebf8),
            cursor: rgb(0xf5cf7a),
        },
        terminal_light: TerminalPalette {
            color0: rgb(0xdfd7ce),
            color1: rgb(0xa82e4a),
            color2: rgb(0x226e49),
            color3: rgb(0x825408),
            color4: rgb(0x315ca8),
            color5: rgb(0x5d3fa6),
            color6: rgb(0x106a78),
            color7: rgb(0x4a4c6b),
            color8: rgb(0x636587),
            color9: rgb(0x8a1f38),
            color10: rgb(0x175235),
            color11: rgb(0x664004),
            color12: rgb(0x21468a),
            color13: rgb(0x462b87),
            color14: rgb(0x09515c),
            color15: rgb(0x1c1d33),
            background: rgb(0xf8f4ee),
            foreground: rgb(0x1c1d33),
            cursor: rgb(0x4642a8),
        },
    }
}

#[cfg(test)]
#[path = "presets_test.rs"]
mod tests;
