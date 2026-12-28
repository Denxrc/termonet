//! Registry data models, validation helpers, and version checks.

#[cfg(feature = "registry")]
use crate::error::{Result, TermonetError};
#[cfg(feature = "registry")]
use crate::template::{PatchFormat, ThemeCondition, WriteMode};
#[cfg(feature = "registry")]
use serde::{Deserialize, Serialize};
#[cfg(feature = "registry")]
use sha2::{Digest, Sha256};

#[cfg(feature = "registry")]
fn default_true() -> bool {
    true
}

#[cfg(feature = "registry")]
fn default_schema_version() -> u32 {
    1
}

/// Repository source definition stored in `~/.config/termonet/repos/*.toml`.
#[cfg(feature = "registry")]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepoConfig {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub priority: i32,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// Remote `registry.toml` catalog manifest.
#[cfg(feature = "registry")]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryManifest {
    pub schema_version: u32,
    #[serde(default)]
    pub programs: Vec<RegistryProgram>,
}

/// Additional template asset bundled with a v2 registry package.
#[cfg(feature = "registry")]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryTemplateAsset {
    pub path: String,
    #[serde(default)]
    pub filename: Option<String>,
    pub version: u32,
    pub sha256: String,
}

#[cfg(feature = "registry")]
impl RegistryTemplateAsset {
    /// Returns the validated single-segment local filename under `templates/`.
    pub fn local_filename(&self) -> Result<&str> {
        let candidate = match self.filename.as_deref() {
            Some(explicit) => explicit,
            None => self.path.rsplit('/').next().unwrap_or(""),
        };
        sanitize_single_filename(candidate)
    }
}

/// Single application entry inside `registry.toml`.
#[cfg(feature = "registry")]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryProgram {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub description_ru: String,
    pub rule: String,
    #[serde(default)]
    pub template: String,
    pub rule_version: u32,
    #[serde(default)]
    pub template_version: u32,
    pub min_termonet_version: String,
    pub rule_sha256: String,
    #[serde(default)]
    pub template_sha256: String,
    #[serde(default)]
    pub extra_templates: Vec<RegistryTemplateAsset>,
}

/// Local manifest tracking registry-installed programs (`~/.local/state/termonet/installed.toml`).
#[cfg(feature = "registry")]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct InstalledManifest {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub installed: Vec<InstalledEntry>,
}

/// Tracked additional template file stored under `templates/` for an installed package.
#[cfg(feature = "registry")]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledTemplateAsset {
    pub file: String,
    pub version: u32,
    pub sha256: String,
}

/// Validated extra template file buffered in memory prior to atomic installation.
#[cfg(feature = "registry")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedTemplateFile {
    pub local_filename: String,
    pub version: u32,
    pub sha256: String,
    pub bytes: Vec<u8>,
}

/// Tracked installation record for a single program.
#[cfg(feature = "registry")]
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledEntry {
    pub id: String,
    pub repo: String,
    pub rule_file: String,
    #[serde(default)]
    pub template_file: String,
    pub rule_version: u32,
    #[serde(default)]
    pub template_version: u32,
    pub rule_sha256: String,
    #[serde(default)]
    pub template_sha256: String,
    #[serde(default)]
    pub extra_templates: Vec<InstalledTemplateAsset>,
}

/// Pre-flight preview summary for an extra `[[files]]` target.
#[cfg(feature = "registry")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewFileTarget {
    pub output_path: String,
    pub target_config: Option<String>,
    pub write_mode: WriteMode,
    pub when: ThemeCondition,
}

#[cfg(feature = "registry")]
impl PreviewFileTarget {
    /// Formats the extra file path with non-default write mode and theme condition tags.
    #[must_use]
    pub fn display_summary(&self) -> String {
        crate::template::format_file_target_summary(&self.output_path, self.write_mode, self.when)
    }
}

/// Pre-flight preview summary for a `[[patches]]` target.
#[cfg(feature = "registry")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreviewPatchTarget {
    pub path: String,
    pub format: PatchFormat,
    pub create_if_missing: bool,
    pub when: ThemeCondition,
}

#[cfg(feature = "registry")]
impl PreviewPatchTarget {
    /// Formats the patch path with format, creation policy, and theme condition tags.
    #[must_use]
    pub fn display_summary(&self) -> String {
        crate::template::format_patch_target_summary(
            &self.path,
            self.format,
            self.create_if_missing,
            self.when,
        )
    }
}

