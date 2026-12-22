use yu_render::core::surface::alloc_filled_rgba;

#[test]
fn filled_surface_matches_pixel_wise_construction() {
    for color in [[0, 0, 0, 0], [7, 7, 7, 7], [1, 2, 3, 4]] {
        for pixels in [0usize, 1, 17, 4096, 4097, 10_000] {
            let expected: Vec<u8> = (0..pixels).flat_map(|_| color).collect();
            assert_eq!(alloc_filled_rgba(pixels, color), expected);
        }
    }
}
