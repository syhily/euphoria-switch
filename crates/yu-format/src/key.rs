pub const DEFAULT_KEY_U32: u32 = 0x96ac_6fd3;

pub const DEFAULT_KEY_BYTES: [u8; 4] = DEFAULT_KEY_U32.to_le_bytes();

pub const SCRIPT_KEY: [u8; 4] = [0x78, 0x1b, 0x73, 0x30];

const CRC32_TABLE: [u32; 256] = build_crc32_table();

const fn build_crc32_table() -> [u32; 256] {
    let mut table = [0u32; 256];
    let mut i = 0usize;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
}

#[must_use]
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &b in data {
        crc = (crc >> 8) ^ CRC32_TABLE[((crc ^ u32::from(b)) & 0xff) as usize];
    }
    !crc
}

pub fn xor_segment(seg: &mut [u8], key: &[u8; 4]) {
    for (i, b) in seg.iter_mut().enumerate() {
        *b ^= key[i & 3];
    }
}
