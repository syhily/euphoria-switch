pub const LEN: usize = 0x80;

pub const SAVE_PATH_TYPE_OFFSET: usize = 0x54;

#[must_use]
pub fn save_path_type(buf: &[u8]) -> u32 {
    let Some(cell) = buf.get(SAVE_PATH_TYPE_OFFSET..SAVE_PATH_TYPE_OFFSET + 4) else {
        return 0;
    };
    match u32::from_le_bytes([cell[0], cell[1], cell[2], cell[3]]) {
        v @ 0..=3 => v,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file_with(value: u32) -> Vec<u8> {
        let mut bytes = vec![0u8; LEN];
        bytes[SAVE_PATH_TYPE_OFFSET..SAVE_PATH_TYPE_OFFSET + 4]
            .copy_from_slice(&value.to_le_bytes());
        bytes
    }

    #[test]
    fn reads_field_at_0x54_and_accepts_only_0_to_3() {
        for v in 0..=3u32 {
            assert_eq!(save_path_type(&file_with(v)), v);
        }
       
        assert_eq!(save_path_type(&file_with(4)), 0);
        assert_eq!(save_path_type(&file_with(0xFFFF_FFFF)), 0);
    }

    #[test]
    fn missing_or_short_file_is_zero() {
        assert_eq!(save_path_type(&[]), 0);
        assert_eq!(save_path_type(&[0u8; SAVE_PATH_TYPE_OFFSET]), 0);
       
        assert_eq!(save_path_type(&[0u8; LEN]), 0);
    }
}
