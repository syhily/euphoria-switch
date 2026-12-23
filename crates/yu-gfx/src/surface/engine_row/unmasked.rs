use crate::surface::engine_row::MmxRowState;
use crate::surface::engine_row::blend_scalar_t_byte;
use crate::surface::engine_row::engine_table_t;
use crate::surface::engine_row::lerp_byte;
use crate::surface::engine_row::mmx::Mm;
use crate::surface::engine_row::mmx::packuswb;
use crate::surface::engine_row::mmx::paddusb;
use crate::surface::engine_row::mmx::paddusw;
use crate::surface::engine_row::mmx::paddw;
use crate::surface::engine_row::mmx::pavgb;
use crate::surface::engine_row::mmx::pmulhuw;
use crate::surface::engine_row::mmx::pmulhw;
use crate::surface::engine_row::mmx::pmullw;
use crate::surface::engine_row::mmx::pshufw;
use crate::surface::engine_row::mmx::psllq;
use crate::surface::engine_row::mmx::psrlw;
use crate::surface::engine_row::mmx::psubusb;
use crate::surface::engine_row::mmx::psubusw;
use crate::surface::engine_row::mmx::psubw;
use crate::surface::engine_row::mmx::punpckldq;
use crate::surface::engine_row::mmx::pxor;
use crate::surface::engine_row::mmx::u32_le;
use crate::surface::engine_row::mmx::unpacklbw;
use crate::surface::engine_row::table_t;
use crate::surface::kernels::KernelBuild;

pub(super) fn k_normal_op_a_lt256(dst: &mut [u8], src: &[u8], a: i32, ptr_off: usize) {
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

pub(super) fn k_normal_px_a_lt256(dst: &mut [u8], src: &[u8], a: i32, ptr_off: usize, game: bool) {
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

pub(super) fn k_normal_px_a_ge256_sdk(dst: &mut [u8], src: &[u8], ptr_off: usize) {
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

pub(super) fn k_normal_px_a_ge256_game(dst: &mut [u8], src: &[u8], ptr_off: usize, mm3_bits: &mut u64) {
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
    let mut mm3 = *mm3_bits;
    for q in 0..qwords {
        let p = pos + q * 8;
        let mut b = [0u8; 8];
        let sa0 = u32::from(src[p + 3]) + 1;
        let wd0 = 257 - sa0;
        let m30 = mm3 as u32;
        let n0 = ((m30 & 0xff | (u32::from(dst[p]) << 8)) * wd0) >> 16;
        let n1 = (((m30 >> 8) & 0xff | (u32::from(dst[p + 1]) << 8)) * wd0) >> 16;
        let n2 = (((m30 >> 16) & 0xff | (u32::from(dst[p + 2]) << 8)) * wd0) >> 16;
        let n3 = ((m30 >> 24 | (u32::from(dst[p + 3]) << 8)) * wd0) >> 16;
        let mm3_next = u64::from(n0) | (u64::from(n1) << 16) | (u64::from(n2) << 32) | (u64::from(n3) << 48);
        b[0] = (((u32::from(src[p]) * sa0) >> 8) + n0).min(255) as u8;
        b[1] = (((u32::from(src[p + 1]) * sa0) >> 8) + n1).min(255) as u8;
        b[2] = (((u32::from(src[p + 2]) * sa0) >> 8) + n2).min(255) as u8;
        b[3] = (((u32::from(src[p + 3]) * sa0) >> 8) + n3).min(255) as u8;

        let sa1 = u32::from(src[p + 7]) + 1;
        let wd1 = 257 - sa1;
        let m30_next = mm3_next as u32;
        let n4 = ((m30_next & 0xff | (u32::from(dst[p + 4]) << 8)) * wd1) >> 16;
        let n5 = (((m30_next >> 8) & 0xff | (u32::from(dst[p + 5]) << 8)) * wd1) >> 16;
        let n6 = (((m30_next >> 16) & 0xff | (u32::from(dst[p + 6]) << 8)) * wd1) >> 16;
        let n7 = ((m30_next >> 24 | (u32::from(dst[p + 7]) << 8)) * wd1) >> 16;
        mm3 = u64::from(n4) | (u64::from(n5) << 16) | (u64::from(n6) << 32) | (u64::from(n7) << 48);
        b[4] = (((u32::from(src[p + 4]) * sa1) >> 8) + n4).min(255) as u8;
        b[5] = (((u32::from(src[p + 5]) * sa1) >> 8) + n5).min(255) as u8;
        b[6] = (((u32::from(src[p + 6]) * sa1) >> 8) + n6).min(255) as u8;
        b[7] = (((u32::from(src[p + 7]) * sa1) >> 8) + n7).min(255) as u8;
        dst[p..p + 8].copy_from_slice(&b);
    }
    *mm3_bits = mm3;
    if tail != 0 {
        let idx0 = pos + qwords * 8;
        let sa = i32::from(src[idx0 + 3]) + 1;
        for c in 0..3 {
            dst[idx0 + c] = lerp_byte(dst[idx0 + c], src[idx0 + c], sa);
        }
    }
}

pub(super) fn k_copy_row(dst: &mut [u8], src: &[u8]) {
    dst.copy_from_slice(src);
}

pub(super) fn k_add_401124(dst: &mut [u8], src: &[u8], a: i32) {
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

pub(super) fn k_add_4011e4(dst: &mut [u8], src: &[u8], ptr_off: usize) {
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

pub(super) fn k_sub_414cc4(dst: &mut [u8], src: &[u8], a: i32) {
    for i in 0..dst.len() {
        dst[i] = blend_scalar_t_byte(dst[i], src[i], a, 2);
    }
}

pub(super) fn k_sub_4029d0(dst: &mut [u8], src: &[u8]) {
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

pub(super) fn k_mul_4026a0(dst: &mut [u8], src: &[u8]) {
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

pub(super) fn k_px_scalar_table_row(dst: &mut [u8], src: &[u8], a: i32, mode: u8, full: bool, layer_scaled: bool) {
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

pub(super) fn k_op_scalar_table_row(dst: &mut [u8], src: &[u8], a: i32, mode: u8, full: bool) {
    for i in 0..dst.len() {
        let eff = if full { 256 } else { a };
        dst[i] = blend_scalar_t_byte(dst[i], src[i], eff, mode);
    }
}

pub(super) fn k_diff_415acc(dst: &mut [u8], src: &[u8], a: i32) {
    for i in 0..dst.len() {
        let d = i32::from(dst[i]);
        let s = i32::from(src[i]);
        let t = table_t(8, d, s) - d;
        let w = (t * a) / 256;
        dst[i] = (d + w).to_le_bytes()[0];
    }
}

pub(super) fn k_linearburn_401b4c(dst: &mut [u8], src: &[u8]) {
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

pub(super) fn k_linearlight_401ccc(dst: &mut [u8], src: &[u8]) {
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

pub(super) fn psllw_words(a: Mm, n: u16) -> Mm {
    let w = a.words();
    let mut out = Mm::zero();
    out.set_words([w[0] << n, w[1] << n, w[2] << n, w[3] << n]);
    out
}

pub(super) fn screen_full_840(dst: &mut [u8], src: &[u8], game: bool) {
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

pub(super) fn mmx_screen_4028c4_loop(dst: &mut [u8], src: &[u8]) {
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

pub(super) fn k_minmax_full_row(dst: &mut [u8], src: &[u8], is_max: bool) {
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
