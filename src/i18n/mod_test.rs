use std::collections::BTreeSet;

use crate::config::Language;
use crate::i18n::{active_language, get_translations, with_language};

fn extract_placeholders(template: &str) -> BTreeSet<&str> {
    let mut placeholders = BTreeSet::new();
    let bytes = template.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'{' {
            let start = i + 1;
            let mut end = start;
            while end < bytes.len() && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_') {
                end += 1;
            }
            if end > start && end < bytes.len() && bytes[end] == b'}' {
                placeholders.insert(&template[start..end]);
                i = end + 1;
                continue;
            }
        }
        i += 1;
    }
    placeholders
}

fn assert_catalog_parity(
    domain: &str,
    en_entries: Vec<(&'static str, &'static str)>,
    ru_entries: Vec<(&'static str, &'static str)>,
) {
    assert_eq!(
        en_entries.len(),
        ru_entries.len(),
        "Entry count mismatch in catalog '{domain}'"
    );
    for ((en_key, en_val), (ru_key, ru_val)) in en_entries.into_iter().zip(ru_entries) {
        assert_eq!(en_key, ru_key, "Key order mismatch in catalog '{domain}'");
        assert!(!en_val.is_empty(), "Empty EN value for {domain}.{en_key}");
        assert!(!ru_val.is_empty(), "Empty RU value for {domain}.{ru_key}");
        let en_ph = extract_placeholders(en_val);
        let ru_ph = extract_placeholders(ru_val);
        assert_eq!(
            en_ph, ru_ph,
            "Placeholder mismatch for {domain}.{en_key}: EN={en_ph:?} ({en_val:?}) vs RU={ru_ph:?} ({ru_val:?})"
        );
    }
}

#[test]
fn test_all_catalogs_non_empty_and_placeholder_parity() {
    let en = get_translations(Language::En);
    let ru = get_translations(Language::Ru);

    #[cfg(feature = "tui")]
    {
        assert_catalog_parity("tui", en.tui.entries(), ru.tui.entries());
        assert_catalog_parity("wizard", en.wizard.entries(), ru.wizard.entries());
    }
    assert_catalog_parity("cli", en.cli.entries(), ru.cli.entries());
    assert_catalog_parity("err", en.err.entries(), ru.err.entries());
}

#[test]
fn test_with_language_is_thread_scoped_and_restores_on_panic() {
    let original = active_language();
    let seen = with_language(Language::Ru, || {
        assert_eq!(active_language(), Language::Ru);
        with_language(Language::En, || {
            assert_eq!(active_language(), Language::En);
            active_language()
        })
    });
    assert_eq!(seen, Language::En);
    assert_eq!(active_language(), original);

    let panicked = std::panic::catch_unwind(|| {
        with_language(Language::Ru, || {
            assert_eq!(active_language(), Language::Ru);
            panic!("intentional unwind check");
        });
    });
    assert!(panicked.is_err());
    assert_eq!(active_language(), original);
}

#[cfg(feature = "tui")]
#[test]
fn test_ru_translations_contain_no_untranslated_scroll_or_hook_strings() {
    let ru = get_translations(Language::Ru);
    assert_ne!(ru.tui.scroll_hint, "Scroll");
    assert!(!ru.tui.scroll_hint.is_empty());
    assert!(!ru.tui.registry_no_programs_updated.contains("No programs"));
    assert!(!ru.tui.registry_loading.is_empty());
    assert!(!ru.tui.hook_desc_kitty.contains("Live terminal"));
    assert!(!ru.tui.hook_desc_generic.contains("Reload service"));
    assert!(!ru.tui.registry_hook_yellow_warning.is_empty());
}

#[cfg(feature = "tui")]
#[test]
fn test_holiday_translations_are_populated_and_single_width() {
    let en = get_translations(Language::En);
    let ru = get_translations(Language::Ru);

    for t in [en, ru] {
        for &id in crate::core::HolidayId::ALL {
            assert!(!t.holiday_name(id).is_empty());
        }
        assert!(!t.tui.settings_row_holiday.is_empty());
        assert!(!t.tui.settings_val_auto.is_empty());
        assert!(!t.tui.modal_source_sec_seasonal.is_empty());
        assert!(!t.tui.preset_badge_holiday.is_empty());
        assert!(t.tui.preset_badge_holiday.is_ascii());
    }

    assert_ne!(
        en.holiday_name(crate::core::HolidayId::NewYear),
        ru.holiday_name(crate::core::HolidayId::NewYear)
    );
    assert_ne!(en.tui.settings_row_holiday, ru.tui.settings_row_holiday);
    assert_ne!(en.tui.settings_val_auto, ru.tui.settings_val_auto);
    assert_ne!(
        en.tui.modal_source_sec_seasonal,
        ru.tui.modal_source_sec_seasonal
    );
}

