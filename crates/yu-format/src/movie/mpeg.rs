#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovieCodec {
    Missing,
    Mpeg1,
    Mpeg2,
    Other,
}

pub const PACK_START_CODE: [u8; 4] = [0x00, 0x00, 0x01, 0xba];

pub const PROBE_BYTES: usize = 5;

pub const AUDIO_STREAM_FIRST: u8 = 0xc0;

pub const AUDIO_STREAM_LAST: u8 = 0xdf;

pub const MPEG_AUDIO_LAYER_III: u8 = 3;

const START_CODE: [u8; 3] = [0x00, 0x00, 0x01];

const PACK_START: u8 = 0xba;

const SYSTEM_START: u8 = 0xbb;

const PROGRAM_END: u8 = 0xb9;

const PADDING_STREAM: u8 = 0xbc;

const MPEG2_PACK_MARKER: u8 = 0x40;

const STD_BUFFER_PRESENT: u32 = 0b01;

const STD_BUFFER_BITS: usize = 14;

const MARKER_PREFIX: u32 = 0b00;

const MARKER_BITS: usize = 4;

const PTS_ONLY: u32 = 0b10;

const PTS_AND_DTS: u32 = 0b11;

const NO_TIMESTAMP: u32 = 0b00;

const PTS_BITS: usize = 40;

const DTS_BITS: usize = 40;

const STUFFING_BITS: usize = 4;

const AUDIO_SYNC: u8 = 0xff;

#[must_use]
pub fn probe_codec(head: &[u8]) -> MovieCodec {
    if head.len() < 4 || head[..4] != PACK_START_CODE {
        return MovieCodec::Other;
    }
    let Some(&fifth) = head.get(4) else {
        return MovieCodec::Other;
    };
    if fifth & 0xf0 == 0x20 {
        MovieCodec::Mpeg1
    } else if fifth & 0xc0 == MPEG2_PACK_MARKER {
        MovieCodec::Mpeg2
    } else {
        MovieCodec::Other
    }
}

#[must_use]
pub fn is_audio_stream(id: u8) -> bool {
    (AUDIO_STREAM_FIRST..=AUDIO_STREAM_LAST).contains(&id)
}

pub fn pes_packets(bytes: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    let mut at = 0usize;
    std::iter::from_fn(move || {
        while bytes.len().saturating_sub(at) >= 6 {
            if bytes[at..at + 3] != START_CODE {
                at += 1;
                continue;
            }
            let id = bytes[at + 3];
            let body = at + 4;
            match id {
                PACK_START => at = body + pack_header_len(bytes[body]),
                SYSTEM_START | PADDING_STREAM => at = body + 2 + usize::from(be16(&bytes[body..])),
                PROGRAM_END => return None,
                _ => {
                    let (payload, next) = pes_payload(bytes, body)?;
                    at = next;
                    return Some((id, payload));
                }
            }
        }
        None
    })
}

#[must_use]
pub fn audio_stream_layer(bytes: &[u8]) -> Option<u8> {
    let (_, payload) = pes_packets(bytes).find(|(id, _)| is_audio_stream(*id))?;
    let (sync, header) = (*payload.first()?, *payload.get(1)?);
    if sync != AUDIO_SYNC || header & 0xe0 != 0xe0 {
        return None;
    }
    Some(match (header >> 1) & 0x03 {
        0b01 => MPEG_AUDIO_LAYER_III,
        0b10 => 2,
        _ => 1,
    })
}

#[must_use]
pub fn audio_elementary_stream(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut chosen = None;
    let mut out = Vec::new();
    for (id, payload) in pes_packets(bytes) {
        if !is_audio_stream(id) {
            continue;
        }
        match chosen {
            None => chosen = Some(id),
            Some(current) if current == id => {}
            Some(_) => continue,
        }
        out.extend_from_slice(payload);
    }
    chosen?;
    (!out.is_empty()).then_some(out)
}

fn pack_header_len(marker: u8) -> usize {
    if marker & 0xc0 == MPEG2_PACK_MARKER { 10 } else { 8 }
}

fn be16(bytes: &[u8]) -> u16 {
    u16::from_be_bytes([bytes[0], bytes[1]])
}

fn next_start_code(bytes: &[u8], from: usize) -> usize {
    (from + 1..bytes.len().saturating_sub(2))
        .find(|&i| bytes[i..i + 3] == START_CODE)
        .unwrap_or(bytes.len())
}

fn pes_payload(bytes: &[u8], at: usize) -> Option<(&[u8], usize)> {
    let length = usize::from(be16(bytes.get(at..at + 2)?));
    let start = at + 2;
    let end = match length {
        0 => next_start_code(bytes, start),
        length => (start + length).min(bytes.len()),
    };
    let stuffing = bytes[start..end].iter().take_while(|&&byte| byte == 0xff).count();
    let mut bits = Bits {
        bytes,
        pos: (start + stuffing) * 8,
        end,
    };
    // ISO/IEC 11172-1 §2.4.6.2 packet header: optional `01` STD buffer scale/size (14 bits), then the
    // 4-bit PTS/DTS marker followed by 5 bytes PTS, 5 bytes PTS + 5 bytes DTS, or 4 stuffing bits.
    // A leading `10` is the MPEG-2 PES header dialect, which this walker does not parse.
    match bits.take(2) {
        Some(STD_BUFFER_PRESENT) => {
            bits.skip(STD_BUFFER_BITS)?;
            if bits.take(2) != Some(MARKER_PREFIX) {
                return None;
            }
        }
        Some(MARKER_PREFIX) => {}
        _ => return None,
    }
    let skip = match bits.take(2)? {
        PTS_ONLY => PTS_BITS - MARKER_BITS,
        PTS_AND_DTS => PTS_BITS + DTS_BITS - MARKER_BITS,
        NO_TIMESTAMP => STUFFING_BITS,
        _ => return None,
    };
    bits.skip(skip)?;
    let payload = bits.pos.div_ceil(8);
    Some((bytes.get(payload.min(end)..end)?, end))
}

struct Bits<'a> {
    bytes: &'a [u8],

    pos: usize,

    end: usize,
}

impl Bits<'_> {
    fn take(&mut self, count: usize) -> Option<u32> {
        let mut value = 0u32;
        for _ in 0..count {
            let index = self.pos / 8;
            if index >= self.end {
                return None;
            }
            let byte = self.bytes[index];
            value = (value << 1) | u32::from((byte >> (7 - self.pos % 8)) & 1);
            self.pos += 1;
        }
        Some(value)
    }

    fn skip(&mut self, count: usize) -> Option<()> {
        self.take(count).map(|_| ())
    }
}
