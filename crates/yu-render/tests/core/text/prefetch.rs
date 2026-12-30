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
    text.set_host_fonts_only(true);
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
