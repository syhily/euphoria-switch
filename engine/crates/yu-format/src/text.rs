use std::collections::BTreeMap;
use std::sync::Arc;

use yu_log::{Boundary, Diag};

use crate::codec::Codec;
use crate::code;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StringDomain {
   
    #[default]
    Script,
   
    Text,
   
    Path,
}

impl StringDomain {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            StringDomain::Script => "script",
            StringDomain::Text => "text",
            StringDomain::Path => "path",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CodecConfig {
    pub script: Codec,
    pub text: Codec,
    pub name: Codec,
}

impl Default for CodecConfig {
    fn default() -> Self {
        Self {
            script: Codec::Cp932,
            text: Codec::Cp932,
            name: Codec::Cp932,
        }
    }
}

impl CodecConfig {
    #[must_use]
    pub const fn all(codec: Codec) -> Self {
        Self {
            script: codec,
            text: codec,
            name: codec,
        }
    }

    #[must_use]
    pub const fn for_domain(self, domain: StringDomain) -> Codec {
        match domain {
            StringDomain::Script => self.script,
            StringDomain::Text => self.text,
            StringDomain::Path => self.name,
        }
    }

    #[must_use]
    pub fn summary(self) -> String {
        format!(
            "script={} text={} name={}",
            self.script.as_str(),
            self.text.as_str(),
            self.name.as_str()
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DisplayConfig {
    pub default: Codec,
    pub tunnel: Option<TunnelTable>,
   
   
   
    pub transform: Option<Arc<TextTransform>>,
}

impl Default for DisplayConfig {
    fn default() -> Self {
        Self {
            default: Codec::Cp932,
            tunnel: None,
            transform: None,
        }
    }
}

impl DisplayConfig {
    #[must_use]
    pub const fn codec(&self) -> Codec {
        self.default
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CharMap {
    map: BTreeMap<char, char>,
}

impl CharMap {
   
    pub fn from_pairs(source: &str, target: &str) -> Result<Self, String> {
        let source: Vec<char> = source.chars().collect();
        let target: Vec<char> = target.chars().collect();
        if source.len() != target.len() {
            return Err(format!(
                "character map length mismatch: source={} target={}",
                source.len(),
                target.len()
            ));
        }
        let mut map = BTreeMap::new();
        for (from, to) in source.into_iter().zip(target) {
            map.insert(from, to);
        }
        Ok(Self { map })
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.map.len()
    }

    #[must_use]
    pub fn map_char(&self, ch: char) -> char {
        self.map.get(&ch).copied().unwrap_or(ch)
    }

    #[must_use]
    pub fn map_str(&self, text: &str) -> String {
        text.chars().map(|ch| self.map_char(ch)).collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextRule {
   
    ReplaceChars(CharMap),
   
    ReplaceFull(Vec<(String, String)>),
   
    ReplaceSubstring(Vec<(String, String)>),
   
    Overwrite(String),
}

impl TextRule {
    #[must_use]
    pub fn apply(&self, text: &str) -> String {
        match self {
            TextRule::ReplaceChars(map) => map.map_str(text),
            TextRule::ReplaceFull(pairs) => {
                for (from, to) in pairs {
                    if text == from {
                        return to.clone();
                    }
                }
                text.to_string()
            }
            TextRule::ReplaceSubstring(pairs) => {
                let mut out = text.to_string();
                for (from, to) in pairs {
                    if from.is_empty() {
                        continue;
                    }
                    out = out.replace(from.as_str(), to.as_str());
                }
                out
            }
            TextRule::Overwrite(value) => value.clone(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TextTransform {
   
   
    pub rules: Vec<TextRule>,
}

impl TextTransform {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rules.is_empty()
    }

   
    #[must_use]
    pub fn map_char(&self, ch: char) -> char {
        let mut ch = ch;
        for rule in &self.rules {
            if let TextRule::ReplaceChars(map) = rule {
                ch = map.map_char(ch);
            }
        }
        ch
    }

   
    #[must_use]
    pub fn apply(&self, text: &str) -> String {
        let mut out = text.to_string();
        for rule in &self.rules {
            out = rule.apply(&out);
        }
        out
    }

   
    #[must_use]
    pub fn apply_chars(&self, chars: Vec<char>) -> Vec<char> {
        if self.rules.is_empty() {
            return chars;
        }
        if self
            .rules
            .iter()
            .all(|rule| matches!(rule, TextRule::ReplaceChars(_)))
        {
            return chars.into_iter().map(|ch| self.map_char(ch)).collect();
        }
        let text: String = chars.into_iter().collect();
        self.apply(&text).chars().collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TunnelTable {
    chars: Vec<char>,
    map: BTreeMap<[u8; 2], char>,
    reverse: BTreeMap<char, [u8; 2]>,
    digest: u64,
}

impl TunnelTable {
   
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Diag> {
        if !bytes.len().is_multiple_of(2) {
            return Err(Diag::fatal(code::CODEC_INVALID, Boundary::Format).with_detail(
                format!(
                    "sjis_ext.bin length {} is not a multiple of 2 (UTF-16LE)",
                    bytes.len()
                ),
            ));
        }
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        let mut chars = Vec::with_capacity(units.len());
        let mut i = 0usize;
        while i < units.len() {
            let unit = units[i];
            let ch = if (0xD800..=0xDBFF).contains(&unit) {
                let Some(low) = units.get(i + 1).copied() else {
                    return Err(Diag::fatal(code::CODEC_INVALID, Boundary::Format)
                        .with_detail(format!("sjis_ext.bin has a lone high surrogate at index {i}")));
                };
                if !(0xDC00..=0xDFFF).contains(&low) {
                    return Err(Diag::fatal(code::CODEC_INVALID, Boundary::Format)
                        .with_detail(format!(
                            "sjis_ext.bin index {i}: not a low surrogate after the high surrogate: 0x{low:04X}"
                        )));
                }
                let scalar = 0x1_0000
                    + ((u32::from(unit) - 0xD800) << 10)
                    + (u32::from(low) - 0xDC00);
                i += 2;
                char::from_u32(scalar).ok_or_else(|| {
                    Diag::fatal(code::CODEC_INVALID, Boundary::Format)
                        .with_detail(format!("sjis_ext.bin surrogate pair yields invalid code point U+{scalar:04X}"))
                })?
            } else if (0xDC00..=0xDFFF).contains(&unit) {
                return Err(Diag::fatal(code::CODEC_INVALID, Boundary::Format)
                    .with_detail(format!("sjis_ext.bin has a lone low surrogate at index {i}")));
            } else {
                i += 1;
                char::from_u32(u32::from(unit)).ok_or_else(|| {
                    Diag::fatal(code::CODEC_INVALID, Boundary::Format)
                        .with_detail(format!("sjis_ext.bin invalid code point at index {i}"))
                })?
            };
            chars.push(ch);
        }
        let mut map = BTreeMap::new();
        let mut reverse = BTreeMap::new();
        for (index, &ch) in chars.iter().enumerate() {
            let pair = idx_to_code_point(index);
            map.insert(pair, ch);
            reverse.entry(ch).or_insert(pair);
        }
        Ok(Self {
            chars,
            map,
            reverse,
            digest: fnv1a64(bytes),
        })
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.chars.is_empty()
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.chars.len()
    }

    #[must_use]
    pub fn chars(&self) -> &[char] {
        &self.chars
    }

    #[must_use]
    pub fn digest(&self) -> u64 {
        self.digest
    }

   
   
   
   
   
   
    pub fn from_pairs(
        pairs: impl IntoIterator<Item = ([u8; 2], char)>,
    ) -> Result<Self, Diag> {
        let mut chars = Vec::new();
        let mut map = BTreeMap::new();
        let mut reverse = BTreeMap::new();
        for (pair, ch) in pairs {
            if !valid_tunnel_pair(pair) {
                return Err(Diag::fatal(code::CODEC_INVALID, Boundary::Format)
                    .with_detail(format!(
                        "tunnel code pair {:02X}{:02X} is outside the usable tunnel space",
                        pair[0], pair[1]
                    )));
            }
            if map.insert(pair, ch).is_some() {
                return Err(Diag::fatal(code::CODEC_INVALID, Boundary::Format)
                    .with_detail(format!(
                        "tunnel code pair {:02X}{:02X} is duplicated",
                        pair[0], pair[1]
                    )));
            }
            reverse.entry(ch).or_insert(pair);
            chars.push(ch);
        }
        let digest = digest_pairs(&map);
        Ok(Self {
            chars,
            map,
            reverse,
            digest,
        })
    }

   
    pub fn pairs(&self) -> impl Iterator<Item = ([u8; 2], char)> + '_ {
        self.map.iter().map(|(pair, ch)| (*pair, *ch))
    }

   
    #[must_use]
    pub fn encode_char(&self, ch: char) -> Option<[u8; 2]> {
        self.reverse.get(&ch).copied()
    }

   
    #[must_use]
    pub fn char_for(&self, pair: [u8; 2]) -> Option<char> {
        self.map.get(&pair).copied()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextCodec<'a> {
    codec: Codec,
    tunnel: Option<&'a TunnelTable>,
}

impl<'a> TextCodec<'a> {
    #[must_use]
    pub const fn new(codec: Codec) -> Self {
        Self {
            codec,
            tunnel: None,
        }
    }

    #[must_use]
    pub const fn with_tunnel(codec: Codec, tunnel: &'a TunnelTable) -> Self {
        Self {
            codec,
            tunnel: Some(tunnel),
        }
    }

    #[must_use]
    pub const fn codec(self) -> Codec {
        self.codec
    }

    #[must_use]
    pub const fn tunnel(self) -> Option<&'a TunnelTable> {
        self.tunnel
    }

   
    #[must_use]
    pub fn char_len_at(self, bytes: &[u8], i: usize) -> usize {
        if let (Some(tunnel), Some(&next)) = (self.tunnel, bytes.get(i + 1)) {
            if tunnel.char_for([bytes[i], next]).is_some() {
                return 2;
            }
        }
        self.codec.char_len_at(bytes, i)
    }

   
    #[must_use]
    pub fn decode_char(self, bytes: &[u8]) -> Option<char> {
        match bytes {
            [] => None,
            [byte, next] => {
                if let Some(tunnel) = self.tunnel {
                    if let Some(ch) = tunnel.char_for([*byte, *next]) {
                        return Some(ch);
                    }
                }
                let (ch, width) = self.codec.next_char(bytes, 0)?;
                (width == 2).then_some(ch)
            }
            [_] => {
               
               
                let (ch, width) = self.codec.next_char(bytes, 0)?;
                (width == 1).then_some(ch)
            }
            _ => None,
        }
    }

   
    #[must_use]
    pub fn decode_lossy(self, bytes: &[u8]) -> (Vec<char>, usize) {
        let mut chars = Vec::with_capacity(bytes.len());
        let mut invalid = 0usize;
        let mut i = 0usize;
        while i < bytes.len() {
            if let (Some(tunnel), Some(&next)) = (self.tunnel, bytes.get(i + 1)) {
                if let Some(ch) = tunnel.char_for([bytes[i], next]) {
                    chars.push(ch);
                    i += 2;
                    continue;
                }
            }
            if let Some((ch, width)) = self.codec.next_char(bytes, i) {
                chars.push(ch);
                i += width;
            } else {
                chars.push(char::REPLACEMENT_CHARACTER);
                invalid += 1;
                i += self.codec.char_len_at(bytes, i).min(bytes.len() - i);
            }
        }
        (chars, invalid)
    }
}

fn valid_tunnel_pair(pair: [u8; 2]) -> bool {
    let lead = matches!(pair[0], 0x81..=0x9F | 0xE0..=0xFC);
    let standard_trail = matches!(pair[1], 0x40..=0x7E | 0x80..=0xFC);
    let tunnel_trail = (0x01..=0x3F).contains(&pair[1])
        && !matches!(pair[1], 0x09 | 0x0A | 0x0D | 0x20 | 0x2C);
    lead && (standard_trail || tunnel_trail)
}

fn digest_pairs(map: &BTreeMap<[u8; 2], char>) -> u64 {
    let mut bytes = Vec::with_capacity(map.len() * 6);
    for (pair, ch) in map {
        bytes.extend_from_slice(pair);
        let mut buf = [0u8; 4];
        bytes.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
    }
    fnv1a64(&bytes)
}

#[must_use]
pub fn idx_to_code_point(idx: usize) -> [u8; 2] {
    const AVOID: [u8; 5] = [0x09, 0x0A, 0x0D, 0x20, 0x2C];
    const PER_BLOCK: usize = 0x40 - AVOID.len() - 1;
    let hi = idx / PER_BLOCK;
    let lo = idx % PER_BLOCK;
    let lead = if hi < 0x1F {
        (0x81 + hi) as u8
    } else {
        (0xE0 + (hi - 0x1F)) as u8
    };
    let mut trail = (1 + lo) as u8;
    for &avoid in &AVOID {
        if trail >= avoid {
            trail += 1;
        }
    }
    [lead, trail]
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16le(chars: &[char]) -> Vec<u8> {
        let mut out = Vec::new();
        for &ch in chars {
            let mut buf = [0u16; 2];
            for unit in ch.encode_utf16(&mut buf) {
                out.extend_from_slice(&unit.to_le_bytes());
            }
        }
        out
    }

    #[test]
    fn gbk_and_cp932_step_differ_on_halfwidth_range() {
       
        let bytes = [0xA1, 0x41];
        assert_eq!(Codec::Gbk.char_len_at(&bytes, 0), 2);
        assert_eq!(Codec::Cp932.char_len_at(&bytes, 0), 1);
    }

    #[test]
    fn tunnel_pair_wins_over_cp932() {
        let tunnel = TunnelTable::from_bytes(&utf16le(&['中', '文'])).unwrap();
        let pair = idx_to_code_point(0);
        let text = TextCodec::with_tunnel(Codec::Cp932, &tunnel);
        assert_eq!(text.decode_char(&pair), Some('中'));
        let (chars, invalid) = text.decode_lossy(&pair);
        assert_eq!(chars, vec!['中']);
        assert_eq!(invalid, 0);
       
        let (_, invalid) = TextCodec::new(Codec::Cp932).decode_lossy(&pair);
        assert!(invalid > 0);
    }

    #[test]
    fn tunnel_parses_surrogate_pairs() {
        let table = TunnelTable::from_bytes(&utf16le(&['中', '𠀀'])).unwrap();
        assert_eq!(table.len(), 2);
        assert_eq!(table.chars(), &['中', '𠀀']);
    }

    #[test]
    fn tunnel_from_pairs_roundtrips_encode() {
        let pairs = [([0xF0, 0x40], '中'), ([0xF0, 0x41], '文')];
        let table = TunnelTable::from_pairs(pairs).unwrap();
        assert_eq!(table.encode_char('中'), Some([0xF0, 0x40]));
        assert_eq!(table.encode_char('文'), Some([0xF0, 0x41]));
        assert_eq!(table.char_for([0xF0, 0x41]), Some('文'));
        assert_eq!(table.pairs().count(), 2);
        let codec = TextCodec::with_tunnel(Codec::Cp932, &table);
        assert_eq!(codec.decode_lossy(&[0xF0, 0x40]), (vec!['中'], 0));
    }

    #[test]
    fn tunnel_from_pairs_rejects_bad_and_duplicate_pairs() {
        assert!(TunnelTable::from_pairs([([0x20, 0x40], '中')]).is_err());
        assert!(
            TunnelTable::from_pairs([([0xF0, 0x40], '中'), ([0xF0, 0x40], '文')]).is_err()
        );
    }

    #[test]
    fn tunnel_from_pairs_accepts_official_low_trail() {
        let pair = idx_to_code_point(0);
        let table = TunnelTable::from_pairs([(pair, '这')]).unwrap();
        assert_eq!(table.encode_char('这'), Some(pair));
        assert_eq!(table.char_for(pair), Some('这'));
    }

    #[test]
    fn codec_encode_char_covers_ascii_and_double_byte() {
        assert_eq!(Codec::Cp932.encode_char('A'), Some(0x41));
        assert!(Codec::Cp932.encode_char('あ').is_some());
        assert!(Codec::Gbk.encode_char('中').is_some());
        assert!(Codec::Gbk.encode_char('𠀀').is_none());
    }

    #[test]
    fn codec_config_domains() {
        let cfg = CodecConfig {
            script: Codec::Gbk,
            text: Codec::Cp932,
            name: Codec::Cp932,
        };
        assert_eq!(cfg.for_domain(StringDomain::Script), Codec::Gbk);
        assert_eq!(cfg.for_domain(StringDomain::Text), Codec::Cp932);
    }

    #[test]
    fn char_map_and_text_rules_compose() {
        let map = CharMap::from_pairs("abc", "甲乙丙").unwrap();
        assert_eq!(map.len(), 3);
        assert_eq!(map.map_str("abc"), "甲乙丙");
        let transform = TextTransform {
            rules: vec![
                TextRule::ReplaceChars(map),
                TextRule::ReplaceFull(vec![("XYZ".to_string(), "整串替换".to_string())]),
                TextRule::ReplaceSubstring(vec![("foo".to_string(), "bar".to_string())]),
            ],
        };
        assert_eq!(transform.apply("XYZ"), "整串替换");
        assert_eq!(transform.apply("abcfoo"), "甲乙丙bar");
        assert_eq!(
            transform.apply_chars("abc".chars().collect()),
            "甲乙丙".chars().collect::<Vec<_>>()
        );
    }

    #[test]
    fn char_map_rejects_length_mismatch() {
        assert!(CharMap::from_pairs("東絲", "东").is_err());
    }
}