/// Groups duplicate preview patch targets into concise summaries preserving first-seen order.
#[cfg(feature = "registry")]
#[must_use]
pub fn grouped_patch_summaries(patches: &[PreviewPatchTarget]) -> Vec<String> {
    #[derive(PartialEq, Eq)]
    struct PatchGroupKey<'a> {
        path: &'a str,
        format: crate::template::PatchFormat,
        create_if_missing: bool,
        when: crate::template::ThemeCondition,
    }

    let mut grouped: Vec<(PatchGroupKey<'_>, usize)> = Vec::new();
    for patch in patches {
        let key = PatchGroupKey {
            path: patch.path.as_str(),
            format: patch.format,
            create_if_missing: patch.create_if_missing,
            when: patch.when,
        };
        if let Some((_, count)) = grouped.iter_mut().find(|(k, _)| *k == key) {
            *count += 1;
        } else {
            grouped.push((key, 1));
        }
    }
    grouped
        .into_iter()
        .map(|(key, count)| {
            crate::template::format_grouped_patch_summary(
                key.path,
                key.format,
                key.create_if_missing,
                key.when,
                count,
            )
        })
        .collect()
}

/// Installation and update status of a program in the unified catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogStatus {
    Installed {
        repo: String,
        update_available: Option<(u32, u32)>,
        locally_modified: bool,
    },
    Available {
        repo: String,
        compatible: bool,
    },
    LocalCustom,
}

/// Unified view item merging installed, repository-available, and local custom rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CatalogEntry {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub description_ru: String,
    pub status: CatalogStatus,
    pub output_path: Option<String>,
    pub target_config: Option<String>,
    pub reload_cmd: Option<String>,
    pub min_termonet_version: Option<String>,
}

/// Pre-flight install preview shown to the user before downloading/writing files.
#[cfg(feature = "registry")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallPreview {
    pub id: String,
    pub repo: String,
    pub name: String,
    pub output_path: Option<String>,
    pub target_config: Option<String>,
    pub extra_files: Vec<PreviewFileTarget>,
    pub patches: Vec<PreviewPatchTarget>,
    pub reload_cmd: Option<String>,
    pub reload_trust: crate::template::HookTrustLevel,
    pub has_local_conflict: bool,
    pub rule_version: u32,
    pub template_version: u32,
}

/// Summary returned by `update_installed()`.
#[cfg(feature = "registry")]
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UpdateReport {
    pub updated: Vec<String>,
    pub skipped_modified: Vec<String>,
    pub skipped_hook_changed: Vec<String>,
    pub skipped_incompatible: Vec<String>,
    pub up_to_date: Vec<String>,
    pub errors: Vec<String>,
}

/// Validates that a program `id` matches `^[a-z0-9][a-z0-9_-]*$` without path separators.
#[cfg(feature = "registry")]
pub fn validate_program_id(id: &str) -> Result<()> {
    let re = &crate::i18n::current().err.registry;
    if id.is_empty() || id.len() > 64 {
        return Err(TermonetError::Registry(crate::i18n::render_tpl(
            re.invalid_program_id_len,
            &[("{id}", id)],
        )));
    }
    let mut chars = id.chars();
    let first_ok = chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    let rest_ok =
        chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_');
    if !first_ok || !rest_ok {
        return Err(TermonetError::Registry(crate::i18n::render_tpl(
            re.invalid_program_id_pattern,
            &[("{id}", id)],
        )));
    }
    Ok(())
}

/// Validates a single local filename (no `/`, `\`, control characters, `.` or `..` segments).
#[cfg(feature = "registry")]
pub fn sanitize_single_filename(name: &str) -> Result<&str> {
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains('/')
        || name.contains('\\')
        || name.chars().any(char::is_control)
    {
        return Err(TermonetError::Registry(crate::i18n::render_tpl(
            crate::i18n::current().err.registry.unsafe_local_filename,
            &[("{name}", name)],
        )));
    }
    Ok(name)
}

/// Validates a relative path inside a remote repository (rejects `..`, `\`, leading `/`, query/fragment/percent/control chars).
#[cfg(feature = "registry")]
pub fn sanitize_relative_repo_path(rel: &str) -> Result<&str> {
    let re = &crate::i18n::current().err.registry;
    if rel.is_empty()
        || rel.starts_with('/')
        || rel.contains('\\')
        || rel.contains('?')
        || rel.contains('#')
        || rel.contains('%')
        || rel.chars().any(char::is_control)
    {
        return Err(TermonetError::Registry(crate::i18n::render_tpl(
            re.unsafe_rel_path,
            &[("{rel}", rel)],
        )));
    }
    for segment in rel.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(TermonetError::Registry(crate::i18n::render_tpl(
                re.unsafe_rel_path_segment,
                &[("{rel}", rel)],
            )));
        }
    }
    Ok(rel)
}

