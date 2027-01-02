use crate::mpeg::audio::bits::BitReader;
use crate::mpeg::audio::header::FrameHeader;
use crate::mpeg::audio::layer3::GranuleInfo;
use crate::mpeg::audio::layer3::MAX_SCFI;
use crate::mpeg::audio::tables::EXPFRAC;
use crate::mpeg::audio::tables::MOD;
use crate::mpeg::audio::tables::POW43;
use crate::mpeg::audio::tables::PREAMP;
use crate::mpeg::audio::tables::SCF_PARTITIONS;
use crate::mpeg::audio::tables::SCFC_DECODE;

pub(super) fn read_scalefactors(
    scalefactor_slots: &mut [u8; 40],
    intensity_positions: &mut [u8; 39],
    scalefactor_widths: &[u8; 4],
    scalefactor_counts: &[u8],
    bits: &mut BitReader,
    mut scfsi: i32,
) {
    let mut off = 0usize;
    let mut i = 0;
    while i < 4 && scalefactor_counts[i] != 0 {
        let cnt = scalefactor_counts[i] as usize;
        if scfsi & 8 != 0 {
            scalefactor_slots[off..off + cnt].copy_from_slice(&intensity_positions[off..off + cnt]);
        } else {
            let width = scalefactor_widths[i] as i32;
            if width == 0 {
                scalefactor_slots[off..off + cnt].fill(0);
                intensity_positions[off..off + cnt].fill(0);
            } else {
                let max_scalefactor = if scfsi < 0 { (1 << width) - 1 } else { -1 };
                for k in 0..cnt {
                    let s = bits.read_bits(width) as i32;
                    intensity_positions[off + k] = if s == max_scalefactor { 255 } else { s as u8 };
                    scalefactor_slots[off + k] = s as u8;
                }
            }
        }
        off += cnt;
        i += 1;
        scfsi = scfsi.wrapping_mul(2);
    }
    scalefactor_slots[off] = 0;
    scalefactor_slots[off + 1] = 0;
    scalefactor_slots[off + 2] = 0;
}

pub(crate) fn ldexp_q2(mut y: f32, mut exp_q2: i32) -> f32 {
    loop {
        let e = exp_q2.min(30 * 4);
        y *= EXPFRAC[(e & 3) as usize] * (1i32 << 30).wrapping_shr((e >> 2) as u32) as f32;
        exp_q2 -= e;
        if exp_q2 <= 0 {
            break;
        }
    }
    y
}

pub(super) fn decode_scalefactors(
    header: &FrameHeader,
    intensity_positions: &mut [u8; 39],
    bits: &mut BitReader,
    granule: &GranuleInfo,
    scalefactors: &mut [f32; 40],
    ch: usize,
) {
    let row = (granule.short_band_count != 0) as usize + (granule.long_band_count == 0) as usize;
    let mut partition_offset = 0usize;
    let mut scalefactor_widths = [0u8; 4];
    let mut scalefactor_slots = [0u8; 40];
    let scf_shift = granule.scalefac_scale as i32 + 1;
    let mut scfsi = granule.scfsi as i32;

    if header.is_mpeg1() {
        let part = SCFC_DECODE[granule.scalefac_compress as usize & 15];
        scalefactor_widths[0] = part >> 2;
        scalefactor_widths[1] = part >> 2;
        scalefactor_widths[2] = part & 3;
        scalefactor_widths[3] = part & 3;
    } else {
        let ist = (header.is_intensity_stereo() && ch != 0) as usize;
        let mut sfc = (granule.scalefac_compress >> ist) as i32;
        let mut k = ist * 3 * 4;
        while sfc >= 0 {
            let mut modprod = 1i32;
            for i in (0..4).rev() {
                scalefactor_widths[i] = (sfc / modprod % MOD[k + i] as i32) as u8;
                modprod *= MOD[k + i] as i32;
            }
            sfc -= modprod;
            k += 4;
        }
        partition_offset = k;
        scfsi = -16;
    }
    read_scalefactors(
        &mut scalefactor_slots,
        intensity_positions,
        &scalefactor_widths,
        &SCF_PARTITIONS[row][partition_offset..],
        bits,
        scfsi,
    );

    let n_long = granule.long_band_count as usize;
    if granule.short_band_count != 0 {
        let sh = 3 - scf_shift;
        let mut i = 0usize;
        while i < granule.short_band_count as usize && n_long + i + 2 < scalefactor_slots.len() {
            scalefactor_slots[n_long + i] = scalefactor_slots[n_long + i].wrapping_add(granule.subblock_gain[0] << sh);
            scalefactor_slots[n_long + i + 1] =
                scalefactor_slots[n_long + i + 1].wrapping_add(granule.subblock_gain[1] << sh);
            scalefactor_slots[n_long + i + 2] =
                scalefactor_slots[n_long + i + 2].wrapping_add(granule.subblock_gain[2] << sh);
            i += 3;
        }
    } else if granule.preflag != 0 {
        for (i, &p) in PREAMP.iter().enumerate() {
            scalefactor_slots[11 + i] = scalefactor_slots[11 + i].wrapping_add(p);
        }
    }

    let gain_exp = granule.global_gain as i32 - 4 - 210 - if header.is_ms_stereo() { 2 } else { 0 };
    let gain = ldexp_q2((1i32 << (MAX_SCFI / 4)) as f32, MAX_SCFI - gain_exp);
    for i in 0..(granule.long_band_count as usize + granule.short_band_count as usize) {
        scalefactors[i] = ldexp_q2(gain, (scalefactor_slots[i] as i32) << scf_shift);
    }
}

pub(super) fn pow_43(mut x: i32) -> f32 {
    let mut mult = 256;
    if x < 129 {
        return POW43[(16 + x) as usize];
    }
    if x < 1024 {
        mult = 16;
        x <<= 3;
    }
    let sign = (2 * x) & 64;
    let frac = ((x & 63) - sign) as f32 / ((x & !63) + sign) as f32;
    POW43[(16 + ((x + sign) >> 6)) as usize] * (1.0 + frac * ((4.0f32 / 3.0) + frac * (2.0f32 / 9.0))) * mult as f32
}
