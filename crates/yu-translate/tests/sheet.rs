#![allow(clippy::unwrap_used)]

use yu_font::vertical_form;
use yu_translate::sheet::BASE_CHARSET;
use yu_translate::sheet::collect_corpus;
use yu_translate::sheet::cp932_repertoire;

#[test]
fn corpus_adds_the_vertical_form_of_every_mark_it_can_render_upright() {
    let dir = tempfile::tempdir().unwrap();
    yu_test_support::synthetic::write_engine_fixture(dir.path()).unwrap();
    let corpus = collect_corpus(dir.path(), None, None).unwrap();
    let repertoire = cp932_repertoire();
    let mapped: Vec<char> = BASE_CHARSET.chars().filter(|ch| vertical_form(*ch).is_some()).collect();
    assert!(mapped.contains(&'「') && mapped.contains(&'“') && mapped.contains(&'…') && mapped.contains(&'：'));
    for ch in mapped {
        let form = vertical_form(ch).unwrap();
        assert!(
            !repertoire.contains(&form),
            "U+{:04X} is not a cp932 code point",
            u32::from(form)
        );
        assert!(
            corpus.chars.contains(&form),
            "vertical form of {ch} (U+{:04X}) missing",
            u32::from(form)
        );
    }
}
