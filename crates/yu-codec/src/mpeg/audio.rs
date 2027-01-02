mod bits;
mod header;
mod layer12;
mod layer3;
mod sync;
mod synth;
mod tables;
use crate::mpeg::audio::bits::BitReader;
use crate::mpeg::audio::header::FrameHeader;
pub(crate) use crate::mpeg::audio::header::frame_length;
pub(crate) use crate::mpeg::audio::header::probe;
use crate::mpeg::audio::layer3::GRANULE_SAMPLES;
use crate::mpeg::audio::layer3::Scratch;
use crate::mpeg::audio::layer3::reservoir::MAIN_DATA_BYTES;
use crate::mpeg::audio::layer3::reservoir::Reservoir;
use crate::mpeg::audio::layer12::ScaleInfo;
use crate::mpeg::audio::sync::find_frame;
use crate::mpeg::audio::synth::synthesize_granule;

pub(crate) const MAX_SAMPLES_PER_FRAME: usize = 1152 * 2;

const LAYER_III: u32 = 3;

pub(crate) fn probe_sample_rate(input: &[u8]) -> Option<u32> {
    probe(input).map(|(_, header)| header.sample_rate())
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Decoded {
    pub(crate) samples: usize,

    pub(crate) consumed: usize,

    pub(crate) sample_rate: u32,

    pub(crate) channels: u32,
}

pub(crate) struct Decoder {
    mdct_overlap: [[f32; 288]; 2],

    filterbank: [f32; 960],

    reservoir: Reservoir,

    free_format_len: i32,

    last_header: Option<FrameHeader>,

    scratch: Box<Scratch>,

    main_data: Box<[u8; MAIN_DATA_BYTES]>,
}

impl Default for Decoder {
    fn default() -> Decoder {
        Decoder::new()
    }
}

impl Decoder {
    pub(crate) fn resident_bytes(&self) -> usize {
        size_of::<Self>() + size_of::<Scratch>() + MAIN_DATA_BYTES
    }

    pub(crate) fn new() -> Decoder {
        Decoder {
            mdct_overlap: [[0.0; 288]; 2],
            filterbank: [0.0; 960],
            reservoir: Reservoir::new(),
            free_format_len: 0,
            last_header: None,
            scratch: Box::new(Scratch::new()),
            main_data: Box::new([0; MAIN_DATA_BYTES]),
        }
    }

    fn reset(&mut self) {
        self.mdct_overlap = [[0.0; 288]; 2];
        self.filterbank = [0.0; 960];
        self.reservoir = Reservoir::new();
        self.free_format_len = 0;
        self.last_header = None;
    }

    pub(crate) fn decode_frame(&mut self, input: &[u8], pcm: &mut [f32; MAX_SAMPLES_PER_FRAME]) -> Decoded {
        let mut decoded = Decoded::default();
        let mut offset = 0;
        let mut frame_len = 0;
        if let Some(header) = self.last_header
            && input.len() > FrameHeader::LEN
        {
            frame_len = header.frame_len(self.free_format_len) + header.padding();
            let end = frame_len as usize;
            if end != input.len() && (end + FrameHeader::LEN > input.len() || !header.matches(&input[end..])) {
                frame_len = 0;
            }
        }
        if frame_len == 0 {
            self.reset();
            (offset, frame_len) = find_frame(input, &mut self.free_format_len);
            if frame_len == 0 || offset + frame_len as usize > input.len() {
                decoded.consumed = offset;
                return decoded;
            }
        }
        let frame = &input[offset..offset + frame_len as usize];
        let Some(header) = FrameHeader::parse(frame) else {
            decoded.consumed = offset + frame.len();
            return decoded;
        };
        self.last_header = Some(header);
        decoded.consumed = offset + frame.len();
        decoded.channels = u32::from(!header.is_mono()) + 1;
        decoded.sample_rate = header.sample_rate();
        let channels = decoded.channels as usize;
        let mut bits = BitReader::new(&frame[FrameHeader::LEN..], frame_len - FrameHeader::LEN as i32);
        if header.has_crc() {
            bits.read_bits(16);
        }
        let mut success = true;
        if header.layer() == LAYER_III {
            let Some(main_data_begin) = layer3::read_side_info(&mut bits, &mut self.scratch.granules, &header) else {
                self.last_header = None;
                return decoded;
            };
            let (restored, main_bytes) = self.reservoir.restore(&bits, &mut self.main_data[..], main_data_begin);
            success = restored;
            let mut main_bits = BitReader::new(&self.main_data[..], main_bytes);
            if success {
                let granules = if header.is_mpeg1() { 2 } else { 1 };
                let mut pcm_at = 0;
                for granule in 0..granules {
                    self.scratch.work[..GRANULE_SAMPLES].fill(0.0);
                    layer3::decode_granule(
                        &header,
                        &mut self.mdct_overlap,
                        &mut self.scratch,
                        &mut main_bits,
                        granule * channels,
                        channels,
                    );
                    synthesize_granule(
                        &mut self.filterbank,
                        &mut self.scratch.work[..GRANULE_SAMPLES],
                        18,
                        channels,
                        pcm,
                        pcm_at,
                        &mut self.scratch.synthesis,
                    );
                    pcm_at += 576 * channels;
                }
            }
            let (position, limit) = (main_bits.position, main_bits.limit);
            self.reservoir.save(&self.main_data[..], position, limit);
        } else {
            let mut scale_info = ScaleInfo::new();
            layer12::read_allocation(&header, &mut bits, &mut scale_info);
            self.scratch.work[..GRANULE_SAMPLES].fill(0.0);
            let group_size = (header.layer() | 1) as usize;
            let mut pcm_at = 0;
            let mut filled = 0;
            for part in 0..3 {
                filled += layer12::dequantize_granule(
                    &mut self.scratch.work[..GRANULE_SAMPLES],
                    filled,
                    &mut bits,
                    &scale_info,
                    group_size,
                );
                if filled == 12 {
                    filled = 0;
                    layer12::apply_scale_factors(&scale_info, part, &mut self.scratch.work[..GRANULE_SAMPLES]);
                    synthesize_granule(
                        &mut self.filterbank,
                        &mut self.scratch.work[..GRANULE_SAMPLES],
                        12,
                        channels,
                        pcm,
                        pcm_at,
                        &mut self.scratch.synthesis,
                    );
                    self.scratch.work[..GRANULE_SAMPLES].fill(0.0);
                    pcm_at += 384 * channels;
                }
                if bits.position > bits.limit {
                    self.last_header = None;
                    return decoded;
                }
            }
        }
        decoded.samples = if success { header.frame_samples() as usize } else { 0 };
        decoded
    }
}
