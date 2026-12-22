#![allow(clippy::unwrap_used)]

use yu_font::image::GlyphBitmap;
use yu_font::image::GlyphImage;

#[test]
fn hash_is_stable_across_calls() {
    let b = GlyphBitmap {
        width: 2,
        height: 1,
        bearing_x: 0,
        bearing_y: 0,
        advance: 512,
        coverage: vec![0, 255],
    };
    assert_eq!(b.hash64(), b.hash64());
    assert_eq!(b.coverage, [0, 255]);
}

#[test]
fn draw_replace_writes_transparent_pixels() {
    let img = GlyphImage {
        width: 1,
        height: 1,
        left: 0,
        top: 0,
        advance: 0,
        rgba: vec![0, 0, 0, 0],
    };
    let mut dst = vec![9, 9, 9, 9];
    img.draw_onto(&mut dst, 1, 1, 0, 0, false);
    assert_eq!(dst, vec![0, 0, 0, 0]);
}

#[test]
fn draw_overhang_leaves_destination_unchanged() {
    let img = GlyphImage {
        width: 2,
        height: 2,
        left: 0,
        top: 0,
        advance: 0,
        rgba: [1, 2, 3, 255].repeat(4),
    };
    let mut dst = vec![9, 9, 9, 9];
    img.draw_onto(&mut dst, 1, 1, 0, 0, false);
    assert_eq!(dst, vec![9, 9, 9, 9]);
}
