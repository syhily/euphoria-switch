pub const DEFAULT_KEY_U32: u32 = 0x96AC_6FD3;

pub const DEFAULT_KEY_BYTES: [u8; 4] = DEFAULT_KEY_U32.to_le_bytes();

#[must_use]
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

pub fn xor_segment(seg: &mut [u8], key: &[u8; 4]) {
    for (i, b) in seg.iter_mut().enumerate() {
        *b ^= key[i & 3];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_key_is_crc32_of_yu_ris() {
        assert_eq!(crc32(b"Yu-ris"), 0xD36F_AC96);
       
        assert_eq!(DEFAULT_KEY_U32.to_le_bytes(), [0xD3, 0x6F, 0xAC, 0x96]);
        assert_eq!(DEFAULT_KEY_BYTES, [0xD3, 0x6F, 0xAC, 0x96]);
       
        assert_eq!(DEFAULT_KEY_U32.swap_bytes(), crc32(b"Yu-ris"));
    }

    #[test]
    fn xor_is_involutive_and_restarts_per_segment() {
        let key = DEFAULT_KEY_BYTES;
        let mut a = [0x00u8, 0x01, 0x02, 0x03, 0x04, 0x05];
        let orig = a;
        xor_segment(&mut a, &key);
        assert_ne!(a, orig);
        xor_segment(&mut a, &key);
        assert_eq!(a, orig);
       
        let mut one = [0xFF];
        xor_segment(&mut one, &key);
        assert_eq!(one[0], 0xFF ^ key[0]);
    }
}
