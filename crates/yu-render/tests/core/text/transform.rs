use std::collections::BTreeMap;
use std::rc::Rc;

use yu_format::Codec;
use yu_gfx::LayerId;
use yu_gfx::TextDraw;
use yu_gfx::TextLayoutFrame;
use yu_render::core::text::LayerComposeInput;
use yu_render::core::text::TextComposer;
use yu_render::core::texture::Texture;

use crate::text::fixtures::misans_composer;

#[test]
fn display_transform_maps_carrier_chars_and_rules() {
    let mut text = TextComposer::new();
    let map = yu_format::text::CharMap::from_pairs("abc", "甲乙丙").unwrap();
    text.set_transform(Some(std::sync::Arc::new(yu_format::text::TextTransform {
        rules: vec![
            yu_format::text::TextRule::ReplaceChars(map),
            yu_format::text::TextRule::ReplaceFull(vec![("甲乙丙".to_string(), "映射成功".to_string())]),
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
    let layer = LayerId::new(b"L");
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
    use yu_gfx::TextFlagsSource;
    use yu_gfx::TextGlyph;
    use yu_gfx::TextStyle;

    fn layout_of(glyphs: &[(&[u8], i64)], visible: usize) -> TextLayoutFrame {
        let shown = glyphs.iter().take(visible).collect::<Vec<_>>();
        TextLayoutFrame {
            target: Some(LayerId::new(b"T")),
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
    let layer = LayerId::new(b"T");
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
            LayerComposeInput {
                base_key: 42,
                base_dims: dims,
                draws: &[],
                layout: Some(layout),
            },
            &BTreeMap::new(),
            || Ok::<_, yu_diag::Diag>(Rc::clone(&base_rc)),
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
    let dirty = inc.dirty.expect("the incremental path must report a dirty rect");
    let mut bx0 = u32::MAX;
    let mut by0 = u32::MAX;
    let mut bx1 = 0u32;
    let mut by1 = 0u32;
    for y in 0..dims.1 {
        for x in 0..dims.0 {
            let i = ((y * dims.0 + x) * 4) as usize;
            if rel[i..i + 4] != reveal1[i..i + 4] {
                bx0 = bx0.min(x);
                by0 = by0.min(y);
                bx1 = bx1.max(x + 1);
                by1 = by1.max(y + 1);
            }
        }
    }
    assert!(bx1 > bx0 && by1 > by0, "the two layouts must have differing pixels");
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
    let layer = LayerId::new(b"T");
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
            LayerComposeInput {
                base_key: 7,
                base_dims: dims,
                draws,
                layout: None,
            },
            &BTreeMap::new(),
            || Ok::<_, yu_diag::Diag>(Rc::clone(&base_rc)),
        )
        .expect("compose")
    };

    let (out, _) = compose(&mut text, 1, &[&d0]);
    let first = out.expect("baked");
    assert!(first.dirty.is_none(), "a full rebake does not report a dirty rect");

    let (out, _) = compose(&mut text, 2, &[&d0, &d1]);
    let inc = out.expect("incremental");
    assert_eq!(
        inc.prev_hash,
        Some(first.hash),
        "the incremental path must carry the previous state identity"
    );
    let dirty = inc.dirty.expect("the incremental path must report a dirty rect");
    let mut bx0 = u32::MAX;
    let mut by0 = u32::MAX;
    let mut bx1 = 0u32;
    let mut by1 = 0u32;
    for y in 0..dims.1 {
        for x in 0..dims.0 {
            let i = ((y * dims.0 + x) * 4) as usize;
            if inc.texture.rgba[i..i + 4] != first.texture.rgba[i..i + 4] {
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
