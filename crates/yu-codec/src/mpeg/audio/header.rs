use crate::mpeg::audio::tables::HALFRATE;

const SAMPLE_RATES: [u32; 3] = [44100, 48000, 32000];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct FrameHeader([u8; 4]);

impl FrameHeader {
    pub(crate) const LEN: usize = 4;

    pub(crate) fn parse(input: &[u8]) -> Option<FrameHeader> {
        let bytes: [u8; Self::LEN] = input.get(..Self::LEN)?.try_into().ok()?;
        let header = FrameHeader(bytes);
        header.is_valid().then_some(header)
    }

    fn is_valid(&self) -> bool {
        self.0[0] == 0xff
            && ((self.0[1] & 0xf0) == 0xf0 || (self.0[1] & 0xfe) == 0xe2)
            && self.layer_code() != 0
            && self.bitrate_index() != 15
            && self.sample_rate_index() != 3
    }

    pub(crate) fn matches(&self, next: &[u8]) -> bool {
        let Some(next) = Self::parse(next) else {
            return false;
        };
        ((self.0[1] ^ next.0[1]) & 0xfe) == 0
            && ((self.0[2] ^ next.0[2]) & 0x0c) == 0
            && self.is_free_format() == next.is_free_format()
    }

    pub(crate) fn is_mono(&self) -> bool {
        self.0[3] & 0xc0 == 0xc0
    }

    pub(crate) fn is_ms_stereo(&self) -> bool {
        self.0[3] & 0xe0 == 0x60
    }

    pub(crate) fn has_ms_stereo_bit(&self) -> bool {
        self.0[3] & 0x20 != 0
    }

    pub(crate) fn is_intensity_stereo(&self) -> bool {
        self.0[3] & 0x10 != 0
    }

    pub(crate) fn is_free_format(&self) -> bool {
        self.0[2] & 0xf0 == 0
    }

    pub(crate) fn has_crc(&self) -> bool {
        self.0[1] & 1 == 0
    }

    pub(crate) fn has_padding(&self) -> bool {
        self.0[2] & 0x2 != 0
    }

    pub(crate) fn is_mpeg1(&self) -> bool {
        self.0[1] & 0x8 != 0
    }

    fn is_mpeg1_or_2(&self) -> bool {
        self.0[1] & 0x10 != 0
    }

    pub(crate) fn stereo_mode(&self) -> u32 {
        u32::from((self.0[3] >> 6) & 3)
    }

    pub(crate) fn stereo_mode_extension(&self) -> u32 {
        u32::from((self.0[3] >> 4) & 3)
    }

    fn layer_code(&self) -> u32 {
        u32::from((self.0[1] >> 1) & 3)
    }

    pub(crate) fn layer(&self) -> u32 {
        4 - self.layer_code()
    }

    pub(crate) fn is_layer_1(&self) -> bool {
        self.0[1] & 0x6 == 0x6
    }

    fn is_layer_3_short_granule(&self) -> bool {
        self.0[1] & 0xe == 0x2
    }

    pub(crate) fn bitrate_index(&self) -> u32 {
        u32::from(self.0[2] >> 4)
    }

    pub(crate) fn sample_rate_index(&self) -> u32 {
        u32::from((self.0[2] >> 2) & 3)
    }

    pub(crate) fn scalefactor_table_index(&self) -> u32 {
        let version_bits = ((self.0[1] >> 3) & 1) + ((self.0[1] >> 4) & 1);
        self.sample_rate_index() + u32::from(version_bits) * 3
    }

    pub(crate) fn bitrate_kbps(&self) -> u32 {
        let table = usize::from(self.is_mpeg1());
        let layer = self.layer_code() as usize - 1;
        2 * u32::from(HALFRATE[table][layer][self.bitrate_index() as usize])
    }

    pub(crate) fn sample_rate(&self) -> u32 {
        let shift = u32::from(!self.is_mpeg1()) + u32::from(!self.is_mpeg1_or_2());
        SAMPLE_RATES[self.sample_rate_index() as usize] >> shift
    }

    pub(crate) fn frame_samples(&self) -> u32 {
        if self.is_layer_1() {
            384
        } else {
            1152 >> u32::from(self.is_layer_3_short_granule())
        }
    }

    pub(crate) fn frame_len(&self, free_format_len: i32) -> i32 {
        let mut len = (self.frame_samples() * self.bitrate_kbps() * 125 / self.sample_rate()) as i32;
        if self.is_layer_1() {
            len &= !3;
        }
        if len != 0 { len } else { free_format_len }
    }

    pub(crate) fn padding(&self) -> i32 {
        if self.has_padding() {
            if self.is_layer_1() { 4 } else { 1 }
        } else {
            0
        }
    }
}

pub(crate) fn probe(input: &[u8]) -> Option<(usize, FrameHeader)> {
    for offset in 0..input.len().saturating_sub(FrameHeader::LEN - 1) {
        if let Some(header) = FrameHeader::parse(&input[offset..]) {
            return Some((offset, header));
        }
    }
    None
}

pub(crate) fn frame_length(input: &[u8]) -> Option<(usize, usize)> {
    let (offset, header) = probe(input)?;
    let len = (header.frame_len(0) + header.padding()) as usize;
    (len > 0).then_some((offset, len))
}
