use yu_render::core::scale_region;
use yu_test_support::soft::texture::Texture;

#[test]
fn nearest_maps_with_integer_division() {
    let src = Texture {
        width: 2,
        height: 2,
        rgba: vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255],
    };
    let out = scale_region(&src, 4, 4, None, false);
    assert_eq!(out.width, 4);

    assert_eq!(&out.rgba[0..4], &[1, 2, 3, 255]);
    assert_eq!(&out.rgba[8..12], &[4, 5, 6, 255]);

    assert_eq!(&out.rgba[32..36], &[7, 8, 9, 255]);
}

#[test]
fn region_is_inclusive() {
    let src = Texture {
        width: 4,
        height: 1,
        rgba: vec![1, 0, 0, 255, 2, 0, 0, 255, 3, 0, 0, 255, 4, 0, 0, 255],
    };
    let out = scale_region(&src, 3, 1, Some((1, 0, 2, 0)), false);
    assert_eq!(&out.rgba[0..4], &[2, 0, 0, 255]);
    assert_eq!(&out.rgba[8..12], &[3, 0, 0, 255]);
}
