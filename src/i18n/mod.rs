//! Internationalization and multi-language support.

pub mod locales;
#[cfg(test)]
#[path = "mod_test.rs"]
mod tests;

use crate::config::{AppConfig, AppPaths, Language};
pub use locales::{EN_TRANSLATIONS, RU_TRANSLATIONS, Translations};

/// Returns localized string resources for the selected language.
#[must_use]
pub fn get_translations(lang: Language) -> &'static Translations {
    match lang {
        Language::Ru => &RU_TRANSLATIONS,
        Language::En => &EN_TRANSLATIONS,
    }
}

#[must_use]
pub fn resolve_language() -> Language {
    if let Ok(path) = AppPaths::config_file()
        && let Ok(content) = std::fs::read_to_string(path)
        && let Ok(cfg) = ::toml::from_str::<AppConfig>(&content)
    {
        return cfg.language;
    }

    for key in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(key) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return if trimmed.to_ascii_lowercase().starts_with("ru") {
                    Language::Ru
                } else {
                    Language::En
                };
            }
        }
    }

    Language::En
}

/// Replaces `{key}` placeholders in a localized template string.
#[must_use]
pub fn render_tpl(template: &str, vars: &[(&str, &str)]) -> String {
    let mut out = template.to_string();
    for (key, val) in vars {
        out = out.replace(key, val);
    }
    out
}
