#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovieCodec {
    Missing,
    Mpeg1,
    Mpeg2,
    Other,
}

pub const PACK_START_CODE: [u8; 4] = [0x00, 0x00, 0x01, 0xba];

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
    } else if fifth & 0xc0 == 0x40 {
        MovieCodec::Mpeg2
    } else {
        MovieCodec::Other
    }
}

pub const PROBE_BYTES: usize = 5;
