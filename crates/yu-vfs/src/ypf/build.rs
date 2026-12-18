pub(super) const fn build_table<const N: usize>(swaps: &[(u8, u8); N]) -> [u8; 256] {
    let mut table = [0u8; 256];
    let mut i = 0;
    while i < 256 {
        table[i] = i as u8;
        i += 1;
    }
    let mut j = 0;
    while j < N {
        let (a, b) = swaps[j];
        let tmp = table[a as usize];
        table[a as usize] = table[b as usize];
        table[b as usize] = tmp;
        j += 1;
    }
    table
}

pub(super) const fn build_crc32_table() -> [u32; 256] {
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
