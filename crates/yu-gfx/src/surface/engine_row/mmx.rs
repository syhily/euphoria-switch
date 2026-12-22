#[inline]
pub(super) fn u32_le(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Mm(pub(super) u64);

#[inline(always)]
pub(super) fn pack_lanes(w: [u16; 4]) -> u64 {
    u64::from(w[0]) | (u64::from(w[1]) << 16) | (u64::from(w[2]) << 32) | (u64::from(w[3]) << 48)
}

#[inline(always)]
pub(super) fn word(v: u64, i: u32) -> u32 {
    ((v >> (i * 16)) & 0xffff) as u32
}

impl Mm {
    pub(super) fn zero() -> Self {
        Self(0)
    }
    pub(super) fn from_u32(v: u32) -> Self {
        Self(u64::from(v))
    }
    pub(super) fn from_u64(v: u64) -> Self {
        Self(v)
    }
    pub(super) fn from_slice8(b: &[u8]) -> Self {
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(&b[..8]);
        Self(u64::from_le_bytes(bytes))
    }
    pub(super) fn as_u64(&self) -> u64 {
        self.0
    }
    pub(super) fn words(&self) -> [u16; 4] {
        [
            word(self.0, 0) as u16,
            word(self.0, 1) as u16,
            word(self.0, 2) as u16,
            word(self.0, 3) as u16,
        ]
    }
    pub(super) fn set_words(&mut self, w: [u16; 4]) {
        self.0 = pack_lanes(w);
    }
}

#[inline(always)]
pub(super) fn unpacklbw(a: Mm, b: Mm) -> Mm {
    let (a, b) = (a.0, b.0);
    Mm((a & 0xff)
        | ((b & 0xff) << 8)
        | ((a & 0xff00) << 8)
        | ((b & 0xff00) << 16)
        | ((a & 0xff_0000) << 16)
        | ((b & 0xff_0000) << 24)
        | ((a & 0xff00_0000) << 24)
        | ((b & 0xff00_0000) << 32))
}

#[inline(always)]
pub(super) fn punpckldq(a: Mm) -> Mm {
    Mm((a.0 & 0xffff_ffff) | ((a.0 & 0xffff_ffff) << 32))
}

#[inline(always)]
pub(super) fn pshufw(m: Mm, imm: u8) -> Mm {
    let imm = u32::from(imm);
    Mm(pack_lanes([
        word(m.0, imm & 3) as u16,
        word(m.0, (imm >> 2) & 3) as u16,
        word(m.0, (imm >> 4) & 3) as u16,
        word(m.0, (imm >> 6) & 3) as u16,
    ]))
}

#[inline(always)]
pub(super) fn pmulhuw(a: Mm, b: Mm) -> Mm {
    Mm(pack_lanes([
        ((word(a.0, 0) * word(b.0, 0)) >> 16) as u16,
        ((word(a.0, 1) * word(b.0, 1)) >> 16) as u16,
        ((word(a.0, 2) * word(b.0, 2)) >> 16) as u16,
        ((word(a.0, 3) * word(b.0, 3)) >> 16) as u16,
    ]))
}

#[inline(always)]
pub(super) fn pmullw(a: Mm, b: Mm) -> Mm {
    Mm(pack_lanes([
        ((word(a.0, 0) * word(b.0, 0)) & 0xffff) as u16,
        ((word(a.0, 1) * word(b.0, 1)) & 0xffff) as u16,
        ((word(a.0, 2) * word(b.0, 2)) & 0xffff) as u16,
        ((word(a.0, 3) * word(b.0, 3)) & 0xffff) as u16,
    ]))
}

#[inline(always)]
pub(super) fn pmulhw(a: Mm, b: Mm) -> Mm {
    Mm(pack_lanes([
        (((word(a.0, 0) as i16 as i32) * (word(b.0, 0) as i16 as i32)) >> 16) as u16,
        (((word(a.0, 1) as i16 as i32) * (word(b.0, 1) as i16 as i32)) >> 16) as u16,
        (((word(a.0, 2) as i16 as i32) * (word(b.0, 2) as i16 as i32)) >> 16) as u16,
        (((word(a.0, 3) as i16 as i32) * (word(b.0, 3) as i16 as i32)) >> 16) as u16,
    ]))
}

#[inline(always)]
pub(super) fn psrlw(a: Mm, n: u16) -> Mm {
    Mm(pack_lanes([
        (word(a.0, 0) >> n) as u16,
        (word(a.0, 1) >> n) as u16,
        (word(a.0, 2) >> n) as u16,
        (word(a.0, 3) >> n) as u16,
    ]))
}

#[inline(always)]
pub(super) fn psllq(a: Mm, n: u32) -> Mm {
    Mm(a.0 << n)
}

#[inline(always)]
pub(super) fn psubw(a: Mm, b: Mm) -> Mm {
    Mm(pack_lanes([
        (word(a.0, 0).wrapping_sub(word(b.0, 0))) as u16,
        (word(a.0, 1).wrapping_sub(word(b.0, 1))) as u16,
        (word(a.0, 2).wrapping_sub(word(b.0, 2))) as u16,
        (word(a.0, 3).wrapping_sub(word(b.0, 3))) as u16,
    ]))
}

#[inline(always)]
pub(super) fn paddw(a: Mm, b: Mm) -> Mm {
    Mm(pack_lanes([
        (word(a.0, 0).wrapping_add(word(b.0, 0))) as u16,
        (word(a.0, 1).wrapping_add(word(b.0, 1))) as u16,
        (word(a.0, 2).wrapping_add(word(b.0, 2))) as u16,
        (word(a.0, 3).wrapping_add(word(b.0, 3))) as u16,
    ]))
}

#[inline(always)]
pub(super) fn paddusw(a: Mm, b: Mm) -> Mm {
    Mm(pack_lanes([
        (word(a.0, 0) + word(b.0, 0)).min(65535) as u16,
        (word(a.0, 1) + word(b.0, 1)).min(65535) as u16,
        (word(a.0, 2) + word(b.0, 2)).min(65535) as u16,
        (word(a.0, 3) + word(b.0, 3)).min(65535) as u16,
    ]))
}

#[inline(always)]
pub(super) fn psubusw(a: Mm, b: Mm) -> Mm {
    Mm(pack_lanes([
        word(a.0, 0).saturating_sub(word(b.0, 0)) as u16,
        word(a.0, 1).saturating_sub(word(b.0, 1)) as u16,
        word(a.0, 2).saturating_sub(word(b.0, 2)) as u16,
        word(a.0, 3).saturating_sub(word(b.0, 3)) as u16,
    ]))
}

#[inline(always)]
pub(super) fn paddusb(a: Mm, b: Mm) -> Mm {
    let mut r = 0u64;
    let mut i = 0;
    while i < 8 {
        let s = (((a.0 >> (i * 8)) & 0xff) + ((b.0 >> (i * 8)) & 0xff)).min(255) as u8;
        r |= u64::from(s) << (i * 8);
        i += 1;
    }
    Mm(r)
}

#[inline(always)]
pub(super) fn psubusb(a: Mm, b: Mm) -> Mm {
    let mut r = 0u64;
    let mut i = 0;
    while i < 8 {
        let s = ((a.0 >> (i * 8)) & 0xff).saturating_sub((b.0 >> (i * 8)) & 0xff) as u8;
        r |= u64::from(s) << (i * 8);
        i += 1;
    }
    Mm(r)
}

#[inline(always)]
pub(super) fn pavgb(a: Mm, b: Mm) -> Mm {
    let mut r = 0u64;
    let mut i = 0;
    while i < 8 {
        let s = (((a.0 >> (i * 8)) & 0xff) + ((b.0 >> (i * 8)) & 0xff) + 1) >> 1;
        r |= (s & 0xff) << (i * 8);
        i += 1;
    }
    Mm(r)
}

#[inline(always)]
pub(super) fn pxor(a: Mm, b: Mm) -> Mm {
    Mm(a.0 ^ b.0)
}

#[inline(always)]
pub(super) fn packuswb(a: Mm, b: Mm) -> Mm {
    let pack = |w: u64| -> u32 {
        let mut out = 0u32;
        for i in 0..4 {
            let s = ((w >> (i * 16)) as u16) as i16;
            let v: u8 = if s < 0 {
                0
            } else if s > 255 {
                255
            } else {
                s as u8
            };
            out |= u32::from(v) << (i * 8);
        }
        out
    };
    Mm(u64::from(pack(a.0)) | (u64::from(pack(b.0)) << 32))
}
