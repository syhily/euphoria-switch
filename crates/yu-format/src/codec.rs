use std::collections::HashMap;
use std::sync::OnceLock;

use encoding_rs::DecoderResult;
use encoding_rs::Encoding;
use encoding_rs::SHIFT_JIS;
use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;

fn invalid(origin: &[u8], at: usize, detail: &str) -> Diag {
    Diag::fatal(code::CODEC_INVALID, Boundary::Format)
        .at_data(origin, at as u64)
        .with_detail(detail.to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Codec;

pub const CODEC: Codec = Codec;

impl Codec {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        "cp932"
    }

    #[must_use]
    pub const fn is_lead(self, byte: u8) -> bool {
        matches!(byte, 0x81..=0x9F | 0xE0..=0xFC)
    }

    #[must_use]
    pub const fn is_trail(self, byte: u8) -> bool {
        matches!(byte, 0x40..=0xfc) && byte != 0x7f
    }

    #[must_use]
    pub const fn forms_two_byte(self, lead: u8, next: u8) -> bool {
        self.is_lead(lead) && self.is_trail(next)
    }

    #[must_use]
    pub fn char_len_at(self, bytes: &[u8], i: usize) -> usize {
        let Some(&byte) = bytes.get(i) else {
            return 1;
        };
        if self.is_lead(byte) && i + 1 < bytes.len() {
            2
        } else {
            1
        }
    }

    #[must_use]
    pub fn unit_len_at(self, bytes: &[u8], i: usize) -> usize {
        if i >= bytes.len() {
            return 0;
        }
        self.next_char(bytes, i)
            .map_or(1, |(_, width)| width)
            .min(bytes.len() - i)
    }

    #[must_use]
    pub fn next_char(self, bytes: &[u8], i: usize) -> Option<(char, usize)> {
        let byte = *bytes.get(i)?;
        if byte < 0x80 {
            return Some((byte as char, 1));
        }
        if let Some(ch) = decode_one(SHIFT_JIS, &bytes[i..i + 1]) {
            return Some((ch, 1));
        }
        let pair = bytes.get(i..i + 2)?;
        decode_one(SHIFT_JIS, pair).map(|ch| (ch, 2))
    }

    pub fn decode_lossy(self, bytes: &[u8]) -> (Vec<char>, usize) {
        let mut chars = Vec::with_capacity(bytes.len());
        let mut invalid = 0usize;
        let mut i = 0usize;
        while i < bytes.len() {
            if let Some((ch, width)) = self.next_char(bytes, i) {
                chars.push(ch);
                i += width;
            } else {
                chars.push(char::REPLACEMENT_CHARACTER);
                invalid += 1;
                i += self.char_len_at(bytes, i).min(bytes.len() - i);
            }
        }
        (chars, invalid)
    }

    pub fn decode(self, bytes: &[u8], origin: &[u8]) -> Result<String, Diag> {
        let mut out = String::with_capacity(bytes.len());
        let mut i = 0usize;
        while i < bytes.len() {
            match self.next_char(bytes, i) {
                Some((ch, width)) => {
                    out.push(ch);
                    i += width;
                }
                None => {
                    return Err(invalid(
                        origin,
                        i,
                        &format!("invalid or incomplete byte sequence starting at 0x{:02X}", bytes[i]),
                    ));
                }
            }
        }
        Ok(out)
    }

    pub fn encode_char(self, ch: char) -> Option<u16> {
        let u = u32::from(ch);
        if u < 0x80 {
            return Some(u as u16);
        }
        let text = ch.to_string();
        let (bytes, _, had_errors) = SHIFT_JIS.encode(&text);
        if !had_errors {
            match bytes.as_ref() {
                [single] if *single >= 0x80 => return Some(u16::from(*single)),
                [lead, trail] => return Some(u16::from(*lead) | (u16::from(*trail) << 8)),
                _ => {}
            }
        }
        decode_back_map().get(&ch).copied()
    }

    #[must_use]
    pub fn can_encode(self, ch: char) -> bool {
        self.encode_char(ch).is_some()
    }

    pub fn encode(self, text: &str, origin: &[u8]) -> Result<Vec<u8>, Diag> {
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

pub(super) fn decode_one(encoding: &'static Encoding, bytes: &[u8]) -> Option<char> {
    let mut decoder = encoding.new_decoder_without_bom_handling();
    let mut buf = [0u8; 4];
    let (result, _, written) = decoder.decode_to_utf8_without_replacement(bytes, &mut buf, true);
    if !matches!(result, DecoderResult::InputEmpty) {
        return None;
    }
    let mut chars = std::str::from_utf8(&buf[..written]).ok()?.chars();
    let first = chars.next()?;
    chars.next().is_none().then_some(first)
}

fn decode_back_map() -> &'static HashMap<char, u16> {
    static MAP: OnceLock<HashMap<char, u16>> = OnceLock::new();
    MAP.get_or_init(|| {
        let codec = Codec;
        let mut map = HashMap::new();
        for lead in 0x80u8..=0xff {
            if let Some((ch, _)) = codec.next_char(&[lead], 0) {
                map.entry(ch).or_insert_with(|| u16::from(lead));
            }
            if !codec.is_lead(lead) {
                continue;
            }
            for trail in 0x00u8..=0xff {
                if let Some((ch, _)) = codec.next_char(&[lead, trail], 0) {
                    map.entry(ch)
                        .or_insert_with(|| u16::from(lead) | (u16::from(trail) << 8));
                }
            }
        }
        map
    })
}

fn push_code(out: &mut Vec<u8>, code: u16) {
    if code < 0x100 {
        out.push(code as u8);
    } else {
        out.push(code as u8);
        out.push((code >> 8) as u8);
    }
}