#[cfg(feature = "registry")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ParsedSemver<'a> {
    major: u64,
    minor: u64,
    patch: u64,
    pre: Option<&'a str>,
}

#[cfg(feature = "registry")]
fn compare_prerelease(a: Option<&str>, b: Option<&str>) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    match (a, b) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(pa), Some(pb)) => {
            let mut ia = pa.split('.');
            let mut ib = pb.split('.');
            loop {
                match (ia.next(), ib.next()) {
                    (None, None) => return Ordering::Equal,
                    (None, Some(_)) => return Ordering::Less,
                    (Some(_), None) => return Ordering::Greater,
                    (Some(sa), Some(sb)) => {
                        let ord = match (sa.parse::<u64>(), sb.parse::<u64>()) {
                            (Ok(na), Ok(nb)) => na.cmp(&nb),
                            (Ok(_), Err(_)) => Ordering::Less,
                            (Err(_), Ok(_)) => Ordering::Greater,
                            (Err(_), Err(_)) => sa.cmp(sb),
                        };
                        if ord != Ordering::Equal {
                            return ord;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(feature = "registry")]
impl Ord for ParsedSemver<'_> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| compare_prerelease(self.pre, other.pre))
    }
}

#[cfg(feature = "registry")]
impl PartialOrd for ParsedSemver<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(feature = "registry")]
pub(super) fn parse_semver(ver: &str) -> Result<ParsedSemver<'_>> {
    let re = &crate::i18n::current().err.registry;
    let invalid_semver = || {
        TermonetError::Registry(crate::i18n::render_tpl(
            re.invalid_semver,
            &[("{ver}", ver)],
        ))
    };

    let trimmed = ver.trim();
    let without_v = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);

    let without_build = match without_v.split_once('+') {
        Some((before, build)) => {
            if build.is_empty() {
                return Err(TermonetError::Registry(crate::i18n::render_tpl(
                    re.invalid_semver_build,
                    &[("{ver}", ver)],
                )));
            }
            before
        }
        None => without_v,
    };

    let (core, pre) = match without_build.split_once('-') {
        Some((c, p)) => {
            if p.is_empty() || p.split('.').any(str::is_empty) {
                return Err(TermonetError::Registry(crate::i18n::render_tpl(
                    re.invalid_semver_prerelease,
                    &[("{ver}", ver)],
                )));
            }
            (c, Some(p))
        }
        None => (without_build, None),
    };

    let mut parts = core.split('.');
    let major = parts
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or_else(invalid_semver)?;
    let minor = parts
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or_else(invalid_semver)?;
    let patch = parts
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or_else(invalid_semver)?;
    if parts.next().is_some() {
        return Err(TermonetError::Registry(crate::i18n::render_tpl(
            re.invalid_semver_parts,
            &[("{ver}", ver)],
        )));
    }
    Ok(ParsedSemver {
        major,
        minor,
        patch,
        pre,
    })
}

/// Validates that `digest` is a 64-character ASCII hexadecimal SHA-256 string.
#[cfg(feature = "registry")]
#[must_use]
pub fn is_valid_sha256_hex(digest: &str) -> bool {
    digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Checks whether a pre-parsed `current` semver satisfies `>= min_required`.
#[cfg(feature = "registry")]
pub(super) fn is_version_compatible_parsed(
    min_required: &str,
    current: &ParsedSemver<'_>,
) -> Result<bool> {
    let req = parse_semver(min_required)?;
    Ok(*current >= req)
}

/// Checks whether `current` semver (`major.minor.patch`) satisfies `>= min_required`.
#[cfg(feature = "registry")]
pub fn is_version_compatible(min_required: &str, current: &str) -> Result<bool> {
    let cur = parse_semver(current)?;
    is_version_compatible_parsed(min_required, &cur)
}

/// Computes lowercase hex SHA-256 digest of a byte slice.
#[cfg(feature = "registry")]
#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(bytes);
    let mut buf = [0u8; 64];
    for (i, &byte) in digest.iter().enumerate() {
        buf[i * 2] = HEX_DIGITS[(byte >> 4) as usize];
        buf[i * 2 + 1] = HEX_DIGITS[(byte & 0x0f) as usize];
    }
    std::str::from_utf8(&buf).unwrap_or_default().to_string()
}

#[cfg(all(test, feature = "registry"))]
#[path = "types_test.rs"]
mod tests;
