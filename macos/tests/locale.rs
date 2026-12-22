use euphoria_macos::locale::UiLanguage;
use euphoria_macos::locale::language_from_tags;

fn tags(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_string()).collect()
}

#[test]
fn preferred_language_selection_matches_system_preference_order() {
    assert_eq!(
        language_from_tags(&tags(&["zh-Hans-CN"])),
        UiLanguage::SimplifiedChinese
    );
    assert_eq!(language_from_tags(&tags(&["zh-CN"])), UiLanguage::SimplifiedChinese);
    assert_eq!(language_from_tags(&tags(&["zh"])), UiLanguage::SimplifiedChinese);
    assert_eq!(
        language_from_tags(&tags(&["zh-Hant-TW"])),
        UiLanguage::TraditionalChinese
    );
    assert_eq!(language_from_tags(&tags(&["zh-HK"])), UiLanguage::TraditionalChinese);
    assert_eq!(language_from_tags(&tags(&["zh-TW"])), UiLanguage::TraditionalChinese);
    assert_eq!(language_from_tags(&tags(&["ja-JP"])), UiLanguage::Japanese);
    assert_eq!(language_from_tags(&tags(&["ja"])), UiLanguage::Japanese);
    assert_eq!(language_from_tags(&tags(&["en-US"])), UiLanguage::English);
    assert_eq!(language_from_tags(&tags(&["en-GB"])), UiLanguage::English);
    assert_eq!(language_from_tags(&tags(&["fr-FR"])), UiLanguage::English);
    assert_eq!(language_from_tags(&tags(&["fr-FR", "ja-JP"])), UiLanguage::Japanese);
    assert_eq!(
        language_from_tags(&tags(&["de-DE", "zh-Hans-CN"])),
        UiLanguage::SimplifiedChinese
    );
    assert_eq!(language_from_tags(&tags(&[])), UiLanguage::English);
}

#[test]
fn localized_prompt_texts_are_non_empty_for_every_language() {
    for lang in [
        UiLanguage::SimplifiedChinese,
        UiLanguage::TraditionalChinese,
        UiLanguage::Japanese,
        UiLanguage::English,
    ] {
        let t = lang.startup_prompts();
        for text in [
            t.title,
            t.message,
            t.confirm,
            t.cancel,
            t.cancelled_error,
            t.picker_title,
            t.picker_prompt,
            t.picker_message,
            t.invalid_title,
            t.invalid_message_prefix,
            t.invalid_message_suffix,
        ] {
            assert!(!text.trim().is_empty());
        }
    }
}
