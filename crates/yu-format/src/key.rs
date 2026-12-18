pub const DEFAULT_KEY_U32: u32 = 0x96ac_6fd3;

pub const DEFAULT_KEY_BYTES: [u8; 4] = DEFAULT_KEY_U32.to_le_bytes();

pub const SCRIPT_KEY: [u8; 4] = [0x78, 0x1b, 0x73, 0x30];

#[must_use]
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

pub fn xor_segment(seg: &mut [u8], key: &[u8; 4]) {
    for (i, b) in seg.iter_mut().enumerate() {
        *b ^= key[i & 3];
    }
}
