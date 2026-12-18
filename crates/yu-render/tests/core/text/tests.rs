use std::collections::BTreeMap;
use std::rc::Rc;
use yu_font::FontSource;
use yu_format::Codec;
use yu_gfx::{LayerId, TextDraw, TextLayoutFrame};
use yu_test_support::repo_bytes;

use yu_render::core::text::*;
use yu_render::core::texture::Texture;

#[test]
fn display_transform_maps_carrier_chars_and_rules() {
    let mut text = TextComposer::new();
    let map = yu_format::text::CharMap::from_pairs("abc", "甲乙丙").unwrap();
    text.set_transform(Some(std::sync::Arc::new(yu_format::text::TextTransform {
        rules: vec![
            yu_format::text::TextRule::ReplaceChars(map),
            yu_format::text::TextRule::ReplaceFull(vec![(
                "甲乙丙".to_string(),
                "映射成功".to_string(),
            )]),
        ],
    })));
    let bytes = yu_format::Codec::Cp932.encode("abc", b"t").unwrap();
    let (chars, invalid) = text.decode_display(yu_format::Codec::Cp932, &bytes);
    assert_eq!(invalid, 0);
    assert_eq!(chars.iter().collect::<String>(), "映射成功");
}

#[test]
fn base_cache_hits_by_layer_and_hash_and_forgets() {
    let mut text = TextComposer::new();
    text.set_base_cache_enabled(true);
    let layer = LayerId::new(b"L".to_vec());
    let texture = Rc::new(Texture {
        width: 2,
        height: 1,
        rgba: vec![0; 8],
    });
    assert!(text.cached_base(&layer, 7).is_none());
    text.store_base(&layer, 7, Rc::clone(&texture));
    assert!(text.cached_base(&layer, 7).is_some());

    assert!(text.cached_base(&layer, 8).is_none());
    text.forget_compose_cache(&layer);
    assert!(text.cached_base(&layer, 7).is_none());
}

