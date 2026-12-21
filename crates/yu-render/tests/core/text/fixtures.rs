use yu_font::FontSource;
use yu_render::core::text::TextComposer;
use yu_test_support::repo_bytes;

pub(crate) fn misans_source() -> FontSource {
    FontSource::from_bytes(
        repo_bytes!("/localization/fonts/MiSans.ttf").to_vec(),
        yu_font::FaceOrigin::Embedded,
    )
    .expect("bundled MiSans font")
}

pub(crate) fn misans_composer() -> TextComposer {
    let source = misans_source();
    let host = source.catalog()[0].name.clone();
    let mut text = TextComposer::with_source(source);
    text.set_default_font(Some(host));
    text
}
