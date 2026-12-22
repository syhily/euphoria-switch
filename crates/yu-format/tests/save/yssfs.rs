use yu_format::save::yssfs::LEN;
use yu_format::save::yssfs::SAVE_PATH_TYPE_OFFSET;
use yu_format::save::yssfs::save_path_type;

fn file_with(value: u32) -> Vec<u8> {
    let mut bytes = vec![0u8; LEN];
    bytes[SAVE_PATH_TYPE_OFFSET..SAVE_PATH_TYPE_OFFSET + 4].copy_from_slice(&value.to_le_bytes());
    bytes
}

#[test]
fn reads_field_at_0x54_and_accepts_only_0_to_3() {
    for v in 0..=3u32 {
        assert_eq!(save_path_type(&file_with(v)), v);
    }

    assert_eq!(save_path_type(&file_with(4)), 0);
    assert_eq!(save_path_type(&file_with(0xffff_ffff)), 0);
}

#[test]
fn missing_or_short_file_is_zero() {
    assert_eq!(save_path_type(&[]), 0);
    assert_eq!(save_path_type(&[0u8; SAVE_PATH_TYPE_OFFSET]), 0);

    assert_eq!(save_path_type(&[0u8; LEN]), 0);
}
