mod huffman;
mod imdct;
pub(crate) mod reservoir;
mod scalefactors;
mod stereo;

use crate::mpeg::audio::bits::BitReader;
use crate::mpeg::audio::header::FrameHeader;
use crate::mpeg::audio::layer3::huffman::huffman;
use crate::mpeg::audio::layer3::imdct::antialias;
use crate::mpeg::audio::layer3::imdct::change_sign;
use crate::mpeg::audio::layer3::imdct::imdct_gr;
use crate::mpeg::audio::layer3::imdct::reorder;
use crate::mpeg::audio::layer3::scalefactors::decode_scalefactors;
use crate::mpeg::audio::layer3::stereo::intensity_stereo;
use crate::mpeg::audio::layer3::stereo::midside_stereo;
use crate::mpeg::audio::tables::SCF_LONG;
use crate::mpeg::audio::tables::SCF_MIXED;
use crate::mpeg::audio::tables::SCF_SHORT;

const SHORT_BLOCK_TYPE: u8 = 2;

const STOP_BLOCK_TYPE: u8 = 3;

const MAX_SCFI: i32 = 44;

#[derive(Clone, Copy)]
pub(crate) struct GranuleInfo {
    scalefactor_bands: &'static [u8],
    part_23_length: u16,
    big_values: u16,
    scalefac_compress: u16,
    global_gain: u8,
    block_type: u8,
    mixed_block_flag: u8,
    long_band_count: u8,
    short_band_count: u8,
    table_select: [u8; 3],
    region_count: [u8; 3],
    subblock_gain: [u8; 3],
    preflag: u8,
    scalefac_scale: u8,
    count1_table: u8,
    scfsi: u8,
}

impl Default for GranuleInfo {
    fn default() -> GranuleInfo {
        GranuleInfo {
            scalefactor_bands: &SCF_LONG[0],
            part_23_length: 0,
            big_values: 0,
            scalefac_compress: 0,
            global_gain: 0,
            block_type: 0,
            mixed_block_flag: 0,
            long_band_count: 0,
            short_band_count: 0,
            table_select: [0; 3],
            region_count: [0; 3],
            subblock_gain: [0; 3],
            preflag: 0,
            scalefac_scale: 0,
            count1_table: 0,
            scfsi: 0,
        }
    }
}

pub(crate) const GRANULE_SAMPLES: usize = 2 * 576;

const WORK_BUFFER: usize = GRANULE_SAMPLES + 40;

pub(crate) struct Scratch {
    pub granules: [GranuleInfo; 4],
    pub work: [f32; WORK_BUFFER],
    pub synthesis: [f32; 33 * 64],
    pub intensity_positions: [[u8; 39]; 2],
}

impl Scratch {
    pub(crate) fn new() -> Scratch {
        Scratch {
            granules: [GranuleInfo::default(); 4],
            work: [0.0; WORK_BUFFER],
            synthesis: [0.0; 33 * 64],
            intensity_positions: [[0; 39]; 2],
        }
    }
}

