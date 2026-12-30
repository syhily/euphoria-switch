#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::Duration;

use yu_font::CacheLimits;
use yu_font::Claim;
use yu_font::FontRenderer;
use yu_font::GlyphImage;
use yu_font::GlyphKey;
use yu_font::GlyphPrefetch;
use yu_font::GlyphStore;
use yu_font::PrefetchJob;
use yu_font::face::FaceOrigin;
use yu_font::source::FontSource;
use yu_font::style::StylePolicy;
use yu_font::style::TextStyle;
use yu_test_support::repo_bytes;

fn glyph(rgba: [u8; 4]) -> GlyphImage {
    GlyphImage {
        width: 1,
        height: 1,
        left: 0,
        top: 0,
        advance: 0,
        rgba: rgba.to_vec(),
    }
}

fn style(source: &FontSource) -> TextStyle {
    TextStyle::engine_default(source.catalog()[0].face)
}

fn wait_until(mut done: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while !done() {
        assert!(
            std::time::Instant::now() < deadline,
            "prefetch workers did not finish in time"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn store_claims_completes_waits_and_evicts() {
    let store = GlyphStore::shared();
    let source = FontSource::from_bytes(
        repo_bytes!("/localization/fonts/MiSans.ttf").to_vec(),
        FaceOrigin::Embedded,
    )
    .unwrap();
    let text_style = style(&source);
    let key = GlyphKey::from_style('あ', &text_style);
    assert!(matches!(store.claim(&key), Claim::Claimed));
    assert!(matches!(store.claim(&key), Claim::Busy));
    assert!(store.get(&key).is_none());
    let ready = Arc::new(glyph([1, 2, 3, 4]));
    store.complete(key, Arc::clone(&ready));
    assert!(Arc::ptr_eq(&store.get(&key).unwrap(), &ready));
    assert!(matches!(store.wait_busy(&key), Some(image) if Arc::ptr_eq(&image, &ready)));

    let abandoned = GlyphKey::from_style('い', &text_style);
    assert!(matches!(store.claim(&abandoned), Claim::Claimed));
    std::thread::spawn({
        let store = Arc::clone(&store);
        move || {
            std::thread::sleep(Duration::from_millis(5));
            store.abandon(&abandoned);
        }
    });
    assert!(store.wait_busy(&abandoned).is_none(), "abandoned claims stop waiting");
    assert!(matches!(store.claim(&abandoned), Claim::Claimed));

    for i in 0..20_000u32 {
        let key = GlyphKey::from_style(char::from_u32(0x4e00 + i).unwrap(), &text_style);
        store.complete(key, Arc::new(glyph([0, 0, 0, 1])));
    }
    assert!(store.len() <= 16_384, "entries stay bounded: {}", store.len());
    assert!(store.get(&key).is_none(), "oldest entries evict first");
    store.clear();
    assert!(store.is_empty());
}

#[test]
fn prefetched_glyphs_match_inline_rasterization() {
    let font = Arc::new(repo_bytes!("/localization/fonts/MiSans.ttf").to_vec());
    let source = FontSource::from_bytes((*font).clone(), FaceOrigin::Embedded).unwrap();
    let text_style = style(&source);
    let chars = [
        '地', '獄', '変', '態', 'E', 'u', 'p', 'h', 'o', 'r', 'i', 'a', '峰', '不', '二', '子',
    ];
    let mut inline = FontRenderer::new(
        FontSource::from_bytes((*font).clone(), FaceOrigin::Embedded).unwrap(),
        CacheLimits::default(),
    );
    let expected: Vec<Arc<GlyphImage>> = chars
        .iter()
        .map(|&ch| inline.render_glyph(ch, &text_style, StylePolicy::Reference).unwrap())
        .collect();

    let store = GlyphStore::shared();
    let prefetch = GlyphPrefetch::spawn(&[font], false, Arc::clone(&store), 2).unwrap();
    for &ch in &chars {
        assert!(prefetch.submit(PrefetchJob {
            key: GlyphKey::from_style(ch, &text_style),
            style: text_style,
            ch,
        }));
    }
    wait_until(|| {
        chars
            .iter()
            .all(|&ch| store.get(&GlyphKey::from_style(ch, &text_style)).is_some())
    });
    assert!(store.len() >= chars.len());
    for (image, expected) in chars
        .iter()
        .map(|&ch| store.get(&GlyphKey::from_style(ch, &text_style)).unwrap())
        .zip(&expected)
    {
        assert_eq!(&*image, &**expected);
    }
    prefetch.finish();

    let mut consumer = FontRenderer::new(
        FontSource::from_bytes(
            repo_bytes!("/localization/fonts/MiSans.ttf").to_vec(),
            FaceOrigin::Embedded,
        )
        .unwrap(),
        CacheLimits::default(),
    );
    consumer.set_store(Some(Arc::clone(&store)));
    for (ch, expected) in chars.iter().zip(&expected) {
        let image = consumer.render_glyph(*ch, &text_style, StylePolicy::Reference).unwrap();
        assert!(
            store
                .get(&GlyphKey::from_style(*ch, &text_style))
                .is_some_and(|stored| Arc::ptr_eq(&stored, &image))
        );
        assert_eq!(&*image, &**expected);
    }
}

#[test]
fn renderer_without_store_claims_and_completes_alone() {
    let source = FontSource::from_bytes(
        repo_bytes!("/localization/fonts/MiSans.ttf").to_vec(),
        FaceOrigin::Embedded,
    )
    .unwrap();
    let text_style = style(&source);
    let mut renderer = FontRenderer::new(source, CacheLimits::default());
    let key = GlyphKey::from_style('彩', &text_style);
    let image = renderer
        .render_glyph('彩', &text_style, StylePolicy::Reference)
        .unwrap();
    assert!(renderer.has_glyph(&key));
    assert!(image.rgba.len() == (image.width * image.height * 4) as usize);
}
