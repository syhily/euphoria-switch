use std::collections::HashMap;
use std::sync::OnceLock;

use encoding_rs::DecoderResult;
use encoding_rs::Encoding;
use yu_diag::Diag;

use crate::Codec;
use crate::codec::invalid;
impl Codec {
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

    #[must_use]

    pub fn decode(self, bytes: &[u8], origin: &[u8]) -> Result<String, Diag> {
        if self == Codec::Utf8 {
            return match std::str::from_utf8(bytes) {
                Ok(text) => Ok(text.to_string()),
                Err(error) => {
                    let at = error.valid_up_to();
                    Err(invalid(
                        origin,
                        at,
                        &format!(
                            "invalid or incomplete UTF-8 sequence starting at 0x{:02X}",
                            bytes.get(at).copied().unwrap_or(0)
                        ),
                    ))
                }
            };
        }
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

pub(super) fn decode_back_map(codec: Codec) -> &'static HashMap<char, u16> {
    static MAPS: [OnceLock<HashMap<char, u16>>; 5] = [const { OnceLock::new() }; 5];
    let index = match codec {
        Codec::Cp932 => 0,
        Codec::Gbk => 1,
        Codec::Big5 => 2,
        Codec::Cp949 => 3,
        Codec::Cp1252 => 4,
        Codec::Utf8 => unreachable!("UTF-8 is never encoded through a code page map"),
    };
    MAPS[index].get_or_init(|| {
        let mut map = HashMap::new();
        for lead in 0x80u8..=0xff {
            if let Some((ch, _)) = codec.next_char(&[lead], 0) {
                map.entry(ch).or_insert(u16::from(lead));
            }
            if !codec.is_lead(lead) {
                continue;
            }
            for trail in 0x00u8..=0xff {
                if let Some((ch, _)) = codec.next_char(&[lead, trail], 0) {
                    map.entry(ch).or_insert(u16::from(lead) | (u16::from(trail) << 8));
                }
            }
        }
        map
    })
}
