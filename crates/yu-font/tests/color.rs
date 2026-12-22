#![allow(clippy::unwrap_used)]

use yu_font::color::Rgb;
use yu_font::color::Rgba;

#[test]
fn script_rgb_order_matches_manual() {
    assert_eq!(Rgb::from_rgb_u32(0x00ff00).to_rgb_u32(), 0x00ff00);
    assert_eq!(Rgb::from_script(0x0000ff), Some(Rgb::new(0, 0, 255)));
    assert_eq!(Rgb::from_script(0x100_0000), None);
}

#[test]
fn source_over_is_identity_for_opaque() {
    let a = Rgba::new(10, 20, 30, 255);
    assert_eq!(a.over(Rgba::new(1, 2, 3, 128)), a);
}
