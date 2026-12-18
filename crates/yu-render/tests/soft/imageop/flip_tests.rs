use yu_render::soft::imageop::*;
use yu_render::soft::texture::Texture;

fn tex2x2() -> Texture {
    Texture {
        width: 2,
        height: 2,
        rgba: vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 128,
        ],
    }
}

#[test]
fn vertical_swaps_rows_only() {
    let mut t = tex2x2();
    apply_vertical(&mut t);
    assert_eq!(
        &t.rgba[0..4],
        &[0, 0, 255, 255],
        "new row 0 = old row 1, left"
    );
    assert_eq!(
        &t.rgba[4..8],
        &[255, 255, 255, 128],
        "new row 0 = old row 1, right"
    );
    assert_eq!(
        &t.rgba[8..12],
        &[255, 0, 0, 255],
        "new row 1 = old row 0, left"
    );
    assert_eq!(
        &t.rgba[12..16],
        &[0, 255, 0, 255],
        "new row 1 = old row 0, right"
    );
}

#[test]
fn horizontal_swaps_columns_only_and_roundtrips() {
    let mut t = tex2x2();
    apply_horizontal(&mut t);
    assert_eq!(
        &t.rgba[0..4],
        &[0, 255, 0, 255],
        "new row 0 left = old row 0 right"
    );
    assert_eq!(
        &t.rgba[8..12],
        &[255, 255, 255, 128],
        "new row 1 left = old row 1 right"
    );
    apply_horizontal(&mut t);
    assert_eq!(t.rgba, tex2x2().rgba, "two horizontal flips must restore");
}

#[test]
fn vertical_is_involution() {
    let mut t = tex2x2();
    apply_vertical(&mut t);
    apply_vertical(&mut t);
    assert_eq!(t.rgba, tex2x2().rgba, "two vertical flips must restore");
}
