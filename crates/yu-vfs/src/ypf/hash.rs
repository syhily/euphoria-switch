use crate::ypf::CRC32_TABLE;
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

pub(super) fn adler32_xor(data: &[u8], key: u8) -> u32 {
    const MOD: u32 = 65_521;
    const CHUNK: usize = 5_552;
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(CHUNK) {
        for &byte in chunk {
            a += u32::from(byte ^ key);
            b += a;
        }
        a %= MOD;
        b %= MOD;
    }
    (b << 16) | a
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in data {
        crc = CRC32_TABLE[((crc ^ u32::from(byte)) & 0xff) as usize] ^ (crc >> 8);
    }
    !crc
}

pub(super) fn crc32_xor(data: &[u8], key: u8) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &byte in data {
        crc = CRC32_TABLE[((crc ^ u32::from(byte ^ key)) & 0xff) as usize] ^ (crc >> 8);
    }
    !crc
}

pub fn murmur2(data: &[u8], seed: u32) -> u32 {
    murmur2_xor(data, 0, seed)
}

pub fn murmur2_xor(data: &[u8], key: u8, seed: u32) -> u32 {
    const M: u32 = 0x5bd1_e995;
    const R: u32 = 24;

    let mut h: u32 = seed ^ (data.len() as u32);
    let mut chunks = data.chunks_exact(4);
    for chunk in &mut chunks {
        let mut k = u32::from_le_bytes([chunk[0] ^ key, chunk[1] ^ key, chunk[2] ^ key, chunk[3] ^ key]);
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
