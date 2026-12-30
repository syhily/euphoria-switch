use std::sync::Arc;
use std::time::Duration;

use yu_gfx::LayerId;
use yu_gfx::TextDraw;
use yu_gfx::TextStyle;
use yu_render::core::RenderTuning;
use yu_render::core::text::TextComposer;
use yu_render::core::texture::Texture;
use yu_test_support::repo_bytes;

use crate::text::fixtures::misans_composer;

fn composer(workers: usize) -> TextComposer {
    let mut text = TextComposer::with_tuning(RenderTuning {
        glyph_prefetch_workers: workers,
        ..RenderTuning::default()
    });
    text.add_font_bytes(&[Arc::new(repo_bytes!("/localization/fonts/MiSans.ttf").to_vec())]);
    text
}

fn draw(text: &str) -> TextDraw {
    TextDraw {
        target: LayerId::new(b"T"),
        bytes: yu_format::codec::encode_lossy(text),
        x: 2,
        y: 2,
        style: TextStyle {
            size_x: 24,
            size_y: 24,
            antialias: true,
            draw_mode: 1,
            ..TextStyle::default()
        },
        set: 0,
        bno: None,
        image: None,
    }
}

fn base() -> Texture {
    Texture {
        width: 96,
        height: 40,
        rgba: vec![20; 96 * 40 * 4],
    }
}

#[test]
fn prefetched_pages_compose_identically_to_inline_glyphs() {
    let text_bytes = yu_format::codec::encode_lossy("地獄変態Euphoria");
    let draws = vec![draw("地獄変態Euphoria")];
    let mut inline = misans_composer();
    let (expected, inline_stats) = inline.compose_layer(&base(), &draws, None);

    let mut prefetched = composer(2);
    assert_eq!(prefetched.glyph_store_len(), 0);
    let style = draws[0].style.clone();
    assert!(prefetched.prefetch_text_page(&text_bytes, &style) > 0);
    assert_eq!(
        prefetched.prefetch_text_page(&text_bytes, &style),
        0,
        "the same page is submitted once"
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while prefetched.glyph_store_len() < 12 {
        assert!(
            std::time::Instant::now() < deadline,
            "prefetch workers did not fill the store"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
    let (actual, stats) = prefetched.compose_layer(&base(), &draws, None);
    let (expected, actual) = (expected.unwrap(), actual.unwrap());
    assert_eq!(stats.glyphs, inline_stats.glyphs);
    assert_eq!(actual.rgba, expected.rgba);
}

#[test]
fn without_workers_prefetch_is_a_no_op() {
    let mut text = composer(0);
    let style = draw("予備").style;
    assert_eq!(
        text.prefetch_text_page(&yu_format::codec::encode_lossy("予備"), &style),
        0
    );
    assert_eq!(text.glyph_store_len(), 0);
}

#[test]
fn sheet_pages_compose_identically_without_touching_freetype() {
    let text_bytes = yu_format::codec::encode_lossy("地獄変態Euphoria");
    let draws = vec![draw("地獄変態Euphoria")];
    let mut inline = misans_composer();
    let (expected, _) = inline.compose_layer(&base(), &draws, None);
    let expected = expected.unwrap();

    let source = yu_font::FontSource::from_bytes(repo_bytes!("/localization/fonts/MiSans.ttf").to_vec()).unwrap();
    let mut builder = yu_font::GlyphSheetBuilder::new();
    let group = builder
        .group(
            &source,
            source.catalog()[0].face,
            yu_font::SheetStyle::square(24, false),
        )
        .unwrap();
    for ch in "地獄変態Euphoriaあ".chars() {
        builder.add(&source, group, ch);
    }
    let sheet = builder.finish().to_bytes().to_vec();

    for workers in [0, 2] {
        let mut with_sheet = composer(workers);
        with_sheet
            .set_glyph_sheet(yu_font::SheetBytes::new(sheet.clone()))
            .unwrap();
        let style = draws[0].style.clone();
        assert_eq!(
            with_sheet.prefetch_text_page(&text_bytes, &style),
            0,
            "sheet glyphs need no prefetch work (workers={workers})"
        );
        let (actual, stats) = with_sheet.compose_layer(&base(), &draws, None);
        let actual = actual.unwrap();
        assert_eq!(actual.rgba, expected.rgba, "workers={workers}");
        assert_eq!(stats.missing, 0, "workers={workers}");
        let renderer = with_sheet.renderer.as_ref().unwrap();
        assert_eq!(renderer.rasterizations(), 0, "FreeType stays idle (workers={workers})");
        assert_eq!(renderer.sheet_hits(), "地獄変態Euphoria".chars().count() as u64);
        assert_eq!(with_sheet.glyph_sheet_misses(), 0);
    }
}

#[test]
fn plain_tints_collect_masks_and_gradients_do_not() {
    let mut text = composer(0);
    assert!(text.available());
    let mut plain = draw("地獄");
    plain.style.color2 = Some(plain.style.color);
    let items = text.collect_glyphs(&plain).unwrap();
    assert!(!items.is_empty());
    assert!(
        items.iter().all(|item| item.mask.is_some()),
        "equal color/color2 yields coverage masks"
    );
    let mut gradient = draw("地獄");
    gradient.style.color2 = Some(0x0000_0000);
    let items = text.collect_glyphs(&gradient).unwrap();
    assert!(
        items.iter().all(|item| item.mask.is_none()),
        "a gradient keeps composed pixels"
    );
    let mut black = draw("地獄");
    black.style.color = 0x0000_0000;
    let items = text.collect_glyphs(&black).unwrap();
    assert!(
        items.iter().all(|item| item.mask.is_none()),
        "black ink under the default white color2 is a gradient"
    );
}
