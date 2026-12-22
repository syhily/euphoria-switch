mod codec;
mod tunnel;

use std::collections::BTreeMap;
use std::sync::Arc;

pub use codec::TextCodec;
pub use tunnel::TunnelTable;

use crate::Codec;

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
    pub fn from_pairs(source: &str, target: &str) -> Result<Self, yu_diag::Diag> {
        let source: Vec<char> = source.chars().collect();
        let target: Vec<char> = target.chars().collect();
        if source.len() != target.len() {
            return Err(
                yu_diag::Diag::recoverable(crate::code::LIMIT, yu_diag::Boundary::Format).with_detail(format!(
                    "character map length mismatch: source={} target={}",
                    source.len(),
                    target.len()
                )),
            );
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
        if self.rules.iter().all(|rule| matches!(rule, TextRule::ReplaceChars(_))) {
            let mut chars = chars;
            for ch in &mut chars {
                *ch = self.map_char(*ch);
            }
            return chars;
        }
        let text: String = chars.into_iter().collect();
        self.apply(&text).chars().collect()
    }
}

fn valid_tunnel_pair(pair: [u8; 2]) -> bool {
    let lead = matches!(pair[0], 0x81..=0x9F | 0xE0..=0xFC);
    let standard_trail = matches!(pair[1], 0x40..=0x7E | 0x80..=0xFC);
    let tunnel_trail = (0x01..=0x3f).contains(&pair[1]) && !matches!(pair[1], 0x09 | 0x0a | 0x0d | 0x20 | 0x2c);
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
    const AVOID: [u8; 5] = [0x09, 0x0a, 0x0d, 0x20, 0x2c];
    const PER_BLOCK: usize = 0x40 - AVOID.len() - 1;
    let hi = idx / PER_BLOCK;
    let lo = idx % PER_BLOCK;
    let lead = if hi < 0x1f {
        (0x81 + hi) as u8
    } else {
        (0xe0 + (hi - 0x1f)) as u8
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
