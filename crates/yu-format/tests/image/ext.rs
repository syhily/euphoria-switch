use yu_format::image::ext::*;

#[test]
fn v500_code_table_swaps_first_two_and_adds_ydg() {
    assert_eq!(extension(1, true), Some(".bmp"));
    assert_eq!(extension(2, true), Some(".png"));
    assert_eq!(extension(5, true), Some(".ydg"));
    assert_eq!(extension(6, true), Some(".webp"));
    assert_eq!(extension(5, false), Some(".psb"));
    assert_eq!(extension(6, false), None);
}
