use super::*;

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
        let (unit, width) = match self {
            Codec::Cp932 => CP932_TABLE.step(bytes, i),
            Codec::Gbk => GBK_TABLE.step(bytes, i),
            Codec::Big5 => BIG5_TABLE.step(bytes, i),
            Codec::Cp949 => CP949_TABLE.step(bytes, i),
            Codec::Cp1252 => CP1252_TABLE.step(bytes, i),
            Codec::Utf8 => unreachable!("UTF-8 is handled separately above"),
        }?;
        Some((char::from_u32(u32::from(unit))?, width))
    }

    #[must_use]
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
    pub fn encode_char(self, ch: char) -> Option<u16> {
        let u = u32::from(ch);
        if u < 0x80 {
            return Some(u as u16);
        }
        if self == Codec::Utf8 {
            return None;
        }
        encode_map(self).get(&ch).copied()
    }

    #[must_use]
    pub fn can_encode(self, ch: char) -> bool {
        if self == Codec::Utf8 {
            return true;
        }
        ch.is_ascii() || encode_map(self).contains_key(&ch)
    }

    pub fn from_name(name: &str) -> Result<Self, Diag> {
        match name {
            "cp932" | "sjis" | "shift_jis" => Ok(Codec::Cp932),
            "gbk" | "cp936" | "gb2312" => Ok(Codec::Gbk),
            "big5" | "cp950" | "big-5" => Ok(Codec::Big5),
            "cp949" | "uhc" | "euc-kr" | "euckr" | "ks_c_5601-1987" | "kr" => Ok(Codec::Cp949),
            "cp1252" | "windows-1252" | "win1252" => Ok(Codec::Cp1252),
            "utf8" | "utf-8" => Ok(Codec::Utf8),
            other => Err(
                Diag::fatal(code::CODEC_NAME, Boundary::Format).with_detail(format!(
                    "unknown codec `{other}`; available: {}",
                    Codec::ALL
                        .iter()
                        .map(|c| c.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )),
            ),
        }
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
            let b = bytes[i];
            if b < 0x80 {
                out.push(b as char);
                i += 1;
                continue;
            }
            let step = match self {
                Codec::Cp932 => CP932_TABLE.step(bytes, i),
                Codec::Gbk => GBK_TABLE.step(bytes, i),
                Codec::Big5 => BIG5_TABLE.step(bytes, i),
                Codec::Cp949 => CP949_TABLE.step(bytes, i),
                Codec::Cp1252 => CP1252_TABLE.step(bytes, i),
                Codec::Utf8 => unreachable!("UTF-8 is handled at the start of the function"),
            };
            match step {
                Some((unit, width)) => {
                    out.push(char::from_u32(u32::from(unit)).ok_or_else(|| {
                        invalid(origin, i, &format!("invalid code point U+{unit:04X}"))
                    })?);
                    i += width;
                }
                None => {
                    return Err(invalid(
                        origin,
                        i,
                        &format!("invalid or incomplete byte sequence starting at 0x{b:02X}"),
                    ));
                }
            }
        }
        Ok(out)
    }

    pub fn encode(self, text: &str, origin: &[u8]) -> Result<Vec<u8>, Diag> {
        if self == Codec::Utf8 {
            return Ok(text.as_bytes().to_vec());
        }
        let map = encode_map(self);
        let mut out = Vec::with_capacity(text.len());
        for (index, ch) in text.char_indices() {
            let u = u32::from(ch);
            if u < 0x80 {
                out.push(u as u8);
                continue;
            }
            match map.get(&ch) {
                Some(&code_point) => {
                    if code_point < 0x100 {
                        out.push(code_point as u8);
                    } else {
                        out.push((code_point & 0xff) as u8);
                        out.push((code_point >> 8) as u8);
                    }
                }
                None => {
                    return Err(Diag::fatal(code::CODEC_INVALID, Boundary::Format)
                        .at_data(origin, index as u64)
                        .with_detail(format!(
                            "character U+{u:04X} ({ch:?}) is not mappable in {}",
                            self.as_str()
                        )));
                }
            }
        }
        Ok(out)
    }

    #[must_use]
    pub fn encode_lossy(self, text: &str, origin: &[u8]) -> Vec<u8> {
        if self == Codec::Utf8 {
            return text.as_bytes().to_vec();
        }
        match self.encode(text, origin) {
            Ok(bytes) => bytes,
            Err(_) => {
                let map = encode_map(self);
                let mut out = Vec::with_capacity(text.len());
                for ch in text.chars() {
                    let u = u32::from(ch);
                    if u < 0x80 {
                        out.push(u as u8);
                        continue;
                    }
                    match map.get(&ch) {
                        Some(&code_point) if code_point < 0x100 => out.push(code_point as u8),
                        Some(&code_point) => {
                            out.push((code_point & 0xff) as u8);
                            out.push((code_point >> 8) as u8);
                        }
                        None => out.push(b'?'),
                    }
                }
                out
            }
        }
    }

    #[doc(hidden)]
    #[must_use]
    pub fn table_audit(self) -> (usize, usize) {
        match self {
            Codec::Cp932 => (table_cp932::DOUBLE_ENTRIES, table_cp932::ALIASES),
            Codec::Gbk => (table_gbk::DOUBLE_ENTRIES, table_gbk::ALIASES),
            Codec::Big5 => (table_big5::DOUBLE_ENTRIES, table_big5::ALIASES),
            Codec::Cp949 => (table_cp949::DOUBLE_ENTRIES, table_cp949::ALIASES),
            Codec::Cp1252 => (table_cp1252::SINGLE_ENTRIES, table_cp1252::ALIASES),
            Codec::Utf8 => (0, 0),
        }
    }
}
