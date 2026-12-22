use crate::surface::engine_row::MmxRowState;
use crate::surface::engine_row::table_t;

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

#[inline]
pub(super) fn bcast_pair_words(v: u32) -> [u16; 2] {
    let b = (v << 16).wrapping_add(v);
    [b as u16, (b >> 16) as u16]
}

#[inline]
pub(super) fn mmx_w2_lane(m: u8, c16: u16, mm5w: [u16; 2], odd: bool) -> u16 {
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

pub(super) fn k_4030e4_row(dst: &mut [u8], src: &[u8], mask: &[u8], lut: &[i32; 256]) {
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

pub(super) fn k_402f40_row(
    dst: &mut [u8],
    src: &[u8],
    mask: &[u8],
    t: i32,
    ta: i32,
    lut: &[i32; 256],
    mm1_bits: &mut u64,
) {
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
