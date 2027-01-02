use crate::mpeg::audio::layer3::SHORT_BLOCK_TYPE;
use crate::mpeg::audio::layer3::STOP_BLOCK_TYPE;
use crate::mpeg::audio::tables::AA;
use crate::mpeg::audio::tables::MDCT_WINDOW;
use crate::mpeg::audio::tables::TWID3;
use crate::mpeg::audio::tables::TWID9;

pub(super) fn reorder(work: &mut [f32], start: usize, scratch: &mut [f32], bands: &[u8]) {
    let mut src = start;
    let mut d = 0usize;
    let mut si = 0usize;
    loop {
        let len = bands.get(si).copied().unwrap_or(0) as usize;
        if len == 0 || d + 3 * len > scratch.len() {
            break;
        }
        for _ in 0..len {
            let at = |i: usize| work.get(i).copied().unwrap_or(0.0);
            scratch[d] = at(src);
            scratch[d + 1] = at(src + len);
            scratch[d + 2] = at(src + 2 * len);
            d += 3;
            src += 1;
        }
        si += 3;
        src += 2 * len;
    }
    let d = d.min(work.len().saturating_sub(start));
    work[start..start + d].copy_from_slice(&scratch[..d]);
}

pub(super) fn antialias(granule: &mut [f32], mut band_count: i32) {
    let mut g = 0usize;
    while band_count > 0 {
        for i in 0..8 {
            let u = granule[g + 18 + i];
            let d = granule[g + 17 - i];
            granule[g + 18 + i] = u * AA[0][i] - d * AA[1][i];
            granule[g + 17 - i] = u * AA[1][i] + d * AA[0][i];
        }
        band_count -= 1;
        g += 18;
    }
}

fn dct3_9(y: &mut [f32; 9]) {
    let (mut s0, mut s2, mut s4, mut s6, mut s8) = (y[0], y[2], y[4], y[6], y[8]);
    let mut t0 = s0 + s6 * 0.5;
    s0 -= s6;
    let mut t4 = (s4 + s2) * 0.939_692_62;
    let mut t2 = (s8 + s2) * 0.766_044_44;
    s6 = (s4 - s8) * 0.173_648_18;
    s4 += s8 - s2;

    s2 = s0 - s4 * 0.5;
    y[4] = s4 + s0;
    s8 = t0 - t2 + s6;
    s0 = t0 - t4 + t2;
    s4 = t0 + t4 - s6;

    let (mut s1, mut s3, mut s5, mut s7) = (y[1], y[3], y[5], y[7]);

    s3 *= 0.866_025_40;
    t0 = (s5 + s1) * 0.984_807_75;
    t4 = (s5 - s7) * 0.342_020_14;
    t2 = (s1 + s7) * 0.642_787_61;
    s1 = (s1 - s5 - s7) * 0.866_025_40;

    s5 = t0 - s3 - t2;
    s7 = t4 - s3 - t0;
    s3 = t4 + s3 - t2;

    y[0] = s4 - s7;
    y[1] = s2 + s1;
    y[2] = s0 - s3;
    y[3] = s8 + s5;
    y[5] = s8 - s5;
    y[6] = s0 + s3;
    y[7] = s2 - s1;
    y[8] = s4 + s7;
}

fn imdct36(granule: &mut [f32], overlap: &mut [f32], window: &[f32; 18], band_count: usize) {
    for j in 0..band_count {
        let g = j * 18;
        let o = j * 9;
        let mut co = [0.0f32; 9];
        let mut si = [0.0f32; 9];
        co[0] = -granule[g];
        si[0] = granule[g + 17];
        for i in 0..4 {
            si[8 - 2 * i] = granule[g + 4 * i + 1] - granule[g + 4 * i + 2];
            co[1 + 2 * i] = granule[g + 4 * i + 1] + granule[g + 4 * i + 2];
            si[7 - 2 * i] = granule[g + 4 * i + 4] - granule[g + 4 * i + 3];
            co[2 + 2 * i] = -(granule[g + 4 * i + 3] + granule[g + 4 * i + 4]);
        }
        dct3_9(&mut co);
        dct3_9(&mut si);

        si[1] = -si[1];
        si[3] = -si[3];
        si[5] = -si[5];
        si[7] = -si[7];

        for i in 0..9 {
            let ovl = overlap[o + i];
            let sum = co[i] * TWID9[9 + i] + si[i] * TWID9[i];
            overlap[o + i] = co[i] * TWID9[i] - si[i] * TWID9[9 + i];
            granule[g + i] = ovl * window[i] - sum * window[9 + i];
            granule[g + 17 - i] = ovl * window[9 + i] + sum * window[i];
        }
    }
}

fn idct3(x0: f32, x1: f32, x2: f32) -> [f32; 3] {
    let m1 = x1 * 0.866_025_40;
    let a1 = x0 - x2 * 0.5;
    [a1 + m1, x0 + x2, a1 - m1]
}

fn imdct12(x: &[f32], dst: &mut [f32], overlap: &mut [f32]) {
    let co = idct3(-x[0], x[6] + x[3], x[12] + x[9]);
    let mut si = idct3(x[15], x[12] - x[9], x[6] - x[3]);
    si[1] = -si[1];
    for i in 0..3 {
        let ovl = overlap[i];
        let sum = co[i] * TWID3[3 + i] + si[i] * TWID3[i];
        overlap[i] = co[i] * TWID3[i] - si[i] * TWID3[3 + i];
        dst[i] = ovl * TWID3[2 - i] - sum * TWID3[5 - i];
        dst[5 - i] = ovl * TWID3[5 - i] + sum * TWID3[2 - i];
    }
}

fn imdct_short(granule: &mut [f32], overlap: &mut [f32], band_count: usize) {
    for band in 0..band_count {
        let g = band * 18;
        let o = band * 9;
        let mut tmp = [0.0f32; 18];
        tmp.copy_from_slice(&granule[g..g + 18]);
        granule[g..g + 6].copy_from_slice(&overlap[o..o + 6]);
        imdct12(&tmp, &mut granule[g + 6..g + 12], &mut overlap[o + 6..o + 9]);
        imdct12(&tmp[1..], &mut granule[g + 12..g + 18], &mut overlap[o + 6..o + 9]);
        let (front, back) = overlap[o..o + 9].split_at_mut(6);
        imdct12(&tmp[2..], front, back);
    }
}

pub(super) fn change_sign(granule: &mut [f32]) {
    for band in (1..32).step_by(2) {
        for i in (1..18).step_by(2) {
            granule[band * 18 + i] = -granule[band * 18 + i];
        }
    }
}

pub(super) fn imdct_gr(granule: &mut [f32], overlap: &mut [f32], block_type: u8, long_band_count: usize) {
    if long_band_count != 0 {
        imdct36(granule, overlap, &MDCT_WINDOW[0], long_band_count);
    }
    let granule = &mut granule[18 * long_band_count..];
    let overlap = &mut overlap[9 * long_band_count..];
    if block_type == SHORT_BLOCK_TYPE {
        imdct_short(granule, overlap, 32 - long_band_count);
    } else {
        let window = &MDCT_WINDOW[(block_type == STOP_BLOCK_TYPE) as usize];
        imdct36(granule, overlap, window, 32 - long_band_count);
    }
}
