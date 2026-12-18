use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TunnelTable {
    pub(super) chars: Vec<char>,
    pub(super) map: BTreeMap<[u8; 2], char>,
    pub(super) reverse: BTreeMap<char, [u8; 2]>,
    pub(super) digest: u64,
}

impl TunnelTable {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Diag> {
        if !bytes.len().is_multiple_of(2) {
            return Err(
                Diag::fatal(code::CODEC_INVALID, Boundary::Format).with_detail(format!(
                    "sjis_ext.bin length {} is not a multiple of 2 (UTF-16LE)",
                    bytes.len()
                )),
            );
        }
        let units: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        let mut chars = Vec::with_capacity(units.len());
        let mut i = 0usize;
        while i < units.len() {
            let unit = units[i];
            let ch = if (0xd800..=0xdbff).contains(&unit) {
                let Some(low) = units.get(i + 1).copied() else {
                    return Err(
                        Diag::fatal(code::CODEC_INVALID, Boundary::Format).with_detail(format!(
                            "sjis_ext.bin has a lone high surrogate at index {i}"
                        )),
                    );
                };
                if !(0xdc00..=0xdfff).contains(&low) {
                    return Err(Diag::fatal(code::CODEC_INVALID, Boundary::Format).with_detail(format!(
                        "sjis_ext.bin index {i}: not a low surrogate after the high surrogate: 0x{low:04X}"
                    )));
                }
                let scalar =
                    0x1_0000 + ((u32::from(unit) - 0xd800) << 10) + (u32::from(low) - 0xdc00);
                i += 2;
                char::from_u32(scalar).ok_or_else(|| {
                    Diag::fatal(code::CODEC_INVALID, Boundary::Format).with_detail(format!(
                        "sjis_ext.bin surrogate pair yields invalid code point U+{scalar:04X}"
                    ))
                })?
            } else if (0xdc00..=0xdfff).contains(&unit) {
                return Err(
                    Diag::fatal(code::CODEC_INVALID, Boundary::Format).with_detail(format!(
                        "sjis_ext.bin has a lone low surrogate at index {i}"
                    )),
                );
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

    pub fn from_pairs(pairs: impl IntoIterator<Item = ([u8; 2], char)>) -> Result<Self, Diag> {
        let mut chars = Vec::new();
        let mut map = BTreeMap::new();
        let mut reverse = BTreeMap::new();
        for (pair, ch) in pairs {
            if !valid_tunnel_pair(pair) {
                return Err(
                    Diag::fatal(code::CODEC_INVALID, Boundary::Format).with_detail(format!(
                        "tunnel code pair {:02X}{:02X} is outside the usable tunnel space",
                        pair[0], pair[1]
                    )),
                );
            }
            if map.insert(pair, ch).is_some() {
                return Err(
                    Diag::fatal(code::CODEC_INVALID, Boundary::Format).with_detail(format!(
                        "tunnel code pair {:02X}{:02X} is duplicated",
                        pair[0], pair[1]
                    )),
                );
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
