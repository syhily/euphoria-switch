#![allow(clippy::unwrap_used)]

use yu_font::CacheLimits;
use yu_font::FontRenderer;
use yu_font::GlyphImage;
use yu_font::source::FontSource;
use yu_font::style::Rotation;
use yu_font::style::StylePolicy;
use yu_font::style::TextStyle;
use yu_font::vertical_form;
use yu_test_support::repo_bytes;

fn image_at(img: &GlyphImage, col: u32, row: u32) -> [u8; 4] {
    let i = ((row * img.width + col) * 4) as usize;
    img.rgba[i..i + 4].try_into().unwrap()
}

fn renderer() -> FontRenderer {
    FontRenderer::new(
        FontSource::from_bytes(repo_bytes!("/localization/fonts/MiSans.ttf").to_vec()).unwrap(),
        CacheLimits::default(),
    )
}

fn plain(face: yu_font::FaceId) -> TextStyle {
    let mut style = TextStyle::engine_default(face);
    style.sx = 24;
    style.sy = 24;
    style
}

fn same_image(a: &GlyphImage, b: &GlyphImage) -> bool {
    (a.left, a.top, a.width, a.height) == (b.left, b.top, b.width, b.height) && a.rgba == b.rgba
}

#[test]
fn only_rotation_one_turns_a_quarter_clockwise() {
    assert_eq!(Rotation::from_script(0), Some(Rotation::None));
    assert_eq!(Rotation::from_script(1), Some(Rotation::QuarterClockwise));
    for value in 2..=8 {
        assert_eq!(Rotation::from_script(value), Some(Rotation::None));
    }
    assert_eq!(Rotation::from_script(9), None);
    assert_eq!(Rotation::from_script(-1), None);
}

#[test]
fn quarter_turn_rotates_ink_about_the_cell_center() {
    let mut renderer = renderer();
    let plain = plain(renderer.source().catalog()[0].face);
    let ascent = renderer.source().ascent_px(plain.face, plain.sy).unwrap().round() as i32;
    let mut turned = plain;
    turned.rotation = Rotation::QuarterClockwise;

    let base = renderer.render_glyph('～', &plain, StylePolicy::Reference).unwrap();
    let turned_image = renderer.render_glyph('～', &turned, StylePolicy::Reference).unwrap();
    assert!(!base.is_empty());
    assert_eq!(turned_image.width, base.height);
    assert_eq!(turned_image.height, base.width);
    assert_eq!(turned_image.left, 24 - ascent - base.top - base.height as i32);
    assert_eq!(turned_image.top, -ascent + base.left);
    assert_eq!(turned_image.advance, base.advance);
    for row in 0..base.height {
        for col in 0..base.width {
            assert_eq!(
                image_at(&turned_image, base.height - 1 - row, col),
                image_at(&base, col, row),
                "pixel ({col}, {row})"
            );
        }
    }
}

#[test]
fn vertical_forms_map_cjk_punctuation_to_presentation_forms() {
    assert_eq!(vertical_form('「'), Some('\u{fe41}'));
    assert_eq!(vertical_form('“'), Some('\u{fe41}'));
    assert_eq!(vertical_form('’'), Some('\u{fe44}'));
    assert_eq!(vertical_form('》'), Some('\u{fe3e}'));
    assert_eq!(vertical_form('…'), Some('\u{fe19}'));
    assert_eq!(vertical_form('—'), Some('\u{fe31}'));
    assert_eq!(vertical_form('：'), Some('\u{fe13}'));
    assert_eq!(vertical_form('（'), Some('\u{fe35}'));
    assert_eq!(vertical_form('～'), None);
    assert_eq!(vertical_form('·'), None);
}

#[test]
fn vertical_style_draws_the_presentation_form_instead_of_rotating() {
    let mut renderer = renderer();
    let plain = plain(renderer.source().catalog()[0].face);
    let mut vertical = plain;
    vertical.vertical = true;
    vertical.rotation = Rotation::QuarterClockwise;

    for (ch, form) in [
        ('：', '\u{fe13}'),
        ('…', '\u{fe19}'),
        ('—', '\u{fe31}'),
        ('（', '\u{fe35}'),
        ('「', '\u{fe41}'),
        ('“', '\u{fe41}'),
        ('’', '\u{fe44}'),
    ] {
        let expected = renderer.render_glyph(form, &plain, StylePolicy::Reference).unwrap();
        let drawn = renderer.render_glyph(ch, &vertical, StylePolicy::Reference).unwrap();
        assert!(same_image(&drawn, &expected), "{ch} must render as {form}");
        let horizontal = renderer.render_glyph(ch, &plain, StylePolicy::Reference).unwrap();
        assert!(
            !same_image(&drawn, &horizontal),
            "{ch} must differ from its horizontal glyph"
        );
    }
}

#[test]
fn vertical_style_keeps_rotating_marks_without_a_presentation_form() {
    let mut renderer = renderer();
    let plain = plain(renderer.source().catalog()[0].face);
    let mut turned = plain;
    turned.rotation = Rotation::QuarterClockwise;
    let mut vertical = turned;
    vertical.vertical = true;

    let rotated = renderer.render_glyph('～', &turned, StylePolicy::Reference).unwrap();
    let drawn = renderer.render_glyph('～', &vertical, StylePolicy::Reference).unwrap();
    assert!(same_image(&drawn, &rotated));
}

#[test]
fn rotation_and_vertical_forms_change_the_glyph_cache_key() {
    let source = FontSource::from_bytes(repo_bytes!("/localization/fonts/MiSans.ttf").to_vec()).unwrap();
    let mut plain = plain(source.catalog()[0].face);
    let key = yu_font::GlyphKey::from_style('あ', &plain);
    plain.rotation = Rotation::QuarterClockwise;
    assert_ne!(yu_font::GlyphKey::from_style('あ', &plain), key);
    plain.rotation = Rotation::None;
    plain.vertical = true;
    assert_ne!(yu_font::GlyphKey::from_style('あ', &plain), key);
}
