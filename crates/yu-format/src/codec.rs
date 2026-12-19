pub mod auto;
mod decode;
mod encode;

use std::collections::HashMap;
use std::sync::OnceLock;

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

use decode::decode_one;
use encoding_rs::BIG5;
use encoding_rs::DecoderResult;
use encoding_rs::EUC_KR;
use encoding_rs::Encoding;
use encoding_rs::GBK;
use encoding_rs::SHIFT_JIS;
use encoding_rs::WINDOWS_1252;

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

    #[must_use]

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
}
