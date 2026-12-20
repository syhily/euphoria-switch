use crate::surface::kernels::KernelBuild;

#[inline]
fn u32_le(b: &[u8]) -> u32 {
    u32::from_le_bytes([b[0], b[1], b[2], b[3]])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct MmxRowState {
    pub mm1: u64,
    pub mm3: u64,
}

#[derive(Clone, Copy, Debug)]
struct Mm(u64);

#[inline(always)]
fn pack_lanes(w: [u16; 4]) -> u64 {
    u64::from(w[0]) | (u64::from(w[1]) << 16) | (u64::from(w[2]) << 32) | (u64::from(w[3]) << 48)
}

#[inline(always)]
fn word(v: u64, i: u32) -> u32 {
    ((v >> (i * 16)) & 0xffff) as u32
}

impl Mm {
    fn zero() -> Self {
        Self(0)
    }
    fn from_u32(v: u32) -> Self {
        Self(u64::from(v))
    }
    fn from_u64(v: u64) -> Self {
        Self(v)
    }
    fn from_slice8(b: &[u8]) -> Self {
        Self(u64::from_le_bytes(b[..8].try_into().unwrap()))
    }
    fn as_u64(&self) -> u64 {
        self.0
    }
    fn words(&self) -> [u16; 4] {
        [
            word(self.0, 0) as u16,
            word(self.0, 1) as u16,
            word(self.0, 2) as u16,
            word(self.0, 3) as u16,
        ]
    }
    fn set_words(&mut self, w: [u16; 4]) {
        self.0 = pack_lanes(w);
    }
}

#[inline(always)]
fn unpacklbw(a: Mm, b: Mm) -> Mm {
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
fn punpckldq(a: Mm) -> Mm {
    Mm((a.0 & 0xffff_ffff) | ((a.0 & 0xffff_ffff) << 32))
}

#[inline(always)]
fn pshufw(m: Mm, imm: u8) -> Mm {
    let imm = u32::from(imm);
    Mm(pack_lanes([
        word(m.0, imm & 3) as u16,
        word(m.0, (imm >> 2) & 3) as u16,
        word(m.0, (imm >> 4) & 3) as u16,
        word(m.0, (imm >> 6) & 3) as u16,
    ]))
}

#[inline(always)]
fn pmulhuw(a: Mm, b: Mm) -> Mm {
    Mm(pack_lanes([
        ((word(a.0, 0) * word(b.0, 0)) >> 16) as u16,
        ((word(a.0, 1) * word(b.0, 1)) >> 16) as u16,
        ((word(a.0, 2) * word(b.0, 2)) >> 16) as u16,
        ((word(a.0, 3) * word(b.0, 3)) >> 16) as u16,
    ]))
}

#[inline(always)]
fn pmullw(a: Mm, b: Mm) -> Mm {
    Mm(pack_lanes([
        ((word(a.0, 0) * word(b.0, 0)) & 0xffff) as u16,
        ((word(a.0, 1) * word(b.0, 1)) & 0xffff) as u16,
        ((word(a.0, 2) * word(b.0, 2)) & 0xffff) as u16,
        ((word(a.0, 3) * word(b.0, 3)) & 0xffff) as u16,
    ]))
}

#[inline(always)]
fn pmulhw(a: Mm, b: Mm) -> Mm {
    Mm(pack_lanes([
        (((word(a.0, 0) as i16 as i32) * (word(b.0, 0) as i16 as i32)) >> 16) as u16,
        (((word(a.0, 1) as i16 as i32) * (word(b.0, 1) as i16 as i32)) >> 16) as u16,
        (((word(a.0, 2) as i16 as i32) * (word(b.0, 2) as i16 as i32)) >> 16) as u16,
        (((word(a.0, 3) as i16 as i32) * (word(b.0, 3) as i16 as i32)) >> 16) as u16,
    ]))
}

#[inline(always)]
fn psrlw(a: Mm, n: u16) -> Mm {
    Mm(pack_lanes([
        (word(a.0, 0) >> n) as u16,
        (word(a.0, 1) >> n) as u16,
        (word(a.0, 2) >> n) as u16,
        (word(a.0, 3) >> n) as u16,
    ]))
}

#[inline(always)]
fn psllq(a: Mm, n: u32) -> Mm {
    Mm(a.0 << n)
}

#[inline(always)]
fn psubw(a: Mm, b: Mm) -> Mm {
    Mm(pack_lanes([
        (word(a.0, 0).wrapping_sub(word(b.0, 0))) as u16,
        (word(a.0, 1).wrapping_sub(word(b.0, 1))) as u16,
        (word(a.0, 2).wrapping_sub(word(b.0, 2))) as u16,
        (word(a.0, 3).wrapping_sub(word(b.0, 3))) as u16,
    ]))
}

#[inline(always)]
fn paddw(a: Mm, b: Mm) -> Mm {
    Mm(pack_lanes([
        (word(a.0, 0).wrapping_add(word(b.0, 0))) as u16,
        (word(a.0, 1).wrapping_add(word(b.0, 1))) as u16,
        (word(a.0, 2).wrapping_add(word(b.0, 2))) as u16,
        (word(a.0, 3).wrapping_add(word(b.0, 3))) as u16,
    ]))
}

#[inline(always)]
fn paddusw(a: Mm, b: Mm) -> Mm {
    Mm(pack_lanes([
        (word(a.0, 0) + word(b.0, 0)).min(65535) as u16,
        (word(a.0, 1) + word(b.0, 1)).min(65535) as u16,
        (word(a.0, 2) + word(b.0, 2)).min(65535) as u16,
        (word(a.0, 3) + word(b.0, 3)).min(65535) as u16,
    ]))
}

#[inline(always)]
fn psubusw(a: Mm, b: Mm) -> Mm {
    Mm(pack_lanes([
        word(a.0, 0).saturating_sub(word(b.0, 0)) as u16,
        word(a.0, 1).saturating_sub(word(b.0, 1)) as u16,
        word(a.0, 2).saturating_sub(word(b.0, 2)) as u16,
        word(a.0, 3).saturating_sub(word(b.0, 3)) as u16,
    ]))
}

#[inline(always)]
fn paddusb(a: Mm, b: Mm) -> Mm {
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
fn psubusb(a: Mm, b: Mm) -> Mm {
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
fn pavgb(a: Mm, b: Mm) -> Mm {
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
fn pxor(a: Mm, b: Mm) -> Mm {
    Mm(a.0 ^ b.0)
}

#[inline(always)]
fn packuswb(a: Mm, b: Mm) -> Mm {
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

#[inline]
fn sar8(v: i32) -> i32 {
    v >> 8
}

#[inline]
fn lerp_byte(d: u8, s: u8, eff: i32) -> u8 {
    (i32::from(d) + sar8((i32::from(s) - i32::from(d)) * eff)).to_le_bytes()[0]
}

const BLEND_MODE_TABLES: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../reverse/evidence/cpu_blend_mode_tables.bin"
));

#[inline]
pub fn engine_table_t(mode: u8, d: u8, s: u8) -> u8 {
    match mode {
        0 => s,
        1 => (u32::from(d) + u32::from(s)).min(255) as u8,
        2 => s.saturating_sub(d),
        3..=18 => {
            let table_index = usize::from(mode - 3) * 65536 + (usize::from(s) << 8) + usize::from(d);
            BLEND_MODE_TABLES[table_index]
        }
        _ => s,
    }
}

fn table_t(mode: u8, d: i32, s: i32) -> i32 {
    i32::from(engine_table_t(mode, d as u8, s as u8))
}

#[inline]
fn blend_scalar_t_byte(d: u8, s: u8, eff: i32, mode: u8) -> u8 {
    let t = table_t(mode, i32::from(d), i32::from(s));
    (i32::from(d) + sar8((t - i32::from(d)) * eff)).to_le_bytes()[0]
}

fn k_normal_op_a_lt256(dst: &mut [u8], src: &[u8], a: i32, ptr_off: usize) {
    let mut pos = 0usize;
    let mut ptr = ptr_off & 7;
    let mut rem = dst.len();
    while ptr != 0 && rem > 0 {
        dst[pos] = lerp_byte(dst[pos], src[pos], a);
        ptr = (ptr + 1) & 7;
        pos += 1;
        rem -= 1;
    }
    let qwords = rem >> 3;
    let tail = rem & 7;
    for q in 0..qwords {
        let p = pos + q * 8;
        if a < 128 {
            let ecx = (((a as u32) << 16).wrapping_add(a as u32)) << 8;
            let mm6 = punpckldq(Mm::from_u32(ecx));
            let mut mm0 = unpacklbw(Mm::from_u32(u32_le(&dst[p..])), Mm::zero());
            let mut mm2 = unpacklbw(Mm::from_u32(u32_le(&dst[p + 4..])), Mm::zero());
            let mut mm1 = unpacklbw(Mm::from_u32(u32_le(&src[p..])), Mm::zero());
            let mut mm3 = unpacklbw(Mm::from_u32(u32_le(&src[p + 4..])), Mm::zero());
            mm1 = psubw(mm1, mm0);
            mm1 = pmulhw(mm1, mm6);
            mm3 = psubw(mm3, mm2);
            mm3 = pmulhw(mm3, mm6);
            mm0 = paddw(mm0, mm1);
            mm2 = paddw(mm2, mm3);
            dst[p..p + 8].copy_from_slice(&packuswb(mm0, mm2).as_u64().to_le_bytes());
        } else if a == 128 {
            let r = pavgb(Mm::from_slice8(&dst[p..]), Mm::from_slice8(&src[p..]))
                .as_u64()
                .to_le_bytes();
            dst[p..p + 8].copy_from_slice(&r);
        } else {
            let ebx = (256i32 - a) as u32;
            let ecx = ((ebx << 16).wrapping_add(ebx)) << 8;
            let mm6 = punpckldq(Mm::from_u32(ecx));
            let mut mm0 = unpacklbw(Mm::from_u32(u32_le(&dst[p..])), Mm::zero());
            let mut mm2 = unpacklbw(Mm::from_u32(u32_le(&dst[p + 4..])), Mm::zero());
            let mut mm1 = unpacklbw(Mm::from_u32(u32_le(&src[p..])), Mm::zero());
            let mut mm3 = unpacklbw(Mm::from_u32(u32_le(&src[p + 4..])), Mm::zero());
            mm0 = psubw(mm0, mm1);
            mm0 = pmulhw(mm0, mm6);
            mm2 = psubw(mm2, mm3);
            mm2 = pmulhw(mm2, mm6);
            mm1 = paddw(mm1, mm0);
            mm3 = paddw(mm3, mm2);
            dst[p..p + 8].copy_from_slice(&packuswb(mm1, mm3).as_u64().to_le_bytes());
        }
    }
    let p = pos + qwords * 8;
    for i in p..p + tail {
        dst[i] = lerp_byte(dst[i], src[i], a);
    }
}

fn k_normal_px_a_lt256(dst: &mut [u8], src: &[u8], a: i32, ptr_off: usize, game: bool) {
    let mut pos = 0usize;
    let mut ptr = ptr_off & 7;
    let mut rem = dst.len() as i32;
    while (ptr & 7) != 0 && rem > 0 {
        let eff = (((i32::from(src[pos + 3]) * a) >> 8) & 0xff) + 1;
        for c in 0..3 {
            dst[pos + c] = lerp_byte(dst[pos + c], src[pos + c], eff);
        }
        ptr = (ptr + 4) & 0xff;
        pos += 4;
        rem -= 4;
    }
    let qwords = (rem >> 3).max(0) as usize;
    let tail = (rem & 7) as usize;
    if game {
        let v = (((a as u32) << 16).wrapping_add(a as u32)) << 8;
        let mm6 = punpckldq(Mm::from_u32(v));
        let mm4 = punpckldq(Mm::from_u32(0x00010001));
        let mm5 = punpckldq(Mm::from_u32(0x00ff00ff));
        for q in 0..qwords {
            let p = pos + q * 8;
            let mut mm1 = unpacklbw(Mm::from_u32(u32_le(&src[p..])), Mm::zero());
            let mut mm2 = pshufw(mm1, 0xff);
            mm2 = pmulhuw(mm2, mm6);
            mm1 = psllq(mm1, 8);
            let mut mm3 = mm2;
            mm3 = paddusw(mm3, mm4);
            mm1 = pmulhuw(mm1, mm3);
            let mut mm0 = unpacklbw(Mm::from_u32(u32_le(&dst[p..])), Mm::zero());
            mm0 = psllq(mm0, 8);
            mm2 = pxor(mm2, mm5);
            mm2 = paddusw(mm2, mm4);
            mm0 = pmulhuw(mm0, mm2);
            mm0 = paddusb(mm0, mm1);
            let mut n1 = unpacklbw(Mm::from_u32(u32_le(&src[p + 4..])), Mm::zero());
            let mut n2 = pshufw(n1, 0xff);
            n2 = pmulhuw(n2, mm6);
            n1 = psllq(n1, 8);
            let mut n3 = n2;
            n3 = paddusw(n3, mm4);
            n1 = pmulhuw(n1, n3);
            n2 = pxor(n2, mm5);
            n2 = paddusw(n2, mm4);
            let mut m3 = unpacklbw(Mm::from_u32(u32_le(&dst[p + 4..])), Mm::zero());
            m3 = psllq(m3, 8);
            m3 = pmulhuw(m3, n2);
            m3 = paddusb(m3, n1);
            dst[p..p + 8].copy_from_slice(&packuswb(mm0, m3).as_u64().to_le_bytes());
        }
    } else {
        let v = (((a as u32) << 16).wrapping_add(a as u32)) << 8;
        let mm6 = punpckldq(Mm::from_u32(v));
        let mm5 = punpckldq(Mm::from_u32(0x00ff00ff));
        for q in 0..qwords {
            let p = pos + q * 8;
            let mut mm1 = unpacklbw(Mm::from_u32(u32_le(&src[p..])), Mm::zero());
            let mut mm2 = pshufw(mm1, 0xff);
            mm2 = pmulhuw(mm2, mm6);
            let mut mm0 = unpacklbw(Mm::from_u32(u32_le(&dst[p..])), Mm::zero());
            mm1 = psllq(mm1, 8);
            mm1 = pmulhuw(mm1, mm2);
            mm0 = psllq(mm0, 8);
            mm2 = pxor(mm2, mm5);
            mm0 = pmulhuw(mm0, mm2);
            mm0 = paddusb(mm0, mm1);
            let mut n4 = unpacklbw(Mm::from_u32(u32_le(&src[p + 4..])), Mm::zero());
            let mut m3 = unpacklbw(Mm::from_u32(u32_le(&dst[p + 4..])), Mm::zero());
            let mut m1b = pshufw(n4, 0xff);
            m1b = pmulhuw(m1b, mm6);
            n4 = psllq(n4, 8);
            n4 = pmulhuw(n4, m1b);
            m3 = psllq(m3, 8);
            m1b = pxor(m1b, mm5);
            m3 = pmulhuw(m3, m1b);
            m3 = paddusb(m3, n4);
            dst[p..p + 8].copy_from_slice(&packuswb(mm0, m3).as_u64().to_le_bytes());
        }
    }
    if tail != 0 {
        let idx0 = pos + qwords * 8;
        let sa = i32::from(src[idx0 + 3]);
        let esi = ((((sa * a) >> 8) & 0xff) + 1) & 0xff;
        for c in 0..3 {
            dst[idx0 + c] = lerp_byte(dst[idx0 + c], src[idx0 + c], esi);
        }
    }
}

fn k_normal_px_a_ge256_sdk(dst: &mut [u8], src: &[u8], ptr_off: usize) {
    let mut pos = 0usize;
    let mut ptr = ptr_off & 7;
    let mut rem = dst.len() as i32;
    while (ptr & 7) != 0 && rem > 0 {
        let eff = i32::from(src[pos + 3]) + 1;
        for c in 0..3 {
            dst[pos + c] = lerp_byte(dst[pos + c], src[pos + c], eff);
        }
        ptr += 4;
        pos += 4;
        rem -= 4;
    }
    let qwords = (rem >> 3).max(0) as usize;
    let tail = (rem & 7) as usize;
    let mm6 = punpckldq(Mm::from_u32(0xff00ff00));
    for q in 0..qwords {
        let p = pos + q * 8;
        let raw_s0 = Mm::from_u32(u32_le(&src[p..]));
        let mut mm2 = pshufw(raw_s0, 0x55);
        let mut mm1 = unpacklbw(raw_s0, Mm::zero());
        mm1 = pmulhuw(mm1, mm2);
        let raw_s1 = Mm::from_u32(u32_le(&src[p + 4..]));
        let mut mm3_raw = raw_s1;
        let mut mm0 = unpacklbw(Mm::from_u32(u32_le(&dst[p..])), Mm::zero());
        mm2 = pxor(mm2, mm6);
        mm0 = pmulhuw(mm0, mm2);
        let mut mm2b = pshufw(raw_s1, 0x55);
        mm3_raw = unpacklbw(mm3_raw, Mm::zero());
        let mut mm3 = mm3_raw;
        mm3 = pmulhuw(mm3, mm2b);
        let mut mm5 = unpacklbw(Mm::from_u32(u32_le(&dst[p + 4..])), Mm::zero());
        mm2b = pxor(mm2b, mm6);
        mm5 = pmulhuw(mm5, mm2b);
        mm0 = paddusb(mm0, mm1);
        mm5 = paddusb(mm5, mm3);
        dst[p..p + 8].copy_from_slice(&packuswb(mm0, mm5).as_u64().to_le_bytes());
    }
    if tail != 0 {
        let idx0 = pos + qwords * 8;
        let sa = i32::from(src[idx0 + 3]) + 1;
        for c in 0..3 {
            dst[idx0 + c] = lerp_byte(dst[idx0 + c], src[idx0 + c], sa);
        }
    }
}

fn k_normal_px_a_ge256_game(dst: &mut [u8], src: &[u8], ptr_off: usize, mm3_bits: &mut u64) {
    let mut pos = 0usize;
    let mut ptr = ptr_off & 7;
    let mut rem = dst.len() as i32;
    while (ptr & 7) != 0 && rem > 0 {
        let eff = i32::from(src[pos + 3]) + 1;
        for c in 0..3 {
            dst[pos + c] = lerp_byte(dst[pos + c], src[pos + c], eff);
        }
        ptr += 4;
        pos += 4;
        rem -= 4;
    }
    let qwords = (rem >> 3).max(0) as usize;
    let tail = (rem & 7) as usize;
    let mm5 = punpckldq(Mm::from_u32(0x00010001));
    let mm6 = punpckldq(Mm::from_u32(0x01010101));
    let mut mm3 = Mm::from_u64(*mm3_bits);
    for q in 0..qwords {
        let p = pos + q * 8;
        let mm4 = Mm::zero();
        let mut mm1 = unpacklbw(Mm::from_u32(u32_le(&src[p..])), mm4);
        let mut mm2 = pshufw(mm1, 0xff);
        mm1 = psllq(mm1, 8);
        mm2 = paddusw(mm2, mm5);
        mm1 = pmulhuw(mm1, mm2);
        mm3 = unpacklbw(mm3, Mm::from_u32(u32_le(&dst[p..])));
        let mm7 = psubusw(mm6, mm2);
        mm3 = pmulhuw(mm3, mm7);
        mm1 = paddusb(mm1, mm3);
        let mut m7 = unpacklbw(Mm::from_u32(u32_le(&src[p + 4..])), mm4);
        let mut m2b = pshufw(m7, 0xff);
        m7 = psllq(m7, 8);
        m2b = paddusw(m2b, mm5);
        m7 = pmulhuw(m7, m2b);
        mm3 = unpacklbw(mm3, Mm::from_u32(u32_le(&dst[p + 4..])));
        let m4b = psubusw(mm6, m2b);
        mm3 = pmulhuw(mm3, m4b);
        m7 = paddusb(m7, mm3);
        dst[p..p + 8].copy_from_slice(&packuswb(mm1, m7).as_u64().to_le_bytes());
    }
    *mm3_bits = mm3.as_u64();
    if tail != 0 {
        let idx0 = pos + qwords * 8;
        let sa = i32::from(src[idx0 + 3]) + 1;
        for c in 0..3 {
            dst[idx0 + c] = lerp_byte(dst[idx0 + c], src[idx0 + c], sa);
        }
    }
}

fn k_copy_row(dst: &mut [u8], src: &[u8]) {
    dst.copy_from_slice(src);
}

fn k_add_401124(dst: &mut [u8], src: &[u8], a: i32) {
    let qwords = dst.len() >> 3;
    let tail = dst.len() & 7;
    let v = ((a as u32) << 16).wrapping_add(a as u32);
    let mm6 = punpckldq(Mm::from_u32(v));
    for q in 0..qwords {
        let p = q * 8;
        let mm0 = Mm::from_slice8(&dst[p..]);
        let mut mm1 = unpacklbw(Mm::from_u32(u32_le(&src[p..])), Mm::zero());
        let mut mm2 = unpacklbw(Mm::from_u32(u32_le(&src[p + 4..])), Mm::zero());
        mm1 = pmullw(mm1, mm6);
        mm2 = pmullw(mm2, mm6);
        mm1 = psrlw(mm1, 8);
        mm2 = psrlw(mm2, 8);
        let packed = packuswb(mm1, mm2);
        dst[p..p + 8].copy_from_slice(&paddusb(mm0, packed).as_u64().to_le_bytes());
    }
    let p = qwords * 8;
    for i in p..p + tail {
        dst[i] = blend_scalar_t_byte(dst[i], src[i], a, 1);
    }
}

fn k_add_4011e4(dst: &mut [u8], src: &[u8], ptr_off: usize) {
    let mut pos = 0usize;
    let mut ptr = ptr_off & 7;
    let mut rem = dst.len();
    while (ptr & 7) != 0 && rem > 0 {
        dst[pos] = blend_scalar_t_byte(dst[pos], src[pos], 256, 1);
        ptr = (ptr + 1) & 7;
        pos += 1;
        rem -= 1;
    }
    let qwords = rem >> 3;
    let tail = rem & 7;
    for q in 0..qwords {
        let p = pos + q * 8;
        let r = paddusb(Mm::from_slice8(&dst[p..]), Mm::from_slice8(&src[p..]))
            .as_u64()
            .to_le_bytes();
        dst[p..p + 8].copy_from_slice(&r);
    }
    let p = pos + qwords * 8;
    for i in p..p + tail {
        dst[i] = blend_scalar_t_byte(dst[i], src[i], 256, 1);
    }
}

fn k_sub_414cc4(dst: &mut [u8], src: &[u8], a: i32) {
    for i in 0..dst.len() {
        dst[i] = blend_scalar_t_byte(dst[i], src[i], a, 2);
    }
}

fn k_sub_4029d0(dst: &mut [u8], src: &[u8]) {
    let qwords = dst.len() >> 3;
    let tail = dst.len() & 7;
    for q in 0..qwords {
        let p = q * 8;
        let r = psubusb(Mm::from_slice8(&src[p..]), Mm::from_slice8(&dst[p..]))
            .as_u64()
            .to_le_bytes();
        dst[p..p + 8].copy_from_slice(&r);
    }
    let p = qwords * 8;
    for i in p..p + tail {
        dst[i] = table_t(2, i32::from(dst[i]), i32::from(src[i])) as u8;
    }
}

fn k_mul_4026a0(dst: &mut [u8], src: &[u8]) {
    let dwords = dst.len() >> 2;
    let tail = dst.len() & 3;
    let mm2 = punpckldq(Mm::from_u32(0x00010001));
    for d in 0..dwords {
        let p = d * 4;
        let mut mm1 = unpacklbw(Mm::from_u32(u32_le(&src[p..])), Mm::zero());
        mm1 = paddusw(mm1, mm2);
        let mut mm0 = unpacklbw(Mm::from_u32(u32_le(&dst[p..])), Mm::zero());
        mm0 = psllq(mm0, 8);
        mm0 = pmulhuw(mm0, mm1);
        let packed = packuswb(mm0, mm2).as_u64().to_le_bytes();
        dst[p..p + 4].copy_from_slice(&packed[..4]);
    }
    let p = dwords * 4;
    for i in p..p + tail {
        dst[i] = table_t(3, i32::from(dst[i]), i32::from(src[i])) as u8;
    }
}

fn k_px_scalar_table_row(dst: &mut [u8], src: &[u8], a: i32, mode: u8, full: bool, layer_scaled: bool) {
    for px in 0..dst.len() / 4 {
        let off = px * 4;
        let sa = i32::from(src[off + 3]);
        let eff = if full {
            sa + 1
        } else if layer_scaled {
            (sa * a + a) >> 8
        } else {
            a
        };
        for c in 0..3 {
            dst[off + c] = blend_scalar_t_byte(dst[off + c], src[off + c], eff, mode);
        }
    }
}

fn k_op_scalar_table_row(dst: &mut [u8], src: &[u8], a: i32, mode: u8, full: bool) {
    for i in 0..dst.len() {
        let eff = if full { 256 } else { a };
        dst[i] = blend_scalar_t_byte(dst[i], src[i], eff, mode);
    }
}

fn k_diff_415acc(dst: &mut [u8], src: &[u8], a: i32) {
    for i in 0..dst.len() {
        let d = i32::from(dst[i]);
        let s = i32::from(src[i]);
        let t = table_t(8, d, s) - d;
        let w = (t * a) / 256;
        dst[i] = (d + w).to_le_bytes()[0];
    }
}

fn k_linearburn_401b4c(dst: &mut [u8], src: &[u8]) {
    let qwords = dst.len() >> 3;
    let tail = dst.len() & 7;
    let mm6 = punpckldq(Mm::from_u32(0x00ff00ff));
    let mm7 = Mm::zero();
    for q in 0..qwords {
        let p = q * 8;
        let mut mm0 = unpacklbw(Mm::from_u32(u32_le(&dst[p..])), mm7);
        let mm1 = unpacklbw(Mm::from_u32(u32_le(&src[p..])), mm7);
        let mut mm2 = unpacklbw(Mm::from_u32(u32_le(&dst[p + 4..])), mm7);
        let mm3 = unpacklbw(Mm::from_u32(u32_le(&src[p + 4..])), mm7);
        mm0 = paddusw(mm0, mm1);
        mm0 = psubusw(mm0, mm6);
        mm2 = paddusw(mm2, mm3);
        mm2 = psubusw(mm2, mm6);
        dst[p..p + 8].copy_from_slice(&packuswb(mm0, mm2).as_u64().to_le_bytes());
    }
    let start = qwords * 8;
    for i in start..start + tail {
        dst[i] = engine_table_t(13, dst[i], src[i]);
    }
}

fn k_linearlight_401ccc(dst: &mut [u8], src: &[u8]) {
    let qwords = dst.len() >> 3;
    let tail = dst.len() & 7;
    let mm6 = Mm::from_u64(0x0100010001000100);
    let mm7 = Mm::zero();
    for q in 0..qwords {
        let p = q * 8;
        let mm0 = unpacklbw(Mm::from_u32(u32_le(&dst[p..])), mm7);
        let mm1 = unpacklbw(Mm::from_u32(u32_le(&src[p..])), mm7);
        let mut mm2 = unpacklbw(Mm::from_u32(u32_le(&dst[p + 4..])), mm7);
        let mm3 = unpacklbw(Mm::from_u32(u32_le(&src[p + 4..])), mm7);
        let out_lo = psubusw(paddusw(mm0, psllw_words(mm1, 1)), mm6);
        mm2 = paddusw(mm2, psllw_words(mm3, 1));
        mm2 = psubusw(mm2, mm6);
        dst[p..p + 8].copy_from_slice(&packuswb(out_lo, mm2).as_u64().to_le_bytes());
    }
    let start = qwords * 8;
    for i in start..start + tail {
        dst[i] = engine_table_t(17, dst[i], src[i]);
    }
}

fn psllw_words(a: Mm, n: u16) -> Mm {
    let w = a.words();
    let mut out = Mm::zero();
    out.set_words([w[0] << n, w[1] << n, w[2] << n, w[3] << n]);
    out
}

fn screen_full_840(dst: &mut [u8], src: &[u8], game: bool) {
    let qwords = dst.len() >> 3;
    let tail = dst.len() & 7;
    let mut loop_mm0 = Mm::zero();
    let mut loop_mm2 = Mm::zero();
    for q in 0..qwords {
        let p = q * 8;
        if game {
            mmx_screen_4028c4_loop(dst, src);
            return;
        } else {
            let mut mm0 = loop_mm0;
            let mut mm2 = loop_mm2;
            mm0 = unpacklbw(mm0, Mm::from_u32(u32_le(&dst[p..])));
            mm2 = unpacklbw(mm2, Mm::from_u32(u32_le(&dst[p + 4..])));
            let mut mm1 = unpacklbw(Mm::from_u32(u32_le(&src[p..])), Mm::zero());
            let mut mm3 = unpacklbw(Mm::from_u32(u32_le(&src[p + 4..])), Mm::zero());
            let mm4 = unpacklbw(Mm::from_u32(u32_le(&dst[p..])), Mm::zero());
            let mm5 = unpacklbw(Mm::from_u32(u32_le(&dst[p + 4..])), Mm::zero());
            mm0 = pmulhuw(mm0, mm1);
            mm2 = pmulhuw(mm2, mm3);
            mm1 = psubusw(mm1, mm0);
            mm3 = psubusw(mm3, mm2);
            mm1 = paddusw(mm1, mm4);
            mm3 = paddusw(mm3, mm5);
            dst[p..p + 8].copy_from_slice(&packuswb(mm1, mm3).as_u64().to_le_bytes());
            loop_mm0 = mm0;
            loop_mm2 = mm2;
        }
    }
    let p = qwords * 8;
    for i in p..p + tail {
        dst[i] = table_t(5, i32::from(dst[i]), i32::from(src[i])) as u8;
    }
}

fn mmx_screen_4028c4_loop(dst: &mut [u8], src: &[u8]) {
    let qwords = dst.len() >> 3;
    let tail = dst.len() & 7;
    let mm6 = punpckldq(Mm::from_u32(0x00010001));
    let mm7 = Mm::zero();
    let mut mm0 = Mm::zero();
    let mut mm2 = Mm::zero();
    for q in 0..qwords {
        let p = q * 8;
        let mm4 = Mm::from_u32(u32_le(&dst[p..]));
        let mut mm1 = Mm::from_u32(u32_le(&src[p..]));
        mm0 = unpacklbw(mm0, mm4);
        mm1 = unpacklbw(mm1, mm7);
        mm1 = paddusw(mm1, mm6);
        mm0 = pmulhuw(mm0, mm1);
        let mut mm4b = mm4;
        mm4b = unpacklbw(mm4b, mm7);
        mm2 = unpacklbw(mm2, Mm::from_u32(u32_le(&dst[p + 4..])));
        let mut mm3 = Mm::from_u32(u32_le(&src[p + 4..]));
        mm3 = unpacklbw(mm3, mm7);
        mm3 = paddusw(mm3, mm6);
        mm2 = pmulhuw(mm2, mm3);
        let mm5 = unpacklbw(Mm::from_u32(u32_le(&dst[p + 4..])), mm7);
        mm1 = psubusw(mm1, mm0);
        mm3 = psubusw(mm3, mm2);
        mm1 = psubusw(mm1, mm6);
        mm3 = psubusw(mm3, mm6);
        mm1 = paddusw(mm1, mm4b);
        mm3 = paddusw(mm3, mm5);
        dst[p..p + 8].copy_from_slice(&packuswb(mm1, mm3).as_u64().to_le_bytes());
    }
    let p = qwords * 8;
    for i in p..p + tail {
        dst[i] = table_t(5, i32::from(dst[i]), i32::from(src[i])) as u8;
    }
}

pub fn mask_transition_lut(t: i32, ta: i32, layer_a: i32) -> [i32; 256] {
    let mut lut = [0i32; 256];
    if ta == 256 {
        for m in 0..256i32 {
            let raw = if m < 256 - t { 0 } else { 256 };
            lut[m as usize] = (raw * layer_a) >> 8;
        }
    } else {
        let half = ta >> 1;
        let base = (half * t).wrapping_sub(ta << 7).wrapping_add(t);
        for m in 0..256i32 {
            let v = ((m * ta) >> 1).wrapping_add(base);
            let v = v.min(255);
            lut[m as usize] = ((v + 1).wrapping_mul(layer_a)) >> 8;
        }
    }
    lut
}

#[derive(Clone, Copy, Debug)]
pub struct UnmaskedRowParams {
    pub mode_code: u8,
    pub job67: bool,
    pub layer_a: i32,
    pub build: KernelBuild,
}

pub fn blend_unmasked_engine_row(
    params: &UnmaskedRowParams,
    dst: &mut [u8],
    src: &[u8],
    dst_byte_offset: usize,
    state: &mut MmxRowState,
) {
    let mode_code = params.mode_code;
    let job67 = params.job67;
    let layer_a = params.layer_a;
    if layer_a <= 0 {
        return;
    }
    let build = params.build;
    let mode = if mode_code <= 18 { mode_code } else { 0 };
    let full = layer_a >= 256;
    let game = build == KernelBuild::Game;
    if !job67 {
        match mode {
            0 => {
                if full {
                    k_copy_row(dst, src);
                } else {
                    k_normal_op_a_lt256(dst, src, layer_a, dst_byte_offset);
                }
            }
            1 => {
                if full {
                    k_add_4011e4(dst, src, dst_byte_offset);
                } else {
                    k_add_401124(dst, src, layer_a);
                }
            }
            2 => {
                if full {
                    k_sub_4029d0(dst, src);
                } else {
                    k_sub_414cc4(dst, src, layer_a);
                }
            }
            3 => {
                if full {
                    k_mul_4026a0(dst, src);
                } else {
                    k_op_scalar_table_row(dst, src, layer_a, 3, false);
                }
            }
            5 => {
                if full {
                    screen_full_840(dst, src, game);
                } else {
                    k_op_scalar_table_row(dst, src, layer_a, 5, false);
                }
            }
            6 if full => k_minmax_full_row(dst, src, true),
            7 if full => k_minmax_full_row(dst, src, false),
            8 if !full => k_diff_415acc(dst, src, layer_a),
            13 if full => k_linearburn_401b4c(dst, src),
            17 if full => k_linearlight_401ccc(dst, src),
            _ => k_op_scalar_table_row(dst, src, layer_a, mode, full),
        }
    } else {
        match mode {
            0 => {
                if full {
                    if game {
                        k_normal_px_a_ge256_game(dst, src, dst_byte_offset, &mut state.mm3);
                    } else {
                        k_normal_px_a_ge256_sdk(dst, src, dst_byte_offset);
                    }
                } else {
                    k_normal_px_a_lt256(dst, src, layer_a, dst_byte_offset, game);
                }
            }
            _ => k_px_scalar_table_row(dst, src, layer_a, mode, full, true),
        }
    }
}

fn k_minmax_full_row(dst: &mut [u8], src: &[u8], is_max: bool) {
    let qwords = dst.len() >> 3;
    let tail = dst.len() & 7;
    for q in 0..qwords {
        let p = q * 8;
        for b in 0..8 {
            let (d, s) = (dst[p + b], src[p + b]);
            dst[p + b] = if is_max { d.max(s) } else { d.min(s) };
        }
    }
    let start = qwords * 8;
    for i in start..start + tail {
        dst[i] = engine_table_t(if is_max { 6 } else { 7 }, dst[i], src[i]);
    }
}

#[inline]
fn bcast_pair_words(v: u32) -> [u16; 2] {
    let b = (v << 16).wrapping_add(v);
    [b as u16, (b >> 16) as u16]
}

#[inline]
fn mmx_w2_lane(m: u8, c16: u16, mm5w: [u16; 2], odd: bool) -> u16 {
    let prod = (u32::from(m) * u32::from(c16)) & 0xffff;
    let base = mm5w[usize::from(odd)];
    let raw = prod.wrapping_add(u32::from(base)) & 0xffff;
    let signed = raw as u16 as i16;
    let sat = if signed < 0 {
        0
    } else if signed > 255 {
        255
    } else {
        signed as u16
    };
    sat + 1
}

fn k_4030e4_row(dst: &mut [u8], src: &[u8], mask: &[u8], lut: &[i32; 256]) {
    for px in 0..dst.len() / 4 {
        let off = px * 4;
        let w = lut[usize::from(mask[off])];
        if w > 1 {
            for c in 0..3 {
                let d = i32::from(dst[off + c]);
                let s = i32::from(src[off + c]);
                dst[off + c] = (d - ((d - s).wrapping_mul(w) >> 8)).to_le_bytes()[0];
            }
        }
    }
}

fn k_402f40_row(dst: &mut [u8], src: &[u8], mask: &[u8], t: i32, ta: i32, lut: &[i32; 256], mm1_bits: &mut u64) {
    if ta == 256 {
        k_4030e4_row(dst, src, mask, lut);
        return;
    }
    let bc = dst.len();
    let qwords = bc >> 3;
    let c16 = ((ta >> 1) & 0xffff) as u16;
    let base32 = (t.wrapping_add(t.wrapping_mul(ta >> 1))).wrapping_sub(ta << 7) as u32;
    let mm5w = bcast_pair_words(base32);
    let mm6w = bcast_pair_words(u32::from(c16));
    let mut mm1 = mm1_bits.to_le_bytes();
    for q in 0..qwords {
        let m_off = q * 8;
        let s_off = q * 8;
        let d_off = q * 8;
        let mut out8 = [0u8; 8];
        for half in 0..2 {
            let bi = half * 4;
            let mut w2 = [0u16; 4];
            for j in 0..4 {
                w2[j] = mmx_w2_lane(mask[m_off + bi + j], mm6w[j % 2], mm5w, (j % 2) == 1);
            }
            for j in 0..4 {
                let s_eff = if half == 0 {
                    u32::from(mm1[j]) | (u32::from(src[s_off + j]) << 8)
                } else {
                    u32::from(src[s_off + 4 + j]) << 8
                };
                let d = u32::from(dst[d_off + bi + j]);
                let v1 = ((s_eff * u32::from(w2[j])) >> 16).wrapping_add(d) & 0xffff;
                let v2 = (((d << 8) * u32::from(w2[j])) >> 16) & 0xffff;
                let val = v1.wrapping_sub(v2) & 0xffff;
                let signed = val as u16 as i16;
                out8[bi + j] = if signed < 0 {
                    0
                } else if signed > 255 {
                    255
                } else {
                    signed as u8
                };
            }
        }
        dst[d_off..d_off + 8].copy_from_slice(&out8);
        mm1 = out8;
    }
    let start = qwords * 8;
    for off in start..start + (bc & 7) {
        let w = lut[usize::from(mask[off])];
        if w > 1 {
            let d = i32::from(dst[off]);
            let s = i32::from(src[off]);
            dst[off] = (d - ((d - s).wrapping_mul(w) >> 8)).to_le_bytes()[0];
        }
    }
    *mm1_bits = u64::from_le_bytes(mm1);
}

pub fn blend_masked_engine_row(
    params: &MaskedRowParams,
    dst: &mut [u8],
    src: &[u8],
    mask: &[u8],
    state: &mut MmxRowState,
) {
    if params.layer_a <= 0 {
        return;
    }
    let mode = if params.mode_code <= 18 { params.mode_code } else { 0 };
    let slot = (((params.layer_a as u16 as u32) << 16) as i32) >> 24;
    if !params.job68 && mode == 0 && slot == 1 {
        k_402f40_row(dst, src, mask, params.t, params.ta, &params.lut, &mut state.mm1);
        return;
    }
    for px in 0..dst.len() / 4 {
        let off = px * 4;
        let w = params.lut[usize::from(mask[off])];
        if w <= 1 {
            continue;
        }
        if params.job68 {
            let sa = i32::from(src[off + 3]);
            let prod = if mode == 0 { sa * w } else { (sa + 1) * w };
            for c in 0..3 {
                let d = i32::from(dst[off + c]);
                let sv = i32::from(src[off + c]);
                let tt = table_t(mode, d, sv);
                dst[off + c] = (d + ((tt - d).wrapping_mul(prod) >> 16)).to_le_bytes()[0];
            }
        } else if mode == 0 {
            for c in 0..3 {
                let d = i32::from(dst[off + c]);
                let sv = i32::from(src[off + c]);
                dst[off + c] = (d + ((sv - d).wrapping_mul(w) >> 8)).to_le_bytes()[0];
            }
        } else {
            for c in 0..3 {
                let d = i32::from(dst[off + c]);
                let sv = i32::from(src[off + c]);
                let tt = table_t(mode, d, sv);
                dst[off + c] = (d + ((tt - d).wrapping_mul(w) >> 8)).to_le_bytes()[0];
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct MaskedRowParams {
    pub job68: bool,
    pub layer_a: i32,
    pub t: i32,
    pub ta: i32,
    pub mode_code: u8,
    pub lut: [i32; 256],
}

impl MaskedRowParams {
    pub fn new(t: i32, ta: i32, layer_a: i32, pixel_alpha: bool, mode_code: u8) -> Self {
        let lut = mask_transition_lut(t, ta, layer_a);
        Self {
            job68: pixel_alpha,
            layer_a,
            t,
            ta,
            mode_code,
            lut,
        }
    }
}

fn swap_rb_in_place(buf: &mut [u8]) {
    let (pairs, tail) = buf.as_chunks_mut::<8>();
    for chunk in pairs {
        let v = u64::from_le_bytes(*chunk);
        let swapped =
            ((v & 0x0000_00ff_0000_00ff) << 16) | ((v & 0x00ff_0000_00ff_0000) >> 16) | (v & 0xff00_ff00_ff00_ff00);
        *chunk = swapped.to_le_bytes();
    }
    for px in tail.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
}

fn rgba_to_bgra_buf(src: &[u8], out: &mut Vec<u8>) {
    out.resize(src.len(), 0);
    out.copy_from_slice(src);
    swap_rb_in_place(out);
}

#[doc(hidden)]
pub fn bgra_swap_rb_in_place(buf: &mut [u8]) {
    swap_rb_in_place(buf);
}

pub struct UnmaskedRowStream {
    params: UnmaskedRowParams,
    state: MmxRowState,
    src_b: Vec<u8>,
}

impl UnmaskedRowStream {
    pub fn new(params: UnmaskedRowParams) -> Self {
        Self {
            params,
            state: MmxRowState::default(),
            src_b: Vec::new(),
        }
    }

    pub fn blend_row(&mut self, dst: &mut [u8], src: &[u8], dst_byte_offset: usize) {
        debug_assert_eq!(dst.len(), src.len());
        rgba_to_bgra_buf(src, &mut self.src_b);
        swap_rb_in_place(dst);
        blend_unmasked_engine_row(&self.params, dst, &self.src_b, dst_byte_offset, &mut self.state);
        swap_rb_in_place(dst);
    }

    #[doc(hidden)]
    pub fn blend_row_bgra_target(&mut self, dst_bgra: &mut [u8], src_rgba: &[u8], dst_byte_offset: usize) {
        debug_assert_eq!(dst_bgra.len(), src_rgba.len());
        rgba_to_bgra_buf(src_rgba, &mut self.src_b);
        blend_unmasked_engine_row(&self.params, dst_bgra, &self.src_b, dst_byte_offset, &mut self.state);
    }
}

pub struct MaskedRowStream {
    params: MaskedRowParams,
    state: MmxRowState,
    src_b: Vec<u8>,
    mask_b: Vec<u8>,
}

impl MaskedRowStream {
    pub fn new(params: MaskedRowParams) -> Self {
        Self {
            params,
            state: MmxRowState::default(),
            src_b: Vec::new(),
            mask_b: Vec::new(),
        }
    }

    pub fn blend_row(&mut self, dst: &mut [u8], src: &[u8], mask: &[u8]) {
        debug_assert_eq!(dst.len(), src.len());
        debug_assert_eq!(dst.len(), mask.len());
        rgba_to_bgra_buf(src, &mut self.src_b);
        rgba_to_bgra_buf(mask, &mut self.mask_b);
        swap_rb_in_place(dst);
        blend_masked_engine_row(&self.params, dst, &self.src_b, &self.mask_b, &mut self.state);
        swap_rb_in_place(dst);
    }

    #[doc(hidden)]
    pub fn blend_row_bgra_target(&mut self, dst_bgra: &mut [u8], src_rgba: &[u8], mask_rgba: &[u8]) {
        debug_assert_eq!(dst_bgra.len(), src_rgba.len());
        debug_assert_eq!(dst_bgra.len(), mask_rgba.len());
        rgba_to_bgra_buf(src_rgba, &mut self.src_b);
        rgba_to_bgra_buf(mask_rgba, &mut self.mask_b);
        blend_masked_engine_row(&self.params, dst_bgra, &self.src_b, &self.mask_b, &mut self.state);
    }
}
