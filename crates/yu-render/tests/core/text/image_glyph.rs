use std::collections::BTreeMap;
use std::rc::Rc;

use yu_gfx::LayerId;
use yu_gfx::TextDraw;
use yu_gfx::TextImage;
use yu_gfx::TextLayoutFrame;
use yu_gfx::TextStyle;
use yu_render::core::text::LayerComposeInput;
use yu_render::core::text::TextComposer;
use yu_render::core::texture::Texture;

fn image_draw(x: i64, y: i64, tint: Option<u32>) -> TextDraw {
    image_draw_with(x, y, tint, None)
}

fn image_draw_with(x: i64, y: i64, tint: Option<u32>, cell: Option<(u32, u32, u32, u32)>) -> TextDraw {
    TextDraw {
        target: LayerId::new(b"T"),
        bytes: Vec::new(),
        codec: yu_format::Codec::Cp932,
        x,
        y,
        style: TextStyle::default(),
        set: 0,
        bno: None,
        image: Some(TextImage {
            asset: b"g".to_vec(),
            cell,
            width: 2,
            height: 2,
            tint,
        }),
    }
}

#[test]
fn image_glyph_cell_samples_subrect_only() {
    let mut composer = TextComposer::new();
    let base = Texture {
        width: 8,
        height: 8,
        rgba: vec![0; 8 * 8 * 4],
    };

    let mut rgba = vec![0u8; 4 * 4 * 4];
    for y in 2..4 {
        for x in 2..4 {
            let i = (y * 4 + x) * 4;
            rgba[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
        }
    }
    let sheet = Texture {
        width: 4,
        height: 4,
        rgba,
    };
    let mut assets = BTreeMap::new();
    assets.insert(b"g".to_vec(), Rc::new(sheet));
    let draw = image_draw_with(0, 0, None, Some((2, 2, 2, 2)));
    let (out, stats) = composer.compose_layer_assets(&base, &[draw], None, &assets);
    let out = out.expect("composed");

    for y in 0..2 {
        for x in 0..2 {
            let i = (y * 8 + x) * 4;
            assert_eq!(&out.rgba[i..i + 4], &[255, 255, 255, 255], "cell unit pixels");
        }
    }

    let i = (2 * 8) * 4;
    assert_eq!(&out.rgba[i..i + 4], &[0, 0, 0, 0], "outside the cell stays transparent");
    assert_eq!(stats.glyphs, 1);
}

#[test]
fn image_glyph_paints_and_tints() {
    let mut composer = TextComposer::new();
    let base = Texture {
        width: 8,
        height: 8,
        rgba: vec![0; 8 * 8 * 4],
    };
    let glyph = Texture {
        width: 2,
        height: 2,
        rgba: vec![255; 2 * 2 * 4],
    };
    let mut assets = BTreeMap::new();
    assets.insert(b"g".to_vec(), Rc::new(glyph));
    let (out, stats) = composer.compose_layer_assets(&base, &[image_draw(2, 2, Some(0x40_4040))], None, &assets);
    let out = out.expect("composed");
    let px = &out.rgba[((2 * 8 + 2) * 4)..((2 * 8 + 2) * 4 + 4)];
    assert_eq!(
        px,
        [128, 128, 128, 255],
        "MEIDO 0x40 on 255: 255 - ((255 * 64) >> 7) = 128 per 0x42ef58"
    );
    assert_eq!(&out.rgba[0..4], [0, 0, 0, 0], "outside the image stays transparent");
    assert_eq!(stats.glyphs, 1);
    assert!(!stats.diags.iter().any(|d| d.contains("missing")));
}

#[test]
fn mixed_layout_cache_preserves_image_prefix_across_replay() {
    let mut composer = TextComposer::new();
    let layer = LayerId::new(b"T");
    let base = Rc::new(Texture {
        width: 8,
        height: 4,
        rgba: vec![0; 8 * 4 * 4],
    });

    let layout = TextLayoutFrame {
        target: Some(layer.clone()),
        origin: (4, 0),
        style: TextStyle::default(),
        glyphs: Vec::new(),
        line_height: 2,
        chars: 0,
        flags_source: yu_gfx::TextFlagsSource::TextFlag,
    };
    let images = BTreeMap::from([(
        b"g".to_vec(),
        Rc::new(Texture {
            width: 2,
            height: 2,
            rgba: [255, 255, 255, 128].repeat(4),
        }),
    )]);
    let head = image_draw(0, 0, None);
    let tail = image_draw(2, 0, Some(0x4080ff));
    let first = [&head][..].to_vec();
    let both = [&head, &tail];
    let (reference, _) = composer.compose_layer_refs_assets(&base, &both, Some(&layout), &images);
    let reference = reference.expect("uncached mixed surface");
    assert_eq!(reference.rgba[3], 128, "prefix fixture must have ink");
    for (rev, draws) in [(1, first.as_slice()), (2, both.as_slice()), (2, both.as_slice())] {
        let (actual, _) = composer
            .compose_layer_cached_assets(
                &layer,
                rev,
                LayerComposeInput {
                    base_key: 1,
                    base_dims: (8, 4),
                    draws,
                    layout: Some(&layout),
                },
                &images,
                || Ok::<_, yu_diag::Diag>(Rc::clone(&base)),
            )
            .expect("mixed surface");
        let actual = actual.expect("baked");
        assert_eq!(actual.texture.rgba[3], 128, "prefix dropped or double-painted");
        if rev == 2 {
            assert_eq!(actual.texture.rgba, reference.rgba);
        }
    }
}

#[test]
fn missing_image_is_not_cached_and_retries() {
    let mut composer = TextComposer::new();
    let base = Rc::new(Texture {
        width: 8,
        height: 8,
        rgba: vec![0; 8 * 8 * 4],
    });
    let layer = LayerId::new(b"T");
    let draw = image_draw(2, 2, None);
    let draws = [&draw];

    let (out, stats) = composer
        .compose_layer_cached_assets(
            &layer,
            1,
            LayerComposeInput {
                base_key: 42,
                base_dims: (8, 8),
                draws: &draws,
                layout: None,
            },
            &BTreeMap::new(),
            || Ok::<_, yu_diag::Diag>(Rc::clone(&base)),
        )
        .expect("compose");
    assert!(out.is_some());
    assert_eq!(stats.missing, 1);
    assert!(
        composer.compose_cache.is_empty(),
        "missing-image results must not enter the cache"
    );

    let mut assets = BTreeMap::new();
    assets.insert(
        b"g".to_vec(),
        Rc::new(Texture {
            width: 2,
            height: 2,
            rgba: vec![255; 2 * 2 * 4],
        }),
    );
    let (out, stats) = composer
        .compose_layer_cached_assets(
            &layer,
            1,
            LayerComposeInput {
                base_key: 42,
                base_dims: (8, 8),
                draws: &draws,
                layout: None,
            },
            &assets,
            || Ok::<_, yu_diag::Diag>(Rc::clone(&base)),
        )
        .expect("compose");
    assert_eq!(stats.glyphs, 1);
    let out = out.expect("composed");
    let px = &out.texture.rgba[((2 * 8 + 2) * 4)..((2 * 8 + 2) * 4 + 4)];
    assert_eq!(px, [255, 255, 255, 255]);
}
