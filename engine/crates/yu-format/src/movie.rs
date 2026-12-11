use crate::code;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovieCodec {
   
    Missing,
   
    Mpeg1,
   
    Mpeg2,
   
    Other,
}

impl MovieCodec {
   
    #[must_use]
    pub fn official_code(self) -> i64 {
        match self {
            Self::Missing => 0,
            Self::Mpeg1 => 1,
            Self::Mpeg2 => 2,
            Self::Other => 0xFF,
        }
    }

   
    #[must_use]
    pub fn from_official(code: i64) -> Self {
        match code {
            0 => Self::Missing,
            1 => Self::Mpeg1,
            2 => Self::Mpeg2,
            _ => Self::Other,
        }
    }
}

pub const PACK_START_CODE: [u8; 4] = [0x00, 0x00, 0x01, 0xBA];

#[must_use]
pub fn probe_codec(head: &[u8]) -> MovieCodec {
    if head.len() < 4 || head[..4] != PACK_START_CODE {
        return MovieCodec::Other;
    }
    let Some(&fifth) = head.get(4) else {
       
        return MovieCodec::Other;
    };
    if fifth & 0xF0 == 0x20 {
        MovieCodec::Mpeg1
    } else if fifth & 0xC0 == 0x40 {
        MovieCodec::Mpeg2
    } else {
        MovieCodec::Other
    }
}

pub const PROBE_BYTES: usize = 5;

#[allow(dead_code)]
pub(crate) const PROBE_ERROR: &str = code::TRUNCATED;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mpeg1_pack_header() {
       
        assert_eq!(
            probe_codec(&[0x00, 0x00, 0x01, 0xBA, 0x21]),
            MovieCodec::Mpeg1
        );
       
        assert_eq!(
            probe_codec(&[0x00, 0x00, 0x01, 0xBA, 0x2F]),
            MovieCodec::Mpeg1
        );
    }

    #[test]
    fn mpeg2_pack_header() {
        assert_eq!(
            probe_codec(&[0x00, 0x00, 0x01, 0xBA, 0x44]),
            MovieCodec::Mpeg2
        );
    }

    #[test]
    fn other_and_truncated() {
       
        assert_eq!(probe_codec(b"RIFF\x00\x00\x00\x00AVI "), MovieCodec::Other);
       
        assert_eq!(
            probe_codec(&[0x00, 0x00, 0x01, 0xBA]),
            MovieCodec::Other
        );
        assert_eq!(probe_codec(b""), MovieCodec::Other);
    }

    #[test]
    fn official_codes_round_trip() {
        for code in [0i64, 1, 2, 0xFF] {
            assert_eq!(MovieCodec::from_official(code).official_code(), code);
        }
        assert_eq!(MovieCodec::Other.official_code(), 255);
    }

   
    #[test]
    fn sdk_sample_is_mpeg1() {
        let Ok(root) = std::env::var("YURIS_SAMPLE_SDK0495") else {
            if std::env::var("YURIS_REQUIRE_SAMPLES").ok().as_deref() == Some("1") {
                panic!("YURIS_REQUIRE_SAMPLES=1 but YURIS_SAMPLE_SDK0495 is not set");
            }
            return;
        };
        let path = format!("{root}/data/pac/op_movie.mpg");
        let Ok(bytes) = std::fs::read(&path) else {
            if std::env::var("YURIS_REQUIRE_SAMPLES").ok().as_deref() == Some("1") {
                panic!("YURIS_REQUIRE_SAMPLES=1 but {path} is missing");
            }
            return;
        };
        let head = &bytes[..bytes.len().min(PROBE_BYTES)];
        assert_eq!(probe_codec(head), MovieCodec::Mpeg1, "{path}");
    }
}
