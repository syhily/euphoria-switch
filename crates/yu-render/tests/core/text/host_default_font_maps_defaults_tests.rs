use yu_font::FontSource;
use yu_render::core::text::*;
use yu_test_support::repo_bytes;

fn misans_source() -> FontSource {
    FontSource::from_bytes(
        repo_bytes!("/switch/fonts/MiSans.ttf").to_vec(),
        yu_font::FaceOrigin::Embedded,
    )
    .expect("bundled MiSans font")
}

pub(super) fn misans_composer() -> TextComposer {
    let source = misans_source();
    let host = source.catalog()[0].name.clone();
    let mut text = TextComposer::with_source(source);
    text.set_default_font(Some(host));
    text
}

fn cp932(text: &str) -> Vec<u8> {
    yu_format::Codec::Cp932
        .encode(text, b"test font name")
        .expect("test font name encodes")
}

#[test]
fn host_default_font_maps_defaults_and_invalidates_cache() {
    let mut text = TextComposer::with_source(misans_source());
    let (host, host_face) = {
        let source = text.renderer.as_ref().expect("source").source();
        let host = source.catalog()[0].name.clone();
        let face = source
            .find_family_prefer(&host, yu_font::FaceOrigin::Embedded)
            .expect("catalog face resolves");
        (host, face)
    };

    let engine_key = FaceKey::Name(cp932("ＭＳ ゴシック"));
    assert!(text.resolve_face(&engine_key).is_none());
    assert!(text.faces.contains_key(&engine_key));
    text.set_default_font(Some(host.clone()));
    assert_eq!(text.default_font(), Some(host.as_str()));
    assert!(!text.faces.contains_key(&engine_key));
    let after = text.resolve_face(&engine_key).expect("mapped default").0;
    assert_eq!(
        after, host_face,
        "the default font name must map to the host default font"
    );

    assert_eq!(
        text.resolve_face(&FaceKey::Name(Vec::new())).expect("empty name").0,
        host_face
    );
    assert_eq!(
        text.resolve_face(&FaceKey::Name(cp932(&host)))
            .expect("explicit family")
            .0,
        host_face
    );
    assert_eq!(
        text.resolve_face(&FaceKey::No(0)).expect("host-default NO").0,
        host_face
    );

    let host_bytes = cp932(&host);
    let catalog = text.catalog_cp932();
    assert_eq!(catalog.first(), Some(&host_bytes));
    assert_eq!(
        catalog.iter().filter(|name| **name == host_bytes).count(),
        1,
        "the host default name may appear only once"
    );
    assert_eq!(text.catalog_cp932(), catalog, "the listing must be cached and stable");
    let names = text.catalog_cp932();
    let faces = text.catalog_faces.clone().expect("catalog faces");
    assert_eq!(names.len(), faces.len());
    assert_eq!(faces[0], host_face);
    for (index, face) in faces.iter().enumerate() {
        assert_eq!(
            text.resolve_face(&FaceKey::No(index as i64)).expect("catalog NO").0,
            *face,
            "listing entry {index} misaligns with FONT[NO]"
        );
    }
}

#[test]
fn bundled_fonts_prefers_misans_and_lists_backups() {
    let source = yu_font::FontSource::load_with_extra_bytes(&[
        repo_bytes!("/switch/fonts/MiSans.ttf").to_vec(),
        repo_bytes!("/switch/fonts/OPPOSans.ttf").to_vec(),
        repo_bytes!("/switch/fonts/OPPOSerif.ttf").to_vec(),
    ])
    .unwrap();
    let mut text = TextComposer::with_source(source);
    text.set_default_font(Some("MiSans VF".to_string()));
    let catalog = text.catalog_cp932();
    assert_eq!(catalog.first(), Some(&cp932("MiSans VF")));
    assert!(
        catalog.iter().any(|entry| entry == &cp932("OPPO Sans 4.0")),
        "OPPOSans backup is missing from the font list"
    );
    assert!(
        catalog.iter().any(|entry| entry == &cp932("OPPO Serif SC")),
        "OPPOSerif backup is missing from the font list"
    );
    let sans = text
        .resolve_face(&FaceKey::Name(cp932("MiSans VF")))
        .expect("MiSans face")
        .0;
    let serif = text
        .resolve_face(&FaceKey::Name(cp932("OPPO Serif SC")))
        .expect("OPPO Serif face")
        .0;
    assert_ne!(sans, serif, "MiSans and OPPOSerif must not collapse to one face");
}

#[test]
fn uninstalled_host_default_is_not_advertised() {
    let mut text = misans_composer();
    let name = "Definitely-Not-Installed-Font-12345";
    text.set_default_font(Some(name.to_string()));
    assert_eq!(text.default_font(), Some(name));
    assert!(text.host_default_cp932().is_none());
    assert!(
        !text.catalog_cp932().iter().any(|entry| entry == &cp932(name)),
        "an uninstalled host default name must not appear in the listing"
    );
}
