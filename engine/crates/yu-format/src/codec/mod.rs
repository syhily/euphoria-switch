pub mod auto;

mod table_big5;
mod table_cp932;
mod table_cp949;
mod table_cp1252;
mod table_gbk;

use std::collections::HashMap;
use std::sync::OnceLock;

use yu_log::{Boundary, Diag};

use crate::code;

struct TableRef<const W: usize> {
    single_high: &'static [u16; 0x80],
    rows: &'static [[u16; W]],
    lead_lo: u8,
    lead_hi: u8,
    trail_lo: u8,
    trail_hi: u8,
}

const CP932_TABLE: TableRef<189> = TableRef {
    single_high: &table_cp932::SINGLE_HIGH,
    rows: &table_cp932::ROWS,
    lead_lo: table_cp932::LEAD_LO,
    lead_hi: table_cp932::LEAD_HI,
    trail_lo: table_cp932::TRAIL_LO,
    trail_hi: table_cp932::TRAIL_HI,
};

const GBK_TABLE: TableRef<191> = TableRef {
    single_high: &table_gbk::SINGLE_HIGH,
    rows: &table_gbk::ROWS,
    lead_lo: table_gbk::LEAD_LO,
    lead_hi: table_gbk::LEAD_HI,
    trail_lo: table_gbk::TRAIL_LO,
    trail_hi: table_gbk::TRAIL_HI,
};

const BIG5_TABLE: TableRef<191> = TableRef {
    single_high: &table_big5::SINGLE_HIGH,
    rows: &table_big5::ROWS,
    lead_lo: table_big5::LEAD_LO,
    lead_hi: table_big5::LEAD_HI,
    trail_lo: table_big5::TRAIL_LO,
    trail_hi: table_big5::TRAIL_HI,
};

const CP949_TABLE: TableRef<190> = TableRef {
    single_high: &table_cp949::SINGLE_HIGH,
    rows: &table_cp949::ROWS,
    lead_lo: table_cp949::LEAD_LO,
    lead_hi: table_cp949::LEAD_HI,
    trail_lo: table_cp949::TRAIL_LO,
    trail_hi: table_cp949::TRAIL_HI,
};

struct SingleByteTable {
    single_high: &'static [u16; 0x80],
}

impl SingleByteTable {
   
    fn step(&self, bytes: &[u8], at: usize) -> Option<(u16, usize)> {
        let byte = bytes[at];
        if byte < 0x80 {
            return Some((u16::from(byte), 1));
        }
        let unit = self.single_high[usize::from(byte) - 0x80];
        (unit != 0).then_some((unit, 1))
    }

   
    fn build_map(&self) -> HashMap<char, u16> {
        let mut map = HashMap::with_capacity(0x100);
        for (i, &unit) in self.single_high.iter().enumerate() {
            if unit != 0 {
                if let Some(ch) = char::from_u32(u32::from(unit)) {
                    map.insert(ch, 0x80 + i as u16);
                }
            }
        }
        map
    }
}

const CP1252_TABLE: SingleByteTable = SingleByteTable {
    single_high: &table_cp1252::SINGLE_HIGH,
};

impl<const W: usize> TableRef<W> {
   
   
   
   
    fn step(&self, bytes: &[u8], at: usize) -> Option<(u16, usize)> {
        let lead = bytes[at];
        let single = self.single_high[usize::from(lead) - 0x80];
        if single != 0 {
            return Some((single, 1));
        }
        if at + 1 < bytes.len() && (self.lead_lo..=self.lead_hi).contains(&lead) {
            let trail = bytes[at + 1];
            if (self.trail_lo..=self.trail_hi).contains(&trail) {
                let unit = self.rows[usize::from(lead - self.lead_lo)]
                    [usize::from(trail - self.trail_lo)];
                if unit != 0 {
                    return Some((unit, 2));
                }
            }
        }
        None
    }

   
    fn build_map(&self, overrides: &[(u16, u16)]) -> HashMap<char, u16> {
        let mut map = HashMap::with_capacity(24_000);
        for (i, &unit) in self.single_high.iter().enumerate() {
            if unit != 0 {
                if let Some(ch) = char::from_u32(u32::from(unit)) {
                    map.insert(ch, 0x80 + i as u16);
                }
            }
        }
        for (r, row) in self.rows.iter().enumerate() {
            let lead = u16::from(self.lead_lo + r as u8);
            for (c, &unit) in row.iter().enumerate() {
                if unit != 0 {
                    if let Some(ch) = char::from_u32(u32::from(unit)) {
                       
                       
                        let trail = u16::from(self.trail_lo + c as u8);
                        map.entry(ch).or_insert(lead | (trail << 8));
                    }
                }
            }
        }
        for &(unit, code_point) in overrides {
            if let Some(ch) = char::from_u32(u32::from(unit)) {
                map.insert(ch, code_point);
            }
        }
        map
    }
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
           
           
           
