pub fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65_521;
    const CHUNK: usize = 5_552;

    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(CHUNK) {
        for &byte in chunk {
            a += u32::from(byte);
            b += a;
        }
        a %= MOD;
        b %= MOD;
    }
    (b << 16) | a
}

pub fn crc32(data: &[u8]) -> u32 {
    yu_format::key::crc32(data)
}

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
        table.swap(a as usize, b as usize);
        j += 1;
    }
    table
}
