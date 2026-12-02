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
