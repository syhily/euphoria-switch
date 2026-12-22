use std::collections::BTreeMap;

use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::text::digest_pairs;
use crate::text::valid_tunnel_pair;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TunnelTable {
    pub(super) chars: Vec<char>,
    pub(super) map: BTreeMap<[u8; 2], char>,
    pub(super) reverse: BTreeMap<char, [u8; 2]>,
    pub(super) digest: u64,
}

impl TunnelTable {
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
                return Err(Diag::fatal(code::CODEC_INVALID, Boundary::Format).with_detail(format!(
                    "tunnel code pair {:02X}{:02X} is outside the usable tunnel space",
                    pair[0], pair[1]
                )));
            }
            if map.insert(pair, ch).is_some() {
                return Err(Diag::fatal(code::CODEC_INVALID, Boundary::Format)
                    .with_detail(format!("tunnel code pair {:02X}{:02X} is duplicated", pair[0], pair[1])));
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
