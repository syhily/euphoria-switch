use yu_format::image::ext::extension;

#[test]
fn extension_codes_match_474_image_formats() {
    assert_eq!(extension(1), Some(".png"));
    assert_eq!(extension(2), Some(".bmp"));
    assert_eq!(extension(3), Some(".jpg"));
    assert_eq!(extension(4), Some(".gif"));
    assert_eq!(extension(5), Some(".psb"));
    assert_eq!(extension(0), None);
    assert_eq!(extension(6), None);
}
