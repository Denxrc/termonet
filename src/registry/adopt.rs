//! Seamless v1.5 -> v1.6+ adoption of unmodified built-in rules and templates.

use std::fs;

use crate::error::Result;

use super::{
    InstalledEntry, InstalledManifest, OFFICIAL_REPO_NAME, RegistryService, RegistryTransport,
    sha256_hex,
};

/// Known unmodified SHA-256 checksums for v1.5.2 built-in assets (used for seamless v1.5 -> v1.6 adoption).
const LEGACY_V1_5_ASSETS: &[(&str, u32, &str, u32, &str)] = &[
    (
        "hyprland",
        2,
        "862aece3cef5f270ebf88f8bc2ea7fdf956ef0c9f26734787ca024f1f76e27c7",
        4,
        "a9c3eb610a041e450f5b2145d3f401ee77a6ea5ebba3edb59587d3d61efdf8f6",
    ),
    (
        "kitty",
        2,
        "01011b49f2f6c29db35a8fa80424b05ca532885d254b6c267bd1e501680d63db",
        4,
        "c618bad0d03722dd58653d23f2f52f0a90f60d2d20bf056023e282338e26ad4a",
    ),
    (
        "rofi",
        2,
        "9a1c2fc8a19e81d32374e3bdd29e5eaecbb28eacff856e17f0f1ec8a43b1441f",
        4,
        "c68e586b3fb129c5dea9d5b0beb23f5a940c661b8e45392ce966d5e684b91238",
    ),
    (
        "waybar",
        2,
        "8c3a648def7246e818905d0d98156b8aa18df5e2e9db818e2a9e50ca7630952e",
        4,
        "8f8f48566e9d6f60341c9490e5a7842fc0c2f53565ac9eeea0a50479be89abcb",
    ),
];

impl<T: RegistryTransport> RegistryService<T> {
    /// Adopts unmodified v1.5.2 default rules/templates into `installed.toml` once on upgrade.
    pub fn adopt_legacy_v1_5_assets(&self) -> Result<Vec<String>> {
        if self.paths.installed_file.exists() {
            return Ok(Vec::new());
        }

        let mut adopted = Vec::new();
        let mut entries = Vec::new();

        for &(id, rule_ver, rule_sha, tmpl_ver, tmpl_sha) in LEGACY_V1_5_ASSETS {
            let rule_file = format!("{id}.toml");
            let tmpl_file = format!("{id}.tmpl");
            let rule_path = self.paths.rules_dir.join(&rule_file);
            let tmpl_path = self.paths.templates_dir.join(&tmpl_file);

            if !rule_path.is_file() || !tmpl_path.is_file() {
                continue;
            }

            let Ok(rule_bytes) = fs::read(&rule_path) else {
                continue;
            };
            let Ok(tmpl_bytes) = fs::read(&tmpl_path) else {
                continue;
            };

            if sha256_hex(&rule_bytes) == rule_sha && sha256_hex(&tmpl_bytes) == tmpl_sha {
                adopted.push(id.to_string());
                entries.push(InstalledEntry {
                    id: id.to_string(),
                    repo: OFFICIAL_REPO_NAME.to_string(),
                    rule_file,
                    template_file: tmpl_file,
                    rule_version: rule_ver,
                    template_version: tmpl_ver,
                    rule_sha256: rule_sha.to_string(),
                    template_sha256: tmpl_sha.to_string(),
                    upstream_rule_sha256: None,
                    extra_templates: Vec::new(),
                });
            }
        }

        if !entries.is_empty() {
            self.save_installed_manifest(&InstalledManifest {
                schema_version: 1,
                installed: entries,
            })?;
        }

        Ok(adopted)
    }
}
