#![allow(clippy::unwrap_used)]

use yu_font::color::Rgb;
use yu_font::face::FaceId;
use yu_font::style::AaMode;
use yu_font::style::DrawMode;
use yu_font::style::Gradation;
use yu_font::style::Rotation;
use yu_font::style::StylePolicy;
use yu_font::style::TextStyle;

#[test]
fn engine_defaults_match_re_facts() {
    let face = FaceId(0);
    let s = TextStyle::engine_default(face);
    assert_eq!((s.sx, s.sy), (20, 20));
    assert_eq!(s.aa, AaMode::Grayscale);
    assert_eq!(s.color, Rgb::WHITE);
    assert_eq!(s.color2, Rgb::WHITE);
    assert_eq!(s.gradation, Gradation::Direction { octant: 1 });
    assert_eq!(s.rotation, Rotation::None);
    assert_eq!(s.draw_mode, DrawMode::Replace);
    assert!(!s.bold);
}

#[test]
fn strict_rejects_unverified_gradient() {
    let face = FaceId(0);
    let mut s = TextStyle::engine_default(face);
    s.color2 = Rgb::new(0, 0, 255);
    assert!(s.validate(StylePolicy::Strict).is_err());
    assert!(s.validate(StylePolicy::Reference).is_ok());
}

#[test]
fn cleartype_is_unimplemented_even_in_reference() {
    let face = FaceId(0);
    let mut s = TextStyle::engine_default(face);
    s.aa = AaMode::ClearType;
    assert!(s.validate(StylePolicy::Reference).is_err());
}
