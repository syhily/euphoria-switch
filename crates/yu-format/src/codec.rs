pub mod auto;

use std::collections::HashMap;
use std::sync::OnceLock;

use encoding_rs::BIG5;
use encoding_rs::DecoderResult;
use encoding_rs::EUC_KR;
use encoding_rs::Encoding;
use encoding_rs::GBK;
use encoding_rs::SHIFT_JIS;
use encoding_rs::WINDOWS_1252;
use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;

const fn utf8_width(byte: u8) -> Option<usize> {
    match byte {
        0xc2..=0xdf => Some(2),
        0xe0..=0xef => Some(3),
        0xf0..=0xf4 => Some(4),
        _ => None,
    }
}

fn invalid(origin: &[u8], at: usize, detail: &str) -> Diag {
    Diag::fatal(code::CODEC_INVALID, Boundary::Format)
        .at_data(origin, at as u64)
        .with_detail(detail.to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Codec {
    Cp932,
    Gbk,
    Big5,
    Cp949,
    Cp1252,
    Utf8,
}

impl Codec {
    pub const ALL: [Codec; 6] = [
        Codec::Cp932,
        Codec::Gbk,
        Codec::Big5,
        Codec::Cp949,
        Codec::Cp1252,
        Codec::Utf8,
    ];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Codec::Cp932 => "cp932",
            Codec::Gbk => "gbk",
            Codec::Big5 => "big5",
            Codec::Cp949 => "cp949",
            Codec::Cp1252 => "cp1252",
            Codec::Utf8 => "utf8",
        }
    }

    #[must_use]
    pub const fn is_lead(self, byte: u8) -> bool {
        match self {
            Codec::Cp932 => matches!(byte, 0x81..=0x9F | 0xE0..=0xFC),

            Codec::Gbk | Codec::Big5 | Codec::Cp949 => matches!(byte, 0x81..=0xfe),

            Codec::Cp1252 => false,

            Codec::Utf8 => matches!(byte, 0xc2..=0xf4),
        }
    }

    #[must_use]
    pub const fn is_trail(self, byte: u8) -> bool {
        match self {
            Codec::Cp932 => matches!(byte, 0x40..=0xfc) && byte != 0x7f,
            Codec::Gbk => matches!(byte, 0x40..=0x7E | 0x80..=0xFE),
            Codec::Big5 => matches!(byte, 0x40..=0x7E | 0xA1..=0xFE),
            Codec::Cp949 => matches!(byte, 0x41..=0x5A | 0x61..=0x7A | 0x81..=0xFE),

            Codec::Cp1252 => false,
            Codec::Utf8 => matches!(byte, 0x80..=0xbf),
        }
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
        match self {
            Codec::Cp1252 => 1,
            Codec::Utf8 => utf8_width(byte).unwrap_or(1),
            _ => {
                if self.is_lead(byte) && i + 1 < bytes.len() {
                    2
                } else {
                    1
                }
            }
        }
    }

    #[must_use]
    pub fn unit_len_at(self, bytes: &[u8], i: usize) -> usize {
        if i >= bytes.len() {
            return 0;
        }
        self.next_char(bytes, i)
            .map_or(1, |(_, width)| width.clamp(1, 4).min(bytes.len() - i))
    }

    #[must_use]
    pub fn next_char(self, bytes: &[u8], i: usize) -> Option<(char, usize)> {
        let byte = *bytes.get(i)?;
        if byte < 0x80 {
            return Some((byte as char, 1));
        }
        if self == Codec::Utf8 {
            let width = utf8_width(byte)?;
            let text = std::str::from_utf8(bytes.get(i..i + width)?).ok()?;
            return Some((text.chars().next()?, width));
        }
        let encoding = self.encoding()?;
        if let Some(ch) = decode_one(encoding, &bytes[i..i + 1]) {
            return Some((ch, 1));
        }
        let pair = bytes.get(i..i + 2)?;
        decode_one(encoding, pair).map(|ch| (ch, 2))
    }

    pub fn from_name(name: &str) -> Result<Self, Diag> {
        match name {
            "cp932" | "sjis" | "shift_jis" => Ok(Codec::Cp932),
            "gbk" | "cp936" | "gb2312" => Ok(Codec::Gbk),
            "big5" | "cp950" | "big-5" => Ok(Codec::Big5),
            "cp949" | "uhc" | "euc-kr" | "euckr" | "ks_c_5601-1987" | "kr" => Ok(Codec::Cp949),
            "cp1252" | "windows-1252" | "win1252" => Ok(Codec::Cp1252),
            "utf8" | "utf-8" => Ok(Codec::Utf8),
            other => Err(Diag::fatal(code::CODEC_NAME, Boundary::Format).with_detail(format!(
                "unknown codec `{other}`; available: {}",
                Codec::ALL.iter().map(|c| c.as_str()).collect::<Vec<_>>().join(", ")
            ))),
        }
    }

    fn encoding(self) -> Option<&'static Encoding> {
        match self {
            Codec::Cp932 => Some(SHIFT_JIS),
            Codec::Gbk => Some(GBK),
            Codec::Big5 => Some(BIG5),
            Codec::Cp949 => Some(EUC_KR),
            Codec::Cp1252 => Some(WINDOWS_1252),
            Codec::Utf8 => None,
        }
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
