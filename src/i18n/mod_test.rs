use crate::core::HolidayId;
use crate::i18n::get_translations;

#[test]
fn test_ru_translations_contain_no_untranslated_scroll_or_hook_strings() {
    let ru = get_translations(crate::config::Language::Ru);
    assert_ne!(ru.scroll_hint, "Scroll");
    assert!(!ru.scroll_hint.is_empty());
    assert!(!ru.registry_no_programs_updated.contains("No programs"));
    assert!(!ru.registry_loading.is_empty());
    assert!(!ru.hook_desc_kitty.contains("Live terminal"));
    assert!(!ru.hook_desc_generic.contains("Reload service"));
    assert!(!ru.registry_hook_yellow_warning.is_empty());
}

#[test]
fn test_holiday_translations_are_populated_and_single_width() {
    let en = get_translations(crate::config::Language::En);
    let ru = get_translations(crate::config::Language::Ru);

    for t in [en, ru] {
        for &id in HolidayId::ALL {
            assert!(!t.holiday_name(id).is_empty());
        }
        assert!(!t.settings_row_holiday.is_empty());
        assert!(!t.settings_val_auto.is_empty());
        assert!(!t.modal_source_sec_seasonal.is_empty());
        assert!(!t.preset_badge_holiday.is_empty());
        assert!(t.preset_badge_holiday.is_ascii());
    }

    assert_ne!(
        en.holiday_name(HolidayId::NewYear),
        ru.holiday_name(HolidayId::NewYear)
    );
    assert_ne!(en.settings_row_holiday, ru.settings_row_holiday);
    assert_ne!(en.settings_val_auto, ru.settings_val_auto);
    assert_ne!(en.modal_source_sec_seasonal, ru.modal_source_sec_seasonal);
}

#[test]
fn test_mpvpaper_and_video_wallpaper_translations_fit_modals() {
    let en = get_translations(crate::config::Language::En);
    let ru = get_translations(crate::config::Language::Ru);

    for t in [en, ru] {
        assert!(!t.wizard_backend_mpvpaper.is_empty());
        assert!(t.wizard_backend_mpvpaper.contains("mpvpaper"));
        assert!(t.wallpaper_input_prompt.contains("MP4"));
        assert!(t.wallpaper_input_prompt.chars().count() <= 80);
        assert!(t.wizard_backend_mpvpaper.chars().count() <= 72);
    }
    assert_ne!(en.wizard_backend_mpvpaper, ru.wizard_backend_mpvpaper);
    assert_ne!(en.wallpaper_input_prompt, ru.wallpaper_input_prompt);
}

#[test]
fn test_contrast_input_translations_fit_modal() {
    let en = get_translations(crate::config::Language::En);
    let ru = get_translations(crate::config::Language::Ru);

    for t in [en, ru] {
        for field in [
            t.contrast_input_title,
            t.contrast_input_presets,
            t.contrast_input_preview_text,
            t.contrast_input_preview_accent,
            t.contrast_input_hint,
            t.contrast_input_error,
        ] {
            assert!(!field.is_empty());
            assert!(
                field.chars().count() <= 56,
                "Contrast modal string too wide ({} chars): {field:?}",
                field.chars().count()
            );
        }
    }

    assert_ne!(en.contrast_input_title, ru.contrast_input_title);
    assert_ne!(en.contrast_input_presets, ru.contrast_input_presets);
    assert_ne!(
        en.contrast_input_preview_text,
        ru.contrast_input_preview_text
    );
    assert_ne!(
        en.contrast_input_preview_accent,
        ru.contrast_input_preview_accent
    );
    assert_ne!(en.contrast_input_hint, ru.contrast_input_hint);
    assert_ne!(en.contrast_input_error, ru.contrast_input_error);
}

#[test]
fn test_tui_style_translations_are_populated() {
    let en = get_translations(crate::config::Language::En);
    let ru = get_translations(crate::config::Language::Ru);

    for t in [en, ru] {
        for field in [
            t.settings_row_tui_style,
            t.val_style_expressive,
            t.val_style_classic,
            t.wizard_style_sec,
            t.wizard_style_expressive,
            t.wizard_style_classic,
            t.wizard_summary_style,
        ] {
            assert!(!field.is_empty());
        }
    }
    assert_ne!(en.settings_row_tui_style, ru.settings_row_tui_style);
    assert_ne!(en.val_style_classic, ru.val_style_classic);
    assert_ne!(en.wizard_style_classic, ru.wizard_style_classic);
}

#[test]
fn test_error_prefix_translations_are_populated_and_distinct() {
    let en = get_translations(crate::config::Language::En);
    let ru = get_translations(crate::config::Language::Ru);

    let pairs = [
        (en.err_prefix_io, ru.err_prefix_io),
        (en.err_prefix_image, ru.err_prefix_image),
        (en.err_prefix_video, ru.err_prefix_video),
        (en.err_prefix_toml_de, ru.err_prefix_toml_de),
        (en.err_prefix_toml_ser, ru.err_prefix_toml_ser),
        (en.err_prefix_template, ru.err_prefix_template),
        (en.err_prefix_wallpaper, ru.err_prefix_wallpaper),
        (en.err_prefix_config, ru.err_prefix_config),
        (en.err_prefix_registry, ru.err_prefix_registry),
    ];

    for (en_prefix, ru_prefix) in pairs {
        assert!(!en_prefix.is_empty());
        assert!(!ru_prefix.is_empty());
        assert_ne!(en_prefix, ru_prefix);
    }
}
