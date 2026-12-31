#![allow(clippy::unwrap_used)]

use std::sync::Arc;

use yu_font::cache::CacheLimits;
use yu_font::cache::GlyphCache;
use yu_font::cache::GlyphKey;
use yu_font::color::Rgb;
use yu_font::face::FaceId;
use yu_font::image::GlyphImage;
use yu_font::style::AaMode;
use yu_font::style::DrawMode;
use yu_font::style::Gradation;
use yu_font::style::GradationScope;
use yu_font::style::Italic;
use yu_font::style::Kerning;
use yu_font::style::Outline;
use yu_font::style::Rotation;
use yu_font::style::Shadow;
use yu_font::style::TextStyle;

fn img(w: u32, h: u32) -> Arc<GlyphImage> {
    Arc::new(GlyphImage {
        width: w,
        height: h,
        left: 0,
        top: 0,
        advance: w as i32 * 256,
        rgba: vec![0; (w * h * 4) as usize],
    })
}

fn key(ch: char) -> GlyphKey {
    GlyphKey {
        face: FaceId(0),
        ch,
        sx: 12,
        sy: 12,
        bold: false,
        italic_q: 0,
        aa: AaMode::Grayscale,
        outline_width: 0,
        outline_color: Rgb::BLACK,
        shadow_dx: 0,
        shadow_dy: 0,
        shadow_color: Rgb::BLACK,
        shadow_blur: 0,
        shadow_outline: false,
        rotation: Rotation::None,
        vertical: false,
        color: Rgb::WHITE,
        color2: Rgb::WHITE,
        gradation_octant: 1,
        draw_mode: DrawMode::Replace,
    }
}

#[test]
fn font_changes_and_character_edits_never_reuse_a_glyph() {
    let base = TextStyle::engine_default(FaceId(0));
    let first = GlyphKey::from_style('A', &base);
    assert_eq!(first, GlyphKey::from_style('A', &base.clone()));
    assert_ne!(first, GlyphKey::from_style('B', &base));
    type StyleChange = Box<dyn Fn(&mut TextStyle)>;
    let changes: Vec<(&str, StyleChange)> = vec![
        ("face", Box::new(|s| s.face = FaceId(1))),
        ("width", Box::new(|s| s.sx = 24)),
        ("height", Box::new(|s| s.sy = 24)),
        ("bold", Box::new(|s| s.bold = true)),
        ("italic", Box::new(|s| s.italic = Italic::Face)),
        ("antialiasing", Box::new(|s| s.aa = AaMode::None)),
        ("color", Box::new(|s| s.color = Rgb::new(1, 2, 3))),
        ("color2", Box::new(|s| s.color2 = Rgb::new(1, 2, 3))),
        ("gradation", Box::new(|s| s.gradation = Gradation::None)),
        ("draw mode", Box::new(|s| s.draw_mode = DrawMode::Blend)),
        ("rotation", Box::new(|s| s.rotation = Rotation::QuarterClockwise)),
        ("outline", Box::new(|s| s.outline = Some(Outline::new(1, Rgb::BLACK)))),
        (
            "shadow",
            Box::new(|s| {
                s.shadow = Some(Shadow {
                    dx: 1,
                    dy: 0,
                    color: Rgb::BLACK,
                    blur: 0,
                    include_outline: false,
                })
            }),
        ),
    ];
    for (name, change) in changes {
        let mut style = base;
        change(&mut style);
        assert_ne!(first, GlyphKey::from_style('A', &style), "{name}");
    }
    let mut layout_only = base;
    layout_only.kerning = Kerning::Font;
    layout_only.gradation_scope = GradationScope::WholeRun;
    assert_eq!(first, GlyphKey::from_style('A', &layout_only));
}

#[test]
fn eviction_is_lru_and_deterministic() {
    let mut c = GlyphCache::new(CacheLimits {
        max_entries: 2,
        max_pixels: 1_000_000,
    });
    c.insert(key('a'), img(4, 4));
    c.insert(key('b'), img(4, 4));
    assert!(c.get(&key('a')).is_some());
    c.insert(key('c'), img(4, 4));
    assert!(c.get(&key('a')).is_some());
    assert!(c.get(&key('b')).is_none());
    assert!(c.get(&key('c')).is_some());
    assert_eq!(c.stats().evictions, 1);
}

#[test]
fn pixel_limit_is_enforced() {
    let mut c = GlyphCache::new(CacheLimits {
        max_entries: 100,
        max_pixels: 20,
    });
    c.insert(key('a'), img(4, 4));
    c.insert(key('b'), img(4, 4));
    assert!(c.stats().pixels <= 20);
}