#[test]
fn layout_cache_incremental_matches_full_rebake() {
    use yu_gfx::{TextFlagsSource, TextGlyph, TextStyle};

    fn layout_of(glyphs: &[(&[u8], i64)], visible: usize) -> TextLayoutFrame {
        let shown = glyphs.iter().take(visible).collect::<Vec<_>>();
        TextLayoutFrame {
            target: Some(LayerId::new(b"T".to_vec())),
            origin: (0, 0),
            style: TextStyle::default(),
            glyphs: shown
                .iter()
                .map(|(bytes, x)| TextGlyph {
                    bytes: (*bytes).to_vec().into(),
                    codec: Codec::Cp932,
                    full: true,
                    x: *x,
                    y: 0,
                    width: 20,
                    height: 20,
                    style: yu_gfx::TextGlyphStyle::default(),
                    draw_mode: 0,
                    bno: 1,
                })
                .collect(),
            line_height: 20,
            chars: shown.len(),
            flags_source: TextFlagsSource::TextFlag,
        }
    }

    let mut text = misans_composer();
    let layer = LayerId::new(b"T".to_vec());
    let base = Texture {
        width: 48,
        height: 24,
        rgba: vec![0; 48 * 24 * 4],
    };
    let base_rc = Rc::new(base.clone());
    let dims = (base.width, base.height);
    let full = layout_of(&[(b"\x82\xa0", 0), (b"\x82\xa2", 20)], 2);
    let compose = |text: &mut TextComposer, layout: &TextLayoutFrame| {
        text.compose_layer_cached_assets(
            &layer,
            1,
            42,
            dims,
            &[],
            Some(layout),
            &BTreeMap::new(),
            || Ok(Rc::clone(&base_rc)),
        )
        .expect("compose")
    };

    let (out, _stats) = compose(&mut text, &full);
    let full_pixels = out.expect("baked").texture.rgba.clone();

    let one = layout_of(&[(b"\x82\xa0", 0), (b"\x82\xa2", 20)], 1);
    let (out, _) = compose(&mut text, &one);
    assert_ne!(
        out.expect("reveal 1").texture.rgba,
        full_pixels,
        "reveal=1 must not show the second glyph"
    );

    let (out, stats) = compose(&mut text, &full);
    assert_eq!(
        out.expect("incremental").texture.rgba,
        full_pixels,
        "incremental repaint must be byte-identical to a full rebake"
    );
    assert_eq!(stats.glyphs, 2);
    assert_eq!(stats.draws, full.chars);

    let (out, stats) = compose(&mut text, &full);
    assert_eq!(out.expect("hit").texture.rgba, full_pixels);
    assert_eq!((stats.draws, stats.glyphs), (full.chars, 2));

    let (out, _) = compose(&mut text, &one);
    let reveal1 = out.expect("reveal 1 again").texture.rgba.clone();
    let (out, _) = compose(&mut text, &full);
    let inc = out.expect("incremental again");
    let rel = &inc.texture.rgba;
    let dirty = inc
        .dirty
        .expect("the incremental path must report a dirty rect");
    let mut bx0 = u32::MAX;
    let mut by0 = u32::MAX;
    let mut bx1 = 0u32;
    let mut by1 = 0u32;
    for y in 0..dims.1 {
        for x in 0..dims.0 {
            let i = ((y * dims.0 + x) * 4) as usize;
            if &rel[i..i + 4] != &reveal1[i..i + 4] {
                bx0 = bx0.min(x);
                by0 = by0.min(y);
                bx1 = bx1.max(x + 1);
                by1 = by1.max(y + 1);
            }
        }
    }
    assert!(
        bx1 > bx0 && by1 > by0,
        "the two layouts must have differing pixels"
    );
    assert!(
        dirty.x0 <= bx0 && dirty.y0 <= by0 && dirty.x1 >= bx1 && dirty.y1 >= by1,
        "dirty rect {dirty:?} does not cover the actual difference ({bx0},{by0})..({bx1},{by1})"
    );
    let mut patched = reveal1;
    for y in dirty.y0..dirty.y1 {
        let row = (y * dims.0) as usize * 4;
        let src = &rel[row + dirty.x0 as usize * 4..row + dirty.x1 as usize * 4];
        let dst = &mut patched[row + dirty.x0 as usize * 4..row + dirty.x1 as usize * 4];
        dst.copy_from_slice(src);
    }
    assert_eq!(
        &patched, rel,
        "applying only the dirty rect must be byte-identical to the full result (partial-upload equivalence)"
    );

    let moved = layout_of(&[(b"\x82\xa0", 0), (b"\x82\xa2", 25)], 2);
    let (out, _) = compose(&mut text, &moved);
    let (reference, _) = text.compose_layer_layout_owned(base, &moved);
    assert_eq!(
        out.expect("moved").texture.rgba,
        reference.rgba,
        "content changes must rebake, with pixels matching direct composition"
    );
}

