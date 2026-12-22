#![allow(clippy::unwrap_used)]

use yu_font::color::Rgba;

#[test]
fn source_over_is_identity_for_opaque() {
    let a = Rgba::new(10, 20, 30, 255);
    assert_eq!(a.over(Rgba::new(1, 2, 3, 128)), a);
}