            Codec::Gbk | Codec::Big5 | Codec::Cp949 => matches!(byte, 0x81..=0xFE),
           
            Codec::Cp1252 => false,
           
            Codec::Utf8 => matches!(byte, 0xC2..=0xF4),
        }
    }

   
   
   
   
   
   
   
    #[must_use]
    pub const fn is_trail(self, byte: u8) -> bool {
        match self {
            Codec::Cp932 => matches!(byte, 0x40..=0xFC) && byte != 0x7F,
            Codec::Gbk => matches!(byte, 0x40..=0x7E | 0x80..=0xFE),
            Codec::Big5 => matches!(byte, 0x40..=0x7E | 0xA1..=0xFE),
            Codec::Cp949 => matches!(byte, 0x41..=0x5A | 0x61..=0x7A | 0x81..=0xFE),
           
            Codec::Cp1252 => false,
            Codec::Utf8 => matches!(byte, 0x80..=0xBF),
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
            Codec::Utf8 => unreachable!("UTF-8 已在上面单独处理"),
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
            other => Err(Diag::fatal(code::CODEC_NAME, Boundary::Format).with_detail(format!(
                "unknown codec `{other}`; available: {}",
                Codec::ALL
                    .iter()
                    .map(|c| c.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ))),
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
                Codec::Utf8 => unreachable!("UTF-8 已在函数开头处理"),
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
                        out.push((code_point & 0xFF) as u8);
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
                            out.push((code_point & 0xFF) as u8);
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

const fn utf8_width(byte: u8) -> Option<usize> {
    match byte {
        0xC2..=0xDF => Some(2),
        0xE0..=0xEF => Some(3),
        0xF0..=0xF4 => Some(4),
        _ => None,
    }
}

fn invalid(origin: &[u8], at: usize, detail: &str) -> Diag {
    Diag::fatal(code::CODEC_INVALID, Boundary::Format)
        .at_data(origin, at as u64)
        .with_detail(detail.to_string())
}

fn encode_map(codec: Codec) -> &'static HashMap<char, u16> {
    static CP932: OnceLock<HashMap<char, u16>> = OnceLock::new();
    static GBK: OnceLock<HashMap<char, u16>> = OnceLock::new();
    static BIG5: OnceLock<HashMap<char, u16>> = OnceLock::new();
    static CP949: OnceLock<HashMap<char, u16>> = OnceLock::new();
    static CP1252: OnceLock<HashMap<char, u16>> = OnceLock::new();
    static EMPTY: OnceLock<HashMap<char, u16>> = OnceLock::new();
    match codec {
        Codec::Cp932 => {
            CP932.get_or_init(|| CP932_TABLE.build_map(&table_cp932::ALIAS_OVERRIDES))
        }
        Codec::Gbk => GBK.get_or_init(|| GBK_TABLE.build_map(&table_gbk::ALIAS_OVERRIDES)),
        Codec::Big5 => BIG5.get_or_init(|| BIG5_TABLE.build_map(&table_big5::ALIAS_OVERRIDES)),
        Codec::Cp949 => {
            CP949.get_or_init(|| CP949_TABLE.build_map(&table_cp949::ALIAS_OVERRIDES))
        }
        Codec::Cp1252 => CP1252.get_or_init(|| CP1252_TABLE.build_map()),
       
       
        Codec::Utf8 => EMPTY.get_or_init(HashMap::new),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

   
   
   
    fn roundtrip_table<const W: usize>(
        codec: Codec,
        table: &TableRef<W>,
        expect_entries: usize,
        aliases: usize,
    ) {
        let mut checked = 0usize;
        for (r, row) in table.rows.iter().enumerate() {
            let lead = table.lead_lo + r as u8;
            for (c, &unit) in row.iter().enumerate() {
                if unit == 0 {
                    continue;
                }
                checked += 1;
                let bytes = [lead, table.trail_lo + c as u8];
                let ch = char::from_u32(u32::from(unit)).unwrap();
                assert_eq!(
                    codec.decode(&bytes, b"t").unwrap(),
                    ch.to_string(),
                    "{bytes:?}"
                );
                let re = codec.encode(ch.to_string().as_str(), b"t").unwrap();
                assert_eq!(
                    codec.decode(&re, b"t").unwrap(),
                    ch.to_string(),
                    "round trip {bytes:?}"
                );
                if aliases == 0 || re == bytes {
                    assert_eq!(re, bytes, "byte round trip {bytes:?}");
                }
            }
        }
        assert_eq!(checked, expect_entries, "entry counts must match the generator audit constants");
    }

    #[test]
    fn full_table_roundtrip_cp932() {
        let (entries, aliases) = Codec::Cp932.table_audit();
        roundtrip_table(Codec::Cp932, &CP932_TABLE, entries, aliases);
    }

    #[test]
    fn full_table_roundtrip_gbk() {
        let (entries, aliases) = Codec::Gbk.table_audit();
        roundtrip_table(Codec::Gbk, &GBK_TABLE, entries, aliases);
    }

    #[test]
    fn full_table_roundtrip_big5() {
        let (entries, aliases) = Codec::Big5.table_audit();
        roundtrip_table(Codec::Big5, &BIG5_TABLE, entries, aliases);
    }

    #[test]
    fn full_table_roundtrip_cp949() {
        let (entries, aliases) = Codec::Cp949.table_audit();
        roundtrip_table(Codec::Cp949, &CP949_TABLE, entries, aliases);
    }

   
    #[test]
    fn full_table_roundtrip_cp1252() {
        let (entries, _) = Codec::Cp1252.table_audit();
        let mut checked = 0usize;
        for (i, &unit) in CP1252_TABLE.single_high.iter().enumerate() {
            if unit == 0 {
                continue;
            }
            checked += 1;
            let byte = 0x80 + i as u8;
            let ch = char::from_u32(u32::from(unit)).unwrap();
            assert_eq!(Codec::Cp1252.decode(&[byte], b"t").unwrap(), ch.to_string());
            assert_eq!(
                Codec::Cp1252.encode(ch.to_string().as_str(), b"t").unwrap(),
                [byte]
            );
        }
        assert_eq!(checked, entries);
    }

   
    #[test]
    fn cp1252_spanish_roundtrip() {
        let codec = Codec::Cp1252;
        let text = "¿Dónde está el niño? ¡Sí! € — “cita”";
        let bytes = codec.encode(text, b"t").unwrap();
        assert_eq!(codec.decode(&bytes, b"t").unwrap(), text);
        assert_eq!(bytes[0], 0xBF, "¿ = 0xBF");
        assert_eq!(codec.char_len_at(&bytes, 0), 1);
        assert!(!codec.is_lead(0xE9));
        assert!(codec.encode("中文", b"t").is_err());
    }

   
   
    #[test]
    fn cp949_korean_roundtrip_and_trail_ranges() {
        let codec = Codec::Cp949;
        let text = "게임 콘텐츠를 종료합니다. 계속하시겠습니까?";
        let bytes = codec.encode(text, b"t").unwrap();
        assert_eq!(codec.decode(&bytes, b"t").unwrap(), text);
        assert!(codec.is_lead(0x81));
        assert!(codec.is_lead(0xFE));
        assert!(!codec.is_lead(0x80));
        assert!(!codec.is_trail(0x40));
        assert!(codec.is_trail(0x41));
        assert!(codec.is_trail(0x5A));
        assert!(!codec.is_trail(0x5B));
        assert!(!codec.is_trail(0x60));
        assert!(codec.is_trail(0x61));
        assert!(codec.is_trail(0x7A));
        assert!(!codec.is_trail(0x7B));
        assert!(codec.is_trail(0x81));
        assert!(codec.is_trail(0xFE));
    }

   
    #[test]
    fn utf8_roundtrip_and_stepping() {
        let codec = Codec::Utf8;
        let text = "終了確認|ルビ設定開始文字が不正です。abc｜😀";
        let bytes = codec.encode(text, b"t").unwrap();
        assert_eq!(codec.decode(&bytes, b"t").unwrap(), text);
        let mut offset = 0usize;
        let mut chars = 0usize;
        while offset < bytes.len() {
            let (ch, width) = codec
                .next_char(&bytes, offset)
                .unwrap_or_else(|| panic!("offset {offset} should decode"));
            assert_eq!(width, ch.len_utf8(), "width of {ch:?}");
            assert_eq!(codec.char_len_at(&bytes, offset), width);
            offset += width;
            chars += 1;
        }
        assert_eq!(chars, text.chars().count());
        assert_eq!(codec.char_len_at("｜".as_bytes(), 0), 3);
        assert_eq!(codec.char_len_at("😀".as_bytes(), 0), 4);
        assert_eq!(codec.char_len_at(b"a", 0), 1);
       
        assert!(codec.decode(&[0xE3, 0x81], b"t").is_err());
        assert!(codec.decode(&[0x80], b"t").is_err());
        assert!(codec.next_char(&[0xE3, 0x81], 0).is_none());
       
        assert_eq!(codec.encode_char('A'), Some(0x41));
        assert_eq!(codec.encode_char('終'), None);
        assert!(codec.can_encode('終'));
    }

   
    #[test]
    fn auto_detects_utf8() {
        let jp = "ゲームコンテンツを終了します。".as_bytes();
        assert_eq!(auto::detect(&[jp]).codec, Codec::Utf8);
        assert_eq!(auto::detect(&[b"SCORE=100"]).codec, Codec::Cp932);
       
        let bad: &[u8] = &[0x83, 0x65, 0x83, 0x58, 0x83, 0x67];
        assert_ne!(auto::detect(&[bad]).codec, Codec::Utf8);
    }

   
    fn single_byte_roundtrip(codec: Codec) {
        let high: &[u16; 0x80] = match codec {
            Codec::Cp932 => CP932_TABLE.single_high,
            Codec::Gbk => GBK_TABLE.single_high,
            Codec::Big5 => BIG5_TABLE.single_high,
            Codec::Cp949 => CP949_TABLE.single_high,
            Codec::Cp1252 => CP1252_TABLE.single_high,
            Codec::Utf8 => panic!("UTF-8 has no single-byte table; this case covers single/double-byte tables only"),
        };
        for b in 0x00u16..0x100 {
            let bytes = [b as u8];
            let decoded = codec.decode(&bytes, b"t");
            if b < 0x80 {
                assert_eq!(decoded.unwrap(), (b as u8 as char).to_string());
                continue;
            }
            let unit = high[usize::from(b) - 0x80];
            if unit == 0 {
                assert!(decoded.is_err(), "0x{b:02X} should be invalid");
            } else {
                let ch = char::from_u32(u32::from(unit)).unwrap();
                assert_eq!(decoded.unwrap(), ch.to_string());
                assert_eq!(codec.encode(ch.to_string().as_str(), b"t").unwrap(), bytes);
            }
        }
    }

    #[test]
    fn single_byte_roundtrip_cp932() {
        single_byte_roundtrip(Codec::Cp932);
    }

    #[test]
    fn single_byte_roundtrip_gbk() {
        single_byte_roundtrip(Codec::Gbk);
    }

    #[test]
    fn single_byte_roundtrip_big5() {
        single_byte_roundtrip(Codec::Big5);
    }

    #[test]
    fn single_byte_roundtrip_cp949() {
        single_byte_roundtrip(Codec::Cp949);
    }

    #[test]
    fn single_byte_roundtrip_cp1252() {
        single_byte_roundtrip(Codec::Cp1252);
    }
}