#[test]
fn draws_incremental_reports_dirty_rect_covering_changes() {
    use yu_gfx::TextStyle;

    let mut text = misans_composer();
    let layer = LayerId::new(b"T".to_vec());
    let base = Texture {
        width: 64,
        height: 24,
        rgba: vec![0; 64 * 24 * 4],
    };
    let base_rc = Rc::new(base.clone());
    let dims = (base.width, base.height);
    let draw = |x: i64| TextDraw {
        target: layer.clone(),
        bytes: b"\x82\xa0".to_vec(),
        codec: Codec::Cp932,
        x,
        y: 0,
        style: TextStyle::default(),

        set: 1,
        bno: None,
        image: None,
    };
    let d0 = draw(0);
    let d1 = draw(20);
    let compose = |text: &mut TextComposer, revision: u64, draws: &[&TextDraw]| {
        text.compose_layer_cached_assets(
            &layer,
            revision,
            7,
            dims,
            draws,
            None,
            &BTreeMap::new(),
            || Ok(Rc::clone(&base_rc)),
        )
        .expect("compose")
    };

    let (out, _) = compose(&mut text, 1, &[&d0]);
    let first = out.expect("baked");
    assert!(
        first.dirty.is_none(),
        "a full rebake does not report a dirty rect"
    );

    let (out, _) = compose(&mut text, 2, &[&d0, &d1]);
    let inc = out.expect("incremental");
    assert_eq!(
        inc.prev_hash,
        Some(first.hash),
        "the incremental path must carry the previous state identity"
    );
    let dirty = inc
        .dirty
        .expect("the incremental path must report a dirty rect");
    let mut bx0 = u32::MAX;
    let mut by0 = u32::MAX;
    let mut bx1 = 0u32;
    let mut by1 = 0u32;
    for y in 0..dims.1 {
        for x in 0..dims.0 {
            let i = ((y * dims.0 + x) * 4) as usize;
            if &inc.texture.rgba[i..i + 4] != &first.texture.rgba[i..i + 4] {
                bx0 = bx0.min(x);
                by0 = by0.min(y);
                bx1 = bx1.max(x + 1);
                by1 = by1.max(y + 1);
            }
        }
    }
    assert!(
        bx1 > bx0 && by1 > by0,
        "appending a character must produce differing pixels"
    );
    assert!(
        dirty.x0 <= bx0 && dirty.y0 <= by0 && dirty.x1 >= bx1 && dirty.y1 >= by1,
        "dirty rect {dirty:?} does not cover the actual difference ({bx0},{by0})..({bx1},{by1})"
    );
    let mut patched = first.texture.rgba.clone();
    for y in dirty.y0..dirty.y1 {
        let row = (y * dims.0) as usize * 4;
        let src = &inc.texture.rgba[row + dirty.x0 as usize * 4..row + dirty.x1 as usize * 4];
        let dst = &mut patched[row + dirty.x0 as usize * 4..row + dirty.x1 as usize * 4];
        dst.copy_from_slice(src);
    }
    assert_eq!(
        &patched, &inc.texture.rgba,
        "applying only the dirty rect must be byte-identical to the incremental result (partial-upload equivalence)"
    );
}

fn misans_source() -> FontSource {
    FontSource::from_bytes(
        repo_bytes!("/switch/assets/fonts/MiSans.ttf").to_vec(),
        yu_font::FaceOrigin::Embedded,
    )
    .expect("bundled MiSans font")
}

fn misans_composer() -> TextComposer {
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
        text.resolve_face(&FaceKey::Name(Vec::new()))
            .expect("empty name")
            .0,
        host_face
    );
    assert_eq!(
        text.resolve_face(&FaceKey::Name(cp932(&host)))
            .expect("explicit family")
            .0,
        host_face
    );
    assert_eq!(
        text.resolve_face(&FaceKey::No(0))
            .expect("host-default NO")
            .0,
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
    assert_eq!(
        text.catalog_cp932(),
        catalog,
        "the listing must be cached and stable"
    );
    let names = text.catalog_cp932();
    let faces = text.catalog_faces.clone().expect("catalog faces");
    assert_eq!(names.len(), faces.len());
    assert_eq!(faces[0], host_face);
    for (index, face) in faces.iter().enumerate() {
        assert_eq!(
            text.resolve_face(&FaceKey::No(index as i64))
                .expect("catalog NO")
                .0,
            *face,
            "listing entry {index} misaligns with FONT[NO]"
        );
    }
}

#[test]
fn bundled_fonts_prefers_misans_and_lists_backups() {
    let source = yu_font::FontSource::load_with_extra_bytes(&[
        repo_bytes!("/switch/assets/fonts/MiSans.ttf").to_vec(),
        repo_bytes!("/switch/assets/fonts/OPPOSans.ttf").to_vec(),
        repo_bytes!("/switch/assets/fonts/OPPOSerif.ttf").to_vec(),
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
    assert_ne!(
        sans, serif,
        "MiSans and OPPOSerif must not collapse to one face"
    );
}

#[test]
fn uninstalled_host_default_is_not_advertised() {
    let mut text = misans_composer();
    let name = "Definitely-Not-Installed-Font-12345";
    text.set_default_font(Some(name.to_string()));
    assert_eq!(text.default_font(), Some(name));
    assert!(text.host_default_cp932().is_none());
    assert!(
        !text
            .catalog_cp932()
            .iter()
            .any(|entry| entry == &cp932(name)),
        "an uninstalled host default name must not appear in the listing"
    );
}