pub(crate) fn read_side_info(
    bits: &mut BitReader,
    granules: &mut [GranuleInfo; 4],
    header: &FrameHeader,
) -> Option<i32> {
    let mut scfsi: u32 = 0;
    let main_data_begin: i32;
    let mut part_23_sum: i32 = 0;
    let mut sr_idx = header.scalefactor_table_index() as usize;
    sr_idx -= (sr_idx != 0) as usize;
    let mut gr_count: i32 = if header.is_mono() { 1 } else { 2 };
    let mpeg1 = header.is_mpeg1();

    if mpeg1 {
        gr_count *= 2;
        main_data_begin = bits.read_bits(9) as i32;
        scfsi = bits.read_bits(7 + gr_count);
    } else {
        main_data_begin = (bits.read_bits(8 + gr_count) >> gr_count) as i32;
    }

    for granule in granules.iter_mut().take(gr_count as usize) {
        if header.is_mono() {
            scfsi <<= 4;
        }
        granule.part_23_length = bits.read_bits(12) as u16;
        part_23_sum += granule.part_23_length as i32;
        granule.big_values = bits.read_bits(9) as u16;
        if granule.big_values > 288 {
            return None;
        }
        granule.global_gain = bits.read_bits(8) as u8;
        granule.scalefac_compress = bits.read_bits(if mpeg1 { 4 } else { 9 }) as u16;
        granule.scalefactor_bands = &SCF_LONG[sr_idx];
        granule.long_band_count = 22;
        granule.short_band_count = 0;
        let mut tables: u32;
        if bits.read_bits(1) != 0 {
            granule.block_type = bits.read_bits(2) as u8;
            if granule.block_type == 0 {
                return None;
            }
            granule.mixed_block_flag = bits.read_bits(1) as u8;
            granule.region_count[0] = 7;
            granule.region_count[1] = 255;
            if granule.block_type == SHORT_BLOCK_TYPE {
                scfsi &= 0x0f0f;
                if granule.mixed_block_flag == 0 {
                    granule.region_count[0] = 8;
                    granule.scalefactor_bands = &SCF_SHORT[sr_idx];
                    granule.long_band_count = 0;
                    granule.short_band_count = 39;
                } else {
                    granule.scalefactor_bands = &SCF_MIXED[sr_idx];
                    granule.long_band_count = if mpeg1 { 8 } else { 6 };
                    granule.short_band_count = 30;
                }
            }
            tables = bits.read_bits(10);
            tables <<= 5;
            granule.subblock_gain[0] = bits.read_bits(3) as u8;
            granule.subblock_gain[1] = bits.read_bits(3) as u8;
            granule.subblock_gain[2] = bits.read_bits(3) as u8;
        } else {
            granule.block_type = 0;
            granule.mixed_block_flag = 0;
            tables = bits.read_bits(15);
            granule.region_count[0] = bits.read_bits(4) as u8;
            granule.region_count[1] = bits.read_bits(3) as u8;
            granule.region_count[2] = 255;
        }
        granule.table_select[0] = (tables >> 10) as u8;
        granule.table_select[1] = ((tables >> 5) & 31) as u8;
        granule.table_select[2] = (tables & 31) as u8;
        granule.preflag = if mpeg1 {
            bits.read_bits(1) as u8
        } else {
            (granule.scalefac_compress >= 500) as u8
        };
        granule.scalefac_scale = bits.read_bits(1) as u8;
        granule.count1_table = bits.read_bits(1) as u8;
        granule.scfsi = ((scfsi >> 12) & 15) as u8;
        scfsi <<= 4;
    }

    if part_23_sum + bits.position > bits.limit + main_data_begin * 8 {
        return None;
    }
    Some(main_data_begin)
}

pub(crate) fn decode_granule(
    header: &FrameHeader,
    overlap: &mut [[f32; 288]; 2],
    scratch: &mut Scratch,
    bits: &mut BitReader,
    granule_base: usize,
    channels: usize,
) {
    let Scratch {
        granules,
        work,
        synthesis,
        intensity_positions,
    } = scratch;
    let (samples, scalefactors) = work.split_at_mut(GRANULE_SAMPLES);
    let scalefactors: &mut [f32; 40] = scalefactors
        .try_into()
        .expect("WORK_BUFFER is GRANULE_SAMPLES plus the 40 scalefactor slots");

    for ch in 0..channels {
        let info = &granules[granule_base + ch];
        let granule_limit = bits.position + info.part_23_length as i32;
        decode_scalefactors(header, &mut intensity_positions[ch], bits, info, scalefactors, ch);
        huffman(
            &mut samples[576 * ch..576 * ch + 576],
            bits,
            info,
            scalefactors,
            granule_limit,
        );
    }

    if header.is_intensity_stereo() {
        let next = granules[(granule_base + 1).min(3)];
        intensity_stereo(
            samples,
            &mut intensity_positions[1],
            &granules[granule_base],
            &next,
            header,
        );
    } else if header.is_ms_stereo() {
        midside_stereo(samples, 0, 576);
    }

    for ch in 0..channels {
        let info = &granules[granule_base + ch];
        let mut aa_bands = 31;
        let long_band_count =
            (if info.mixed_block_flag != 0 { 2 } else { 0 }) << ((header.scalefactor_table_index() == 2) as u32);

        if info.short_band_count != 0 {
            aa_bands = long_band_count as i32 - 1;
            reorder(
                &mut work[..],
                576 * ch + long_band_count * 18,
                &mut synthesis[..],
                &info.scalefactor_bands[info.long_band_count as usize..],
            );
        }
        let channel = &mut work[576 * ch..576 * ch + 576];

        antialias(channel, aa_bands);
        imdct_gr(channel, &mut overlap[ch], info.block_type, long_band_count);
        change_sign(channel);
    }
}