#[cfg(feature = "tui")]
#[test]
fn test_mpvpaper_and_video_wallpaper_translations_fit_modals() {
    let en = get_translations(Language::En);
    let ru = get_translations(Language::Ru);

    for t in [en, ru] {
        assert!(!t.wizard.backend_mpvpaper.is_empty());
        assert!(t.wizard.backend_mpvpaper.contains("mpvpaper"));
        assert!(t.tui.wallpaper_input_prompt.contains("MP4"));
        assert!(t.tui.wallpaper_input_prompt.chars().count() <= 80);
        assert!(t.wizard.backend_mpvpaper.chars().count() <= 72);
    }
    assert_ne!(en.wizard.backend_mpvpaper, ru.wizard.backend_mpvpaper);
    assert_ne!(en.tui.wallpaper_input_prompt, ru.tui.wallpaper_input_prompt);
}

#[cfg(feature = "tui")]
#[test]
fn test_contrast_input_translations_fit_modal() {
    let en = get_translations(Language::En);
    let ru = get_translations(Language::Ru);

    for t in [en, ru] {
        for field in [
            t.tui.contrast_input_title,
            t.tui.contrast_input_presets,
            t.tui.contrast_input_preview_text,
            t.tui.contrast_input_preview_accent,
            t.tui.contrast_input_hint,
            t.tui.contrast_input_error,
        ] {
            assert!(!field.is_empty());
            assert!(
                field.chars().count() <= 56,
                "Contrast modal string too wide ({} chars): {field:?}",
                field.chars().count()
            );
        }
    }

    assert_ne!(en.tui.contrast_input_title, ru.tui.contrast_input_title);
    assert_ne!(en.tui.contrast_input_presets, ru.tui.contrast_input_presets);
    assert_ne!(
        en.tui.contrast_input_preview_text,
        ru.tui.contrast_input_preview_text
    );
    assert_ne!(
        en.tui.contrast_input_preview_accent,
        ru.tui.contrast_input_preview_accent
    );
    assert_ne!(en.tui.contrast_input_hint, ru.tui.contrast_input_hint);
    assert_ne!(en.tui.contrast_input_error, ru.tui.contrast_input_error);
}

#[cfg(feature = "tui")]
#[test]
fn test_tui_style_translations_are_populated() {
    let en = get_translations(Language::En);
    let ru = get_translations(Language::Ru);

    for t in [en, ru] {
        for field in [
            t.tui.settings_row_tui_style,
            t.tui.val_style_expressive,
            t.tui.val_style_classic,
            t.wizard.style_sec,
            t.wizard.style_expressive,
            t.wizard.style_classic,
            t.wizard.summary_style,
        ] {
            assert!(!field.is_empty());
        }
    }
    assert_ne!(en.tui.settings_row_tui_style, ru.tui.settings_row_tui_style);
    assert_ne!(en.tui.val_style_classic, ru.tui.val_style_classic);
    assert_ne!(en.wizard.style_classic, ru.wizard.style_classic);
}

#[test]
fn test_error_prefix_translations_are_populated_and_distinct() {
    let en = get_translations(Language::En);
    let ru = get_translations(Language::Ru);

    let pairs = [
        (en.err.prefix_io, ru.err.prefix_io),
        (en.err.prefix_image, ru.err.prefix_image),
        (en.err.prefix_video, ru.err.prefix_video),
        (en.err.prefix_toml_de, ru.err.prefix_toml_de),
        (en.err.prefix_toml_ser, ru.err.prefix_toml_ser),
        (en.err.prefix_template, ru.err.prefix_template),
        (en.err.prefix_wallpaper, ru.err.prefix_wallpaper),
        (en.err.prefix_config, ru.err.prefix_config),
        (en.err.prefix_registry, ru.err.prefix_registry),
    ];

    for (en_prefix, ru_prefix) in pairs {
        assert!(!en_prefix.is_empty());
        assert!(!ru_prefix.is_empty());
        assert_ne!(en_prefix, ru_prefix);
    }
}

#[test]
fn test_render_tpl_single_pass_and_edge_cases() {
    use crate::i18n::render_tpl;

    assert_eq!(render_tpl("plain text {x}", &[]), "plain text {x}");
    assert_eq!(
        render_tpl("a={a}, b={b}, a2={a}", &[("{a}", "1"), ("{b}", "2")]),
        "a=1, b=2, a2=1"
    );
    // Double-substitution must NOT happen when an earlier value contains a later key.
    assert_eq!(
        render_tpl(
            "path={path}, err={err}",
            &[("{path}", "/tmp/{err}"), ("{err}", "boom")],
        ),
        "path=/tmp/{err}, err=boom"
    );
    // Literal, unmatched, unknown, and double braces stay intact.
    assert_eq!(
        render_tpl("{{k}} {unknown} { open } }end", &[("{k}", "V")]),
        "{V} {unknown} { open } }end"
    );
    // Cyrillic UTF-8 template and value.
    assert_eq!(
        render_tpl(
            "Ошибка в {path}: {msg}",
            &[("{path}", "конфиг.toml"), ("{msg}", "сбой")]
        ),
        "Ошибка в конфиг.toml: сбой"
    );
    // Empty key must not cause infinite loop.
    assert_eq!(render_tpl("x={a}", &[("", "bad"), ("{a}", "ok")]), "x=ok");
}
