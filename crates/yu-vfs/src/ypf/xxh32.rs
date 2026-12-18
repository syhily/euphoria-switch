pub fn xxh32(data: &[u8], seed: u32) -> u32 {
    xxh32_xor(data, 0, seed)
}

pub(super) fn xxh32_xor(data: &[u8], key: u8, seed: u32) -> u32 {
    const P1: u32 = 0x9e37_79b1;
    const P2: u32 = 0x85eb_ca77;
    const P3: u32 = 0xc2b2_ae3d;
    const P4: u32 = 0x27d4_eb2f;
    const P5: u32 = 0x1656_67b1;

    let read = |at: usize| -> u32 {
        u32::from_le_bytes([
            data[at] ^ key,
            data[at + 1] ^ key,
            data[at + 2] ^ key,
            data[at + 3] ^ key,
        ])
    };

    let len = data.len();
    let mut at = 0usize;
    let mut h: u32;
    if len >= 16 {
        let mut v1 = seed.wrapping_add(P1).wrapping_add(P2);
        let mut v2 = seed.wrapping_add(P2);
        let mut v3 = seed;
        let mut v4 = seed.wrapping_sub(P1);
        while at <= len - 16 {
            v1 = v1
                .wrapping_add(read(at).wrapping_mul(P2))
                .rotate_left(13)
                .wrapping_mul(P1);
            at += 4;
            v2 = v2
                .wrapping_add(read(at).wrapping_mul(P2))
                .rotate_left(13)
                .wrapping_mul(P1);
            at += 4;
            v3 = v3
                .wrapping_add(read(at).wrapping_mul(P2))
                .rotate_left(13)
                .wrapping_mul(P1);
            at += 4;
            v4 = v4
                .wrapping_add(read(at).wrapping_mul(P2))
                .rotate_left(13)
                .wrapping_mul(P1);
            at += 4;
        }
        h = v1
            .rotate_left(1)
            .wrapping_add(v2.rotate_left(7))
            .wrapping_add(v3.rotate_left(12))
            .wrapping_add(v4.rotate_left(18));
    } else {
        h = seed.wrapping_add(P5);
    }
    h = h.wrapping_add(len as u32);
    while at + 4 <= len {
        h = h
            .wrapping_add(read(at).wrapping_mul(P3))
            .rotate_left(17)
            .wrapping_mul(P4);
        at += 4;
    }
    while at < len {
        h = h
            .wrapping_add(u32::from(data[at] ^ key).wrapping_mul(P5))
            .rotate_left(11)
            .wrapping_mul(P1);
        at += 1;
    }
    h ^= h >> 15;
    h = h.wrapping_mul(P2);
    h ^= h >> 13;
    h = h.wrapping_mul(P3);
    h ^= h >> 16;
    h
}
