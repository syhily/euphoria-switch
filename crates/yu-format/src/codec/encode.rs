use yu_diag::Boundary;
use yu_diag::Diag;

use super::decode::decode_back_map;
use crate::code;
use crate::codec::Codec;

impl Codec {
    pub fn encode_char(self, ch: char) -> Option<u16> {
        let u = u32::from(ch);
        if u < 0x80 {
            return Some(u as u16);
        }
        let text = ch.to_string();
        let (bytes, _, had_errors) = self.encoding()?.encode(&text);
        if !had_errors {
            match bytes.as_ref() {
                [single] if *single >= 0x80 => return Some(u16::from(*single)),
                [lead, trail] => return Some(u16::from(*lead) | (u16::from(*trail) << 8)),
                _ => {}
            }
        }
        decode_back_map(self).get(&ch).copied()
    }

    #[must_use]
    pub fn can_encode(self, ch: char) -> bool {
        self == Codec::Utf8 || self.encode_char(ch).is_some()
    }

    pub fn encode(self, text: &str, origin: &[u8]) -> Result<Vec<u8>, Diag> {
        if self == Codec::Utf8 {
            return Ok(text.as_bytes().to_vec());
        }
        let mut out = Vec::with_capacity(text.len());
        for (index, ch) in text.char_indices() {
            match self.encode_char(ch) {
                Some(code) => push_code(&mut out, code),
                None => {
                    return Err(Diag::fatal(code::CODEC_INVALID, Boundary::Format)
                        .at_data(origin, index as u64)
                        .with_detail(format!(
                            "character U+{:04X} ({ch:?}) is not mappable in {}",
                            u32::from(ch),
                            self.as_str()
                        )));
                }
            }
        }
        Ok(out)
    }

    #[must_use]
    pub fn encode_lossy(self, text: &str) -> Vec<u8> {
        if self == Codec::Utf8 {
            return text.as_bytes().to_vec();
        }
        let mut out = Vec::with_capacity(text.len());
        for ch in text.chars() {
            match self.encode_char(ch) {
                Some(code) => push_code(&mut out, code),
                None => out.push(b'?'),
            }
        }
        out
    }
}

fn push_code(out: &mut Vec<u8>, code: u16) {
    if code < 0x100 {
        out.push(code as u8);
    } else {
        out.push(code as u8);
        out.push((code >> 8) as u8);
    }
}
