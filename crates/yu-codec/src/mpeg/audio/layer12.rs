use crate::mpeg::audio::bits::BitReader;
use crate::mpeg::audio::header::FrameHeader;
use crate::mpeg::audio::tables::BITALLOC_CODE_TAB;

const MODE_MONO: u32 = 3;

const MODE_JOINT_STEREO: u32 = 1;

const DEFAULT_STEREO_BITRATE: u32 = 192;

const SUBBAND_SAMPLES: usize = 18;

const CHANNEL_SAMPLES: usize = 576;

pub(crate) struct ScaleInfo {
    factors: [f32; 3 * 64],

    band_count: u8,

    stereo_band_count: u8,

    bit_allocation: [u8; 64],

    scale_factor_code: [u8; 64],
}

impl ScaleInfo {
    pub(crate) fn new() -> ScaleInfo {
        ScaleInfo {
            factors: [0.0; 3 * 64],
            band_count: 0,
            stereo_band_count: 0,
            bit_allocation: [0; 64],
            scale_factor_code: [0; 64],
        }
    }
}

#[derive(Clone, Copy)]
struct SubbandAlloc {
    table_offset: u8,

    code_bits: u8,

    band_count: u8,
}

const fn allocation(table_offset: u8, code_bits: u8, band_count: u8) -> SubbandAlloc {
    SubbandAlloc {
        table_offset,
        code_bits,
        band_count,
    }
}

const ALLOC_LAYER_1: [SubbandAlloc; 1] = [allocation(76, 4, 32)];

const ALLOC_LAYER_2_MPEG2: [SubbandAlloc; 3] = [allocation(60, 4, 4), allocation(44, 3, 7), allocation(44, 2, 19)];

const ALLOC_LAYER_2_MPEG1: [SubbandAlloc; 4] = [
    allocation(0, 4, 3),
    allocation(16, 4, 8),
    allocation(32, 3, 12),
    allocation(40, 2, 7),
];

const ALLOC_LAYER_2_MPEG1_LOW_RATE: [SubbandAlloc; 2] = [allocation(44, 4, 2), allocation(44, 3, 10)];

const fn dequantization_table() -> [f32; 54] {
    const DIVISORS: [f32; 18] = [
        3.0, 7.0, 15.0, 31.0, 63.0, 127.0, 255.0, 511.0, 1023.0, 2047.0, 4095.0, 8191.0, 16383.0, 32767.0, 65535.0,
        3.0, 5.0, 9.0,
    ];
    let mut table = [0.0f32; 54];
    let mut i = 0;
    while i < 18 {
        table[3 * i] = 9.536_743_16e-7_f32 / DIVISORS[i];
        table[3 * i + 1] = 7.569_318_07e-7_f32 / DIVISORS[i];
        table[3 * i + 2] = 6.007_771_73e-7_f32 / DIVISORS[i];
        i += 1;
    }
    table
}

const DEQUANTIZATION: [f32; 54] = dequantization_table();

fn allocation_table(header: &FrameHeader, info: &mut ScaleInfo) -> &'static [SubbandAlloc] {
    let mode = header.stereo_mode();
    let stereo_bands: u32 = if mode == MODE_MONO {
        0
    } else if mode == MODE_JOINT_STEREO {
        (header.stereo_mode_extension() << 2) + 4
    } else {
        32
    };
    let table: &'static [SubbandAlloc];
    let band_count: u32;
    if header.is_layer_1() {
        table = &ALLOC_LAYER_1;
        band_count = 32;
    } else if !header.is_mpeg1() {
        table = &ALLOC_LAYER_2_MPEG2;
        band_count = 30;
    } else {
        let rate_index = header.sample_rate_index();
        let mut kbps = header.bitrate_kbps() >> u32::from(mode != MODE_MONO);
        if kbps == 0 {
            kbps = DEFAULT_STEREO_BITRATE;
        }
        if kbps < 56 {
            table = &ALLOC_LAYER_2_MPEG1_LOW_RATE;
            band_count = if rate_index == 2 { 12 } else { 8 };
        } else {
            table = &ALLOC_LAYER_2_MPEG1;
            band_count = if kbps >= 96 && rate_index != 1 { 30 } else { 27 };
        }
    }
    info.band_count = band_count as u8;
    info.stereo_band_count = stereo_bands.min(band_count) as u8;
    table
}

