//! Internationalization and multi-language support.

pub mod locales;
#[cfg(test)]
#[path = "mod_test.rs"]
mod tests;

use std::sync::atomic::{AtomicU8, Ordering};

use crate::config::{AppConfig, AppPaths, Language};
#[cfg(any(feature = "registry", feature = "tui"))]
pub use locales::RegistryErrorStrings;
#[cfg(feature = "wallpaper")]
pub use locales::WallpaperErrorStrings;
pub use locales::{
    CliErrorStrings, CliStrings, CoreErrorStrings, EN_TRANSLATIONS, ErrorStrings,
    FilterErrorStrings, RU_TRANSLATIONS, TemplateErrorStrings, Translations,
};
#[cfg(feature = "tui")]
pub use locales::{TuiStrings, WizardStrings};

const LANG_EN: u8 = 0;
const LANG_RU: u8 = 1;

static ACTIVE_LANGUAGE: AtomicU8 = AtomicU8::new(LANG_EN);

#[cfg(test)]
thread_local! {
    static TEST_LANG_OVERRIDE: std::cell::Cell<Option<Language>> =
        const { std::cell::Cell::new(None) };
}

const fn encode_language(lang: Language) -> u8 {
    match lang {
        Language::En => LANG_EN,
        Language::Ru => LANG_RU,
    }
}

const fn decode_language(code: u8) -> Language {
    match code {
        LANG_RU => Language::Ru,
        _ => Language::En,
    }
}

/// Returns the active process language (honoring thread-local test overrides in unit tests).
#[must_use]
pub fn active_language() -> Language {
    #[cfg(test)]
    if let Some(lang) = TEST_LANG_OVERRIDE.with(std::cell::Cell::get) {
        return lang;
    }
    decode_language(ACTIVE_LANGUAGE.load(Ordering::Relaxed))
}

/// Sets the active process language used by [`current`].
pub fn set_active_language(lang: Language) {
    ACTIVE_LANGUAGE.store(encode_language(lang), Ordering::Relaxed);
}

/// Returns localized string resources for the active process language.
#[must_use]
pub fn current() -> &'static Translations {
    get_translations(active_language())
}

/// Temporarily overrides [`active_language`] on the current thread for deterministic parallel tests.
///
/// Note: the thread-local override does not propagate to worker threads spawned inside the closure.
#[cfg(test)]
pub fn with_language<T>(lang: Language, f: impl FnOnce() -> T) -> T {
    struct RestoreGuard(Option<Language>);

    impl Drop for RestoreGuard {
        fn drop(&mut self) {
            TEST_LANG_OVERRIDE.with(|cell| cell.set(self.0));
        }
    }

    let previous = TEST_LANG_OVERRIDE.with(|cell| cell.replace(Some(lang)));
    let _guard = RestoreGuard(previous);
    f()
}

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

/// Replaces `{key}` placeholders in a localized template string in a single pass.
///
/// Single-pass scanning prevents double-substitution when a value literally contains another placeholder.
#[must_use]
pub fn render_tpl(template: &str, vars: &[(&str, &str)]) -> String {
    if vars.is_empty() {
        return template.to_string();
    }
    let extra: usize = vars.iter().map(|(_, v)| v.len()).sum();
    let mut out = String::with_capacity(template.len().saturating_add(extra));
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        if let Some(prefix) = rest.get(..open) {
            out.push_str(prefix);
        }
        let after_open = rest.get(open..).unwrap_or("");
        let matched = vars.iter().find_map(|&(key, val)| {
            if !key.is_empty() && key.starts_with('{') {
                after_open.strip_prefix(key).map(|tail| (val, tail))
            } else {
                None
            }
        });
        if let Some((val, tail)) = matched {
            out.push_str(val);
            rest = tail;
        } else {
            out.push('{');
            rest = after_open.strip_prefix('{').unwrap_or("");
        }
    }
    out.push_str(rest);
    out
}
