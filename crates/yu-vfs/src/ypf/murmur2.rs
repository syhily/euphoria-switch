pub fn murmur2(data: &[u8], seed: u32) -> u32 {
    murmur2_xor(data, 0, seed)
}

pub fn murmur2_xor(data: &[u8], key: u8, seed: u32) -> u32 {
    const M: u32 = 0x5bd1_e995;
    const R: u32 = 24;

    let mut h: u32 = seed ^ (data.len() as u32);
    let mut chunks = data.chunks_exact(4);
    for chunk in &mut chunks {
        let mut k = u32::from_le_bytes([
            chunk[0] ^ key,
            chunk[1] ^ key,
            chunk[2] ^ key,
            chunk[3] ^ key,
        ]);
        k = k.wrapping_mul(M);
        k ^= k >> R;
        k = k.wrapping_mul(M);
        h = h.wrapping_mul(M);
        h ^= k;
    }
    let rem = chunks.remainder();
    match rem.len() {
        3 => {
            h ^= (u32::from(rem[2] ^ key)) << 16;
            h ^= (u32::from(rem[1] ^ key)) << 8;
            h ^= u32::from(rem[0] ^ key);
            h = h.wrapping_mul(M);
        }
        2 => {
            h ^= (u32::from(rem[1] ^ key)) << 8;
            h ^= u32::from(rem[0] ^ key);
            h = h.wrapping_mul(M);
        }
        1 => {
            h ^= u32::from(rem[0] ^ key);
            h = h.wrapping_mul(M);
        }
        _ => {}
    }
    h ^= h >> 13;
    h = h.wrapping_mul(M);
    h ^= h >> 15;
    h
}