fn read_scalefactors(bits: &mut BitReader, info: &mut ScaleInfo, bands: usize) {
    let mut out = 0;
    for band in 0..bands {
        let mut factor = 0.0f32;
        let allocation = i32::from(info.bit_allocation[band]);
        let mask = if allocation != 0 {
            4 + ((19 >> info.scale_factor_code[band]) & 3)
        } else {
            0
        };
        let mut bit = 4;
        while bit != 0 {
            if mask & bit != 0 {
                let code = bits.read_bits(6) as i32;
                factor = DEQUANTIZATION[(allocation * 3 - 6 + code % 3) as usize] * ((1i32 << 21) >> (code / 3)) as f32;
            }
            info.factors[out] = factor;
            out += 1;
            bit >>= 1;
        }
    }
}

pub(crate) fn read_allocation(header: &FrameHeader, bits: &mut BitReader, info: &mut ScaleInfo) {
    let tables = allocation_table(header, info);
    let mut table_index = 0;
    let mut next_switch = 0u32;
    let mut code_bits = 0;
    let mut code_table = 0usize;
    for band in 0..u32::from(info.band_count) {
        if band == next_switch {
            let table = tables[table_index];
            next_switch += u32::from(table.band_count);
            code_bits = i32::from(table.code_bits);
            code_table = usize::from(table.table_offset);
            table_index += 1;
        }
        let mut allocation = BITALLOC_CODE_TAB[code_table + bits.read_bits(code_bits) as usize];
        info.bit_allocation[2 * band as usize] = allocation;
        if band < u32::from(info.stereo_band_count) {
            allocation = BITALLOC_CODE_TAB[code_table + bits.read_bits(code_bits) as usize];
        }
        info.bit_allocation[2 * band as usize + 1] = if info.stereo_band_count != 0 { allocation } else { 0 };
    }
    for band in 0..2 * usize::from(info.band_count) {
        info.scale_factor_code[band] = if info.bit_allocation[band] != 0 {
            if header.is_layer_1() {
                2
            } else {
                bits.read_bits(2) as u8
            }
        } else {
            6
        };
    }
    read_scalefactors(bits, info, usize::from(info.band_count) * 2);
    for band in usize::from(info.stereo_band_count)..usize::from(info.band_count) {
        info.bit_allocation[2 * band + 1] = 0;
    }
}

pub(crate) fn dequantize_granule(
    buffer: &mut [f32],
    start: usize,
    bits: &mut BitReader,
    info: &ScaleInfo,
    group_size: usize,
) -> usize {
    for sample in 0..4 {
        let mut dest = (start + group_size * sample) as isize;
        let mut channel_offset: isize = CHANNEL_SAMPLES as isize;
        for allocation in info.bit_allocation[..2 * usize::from(info.band_count)].iter().copied() {
            let allocation = i32::from(allocation);
            if allocation != 0 {
                let at = dest as usize;
                if allocation < 17 {
                    let half = (1 << (allocation - 1)) - 1;
                    for k in 0..group_size {
                        buffer[at + k] = (bits.read_bits(allocation) as i32 - half) as f32;
                    }
                } else {
                    let modulus: u32 = (2 << (allocation - 17)) + 1;
                    let mut code = bits.read_bits((modulus + 2 - (modulus >> 3)) as i32);
                    for k in 0..group_size {
                        buffer[at + k] = ((code % modulus).wrapping_sub(modulus / 2) as i32) as f32;
                        code /= modulus;
                    }
                }
            }
            dest += channel_offset;
            channel_offset = SUBBAND_SAMPLES as isize - channel_offset;
        }
    }
    group_size * 4
}

pub(crate) fn apply_scale_factors(info: &ScaleInfo, factor_offset: usize, buffer: &mut [f32]) {
    let stereo = usize::from(info.stereo_band_count) * SUBBAND_SAMPLES;
    let mono = (usize::from(info.band_count) - usize::from(info.stereo_band_count)) * SUBBAND_SAMPLES;
    buffer.copy_within(stereo..stereo + mono, CHANNEL_SAMPLES + stereo);
    let mut at = 0;
    let mut factor = factor_offset;
    for _ in 0..info.band_count {
        for k in 0..12 {
            buffer[at + k] *= info.factors[factor];
            buffer[at + k + CHANNEL_SAMPLES] *= info.factors[factor + 3];
        }
        at += SUBBAND_SAMPLES;
        factor += 6;
    }
}
