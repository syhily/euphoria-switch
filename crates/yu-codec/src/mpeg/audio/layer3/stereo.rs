use crate::mpeg::audio::header::FrameHeader;
use crate::mpeg::audio::layer3::GranuleInfo;
use crate::mpeg::audio::layer3::scalefactors::ldexp_q2;
use crate::mpeg::audio::tables::PAN;

pub(super) fn midside_stereo(granule: &mut [f32], left: usize, n: usize) {
    for i in 0..n {
        let a = granule[left + i];
        let b = granule[left + 576 + i];
        granule[left + i] = a + b;
        granule[left + 576 + i] = a - b;
    }
}

fn intensity_stereo_band(granule: &mut [f32], left: usize, n: usize, kl: f32, kr: f32) {
    for i in left..left + n {
        granule[i + 576] = granule[i] * kr;
        granule[i] *= kl;
    }
}

fn stereo_top_band(granule: &[f32], mut right: usize, bands: &[u8], band_count: usize) -> [i32; 3] {
    let mut max_bands = [-1i32; 3];
    for i in 0..band_count {
        let len = bands[i] as usize;
        let mut k = 0;
        while k < len {
            if granule[right + k] != 0.0 || granule[right + k + 1] != 0.0 {
                max_bands[i % 3] = i as i32;
                break;
            }
            k += 2;
        }
        right += len;
    }
    max_bands
}

fn stereo_process(
    granule: &mut [f32],
    intensity_positions: &[u8; 39],
    bands: &[u8],
    header: &FrameHeader,
    max_bands: &[i32; 3],
    mpeg2_shift: u32,
) {
    let mpeg1 = header.is_mpeg1();
    let max_pos: u32 = if mpeg1 { 7 } else { 64 };
    let mut left = 0usize;
    let mut i = 0usize;
    while i < bands.len() && bands[i] != 0 {
        let len = bands[i] as usize;
        let ipos = intensity_positions.get(i).copied().unwrap_or(0) as u32;
        if i as i32 > max_bands[i % 3] && ipos < max_pos {
            let s = if header.has_ms_stereo_bit() {
                1.414_213_56_f32
            } else {
                1.0
            };
            let (kl, kr);
            if mpeg1 {
                kl = PAN[2 * ipos as usize];
                kr = PAN[2 * ipos as usize + 1];
            } else {
                let k = ldexp_q2(1.0, (((ipos + 1) >> 1) << mpeg2_shift) as i32);
                if ipos & 1 != 0 {
                    kl = k;
                    kr = 1.0;
                } else {
                    kl = 1.0;
                    kr = k;
                }
            }
            intensity_stereo_band(granule, left, len, kl * s, kr * s);
        } else if header.has_ms_stereo_bit() {
            midside_stereo(granule, left, len);
        }
        left += len;
        i += 1;
    }
}

pub(super) fn intensity_stereo(
    samples: &mut [f32],
    intensity_positions: &mut [u8; 39],
    current: &GranuleInfo,
    next: &GranuleInfo,
    header: &FrameHeader,
) {
    let n_sfb = current.long_band_count as usize + current.short_band_count as usize;
    let max_blocks = if current.short_band_count != 0 { 3 } else { 1 };
    let mut max_bands = stereo_top_band(samples, 576, current.scalefactor_bands, n_sfb);
    if current.long_band_count != 0 {
        let m = max_bands[0].max(max_bands[1]).max(max_bands[2]);
        max_bands = [m; 3];
    }
    for (i, &max_band) in max_bands[..max_blocks].iter().enumerate() {
        let default_pos = if header.is_mpeg1() { 3 } else { 0 };
        let itop = n_sfb - max_blocks + i;
        let prev = itop - max_blocks;
        intensity_positions[itop] = if max_band >= prev as i32 {
            default_pos
        } else {
            intensity_positions[prev]
        };
    }
    stereo_process(
        samples,
        intensity_positions,
        current.scalefactor_bands,
        header,
        &max_bands,
        (next.scalefac_compress & 1) as u32,
    );
}
