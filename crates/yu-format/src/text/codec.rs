use crate::codec::Codec;
use crate::text::TunnelTable;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextCodec<'a> {
    pub(super) codec: Codec,
    pub(super) tunnel: Option<&'a TunnelTable>,
}

impl<'a> TextCodec<'a> {
    #[must_use]
    pub const fn new(codec: Codec) -> Self {
        Self { codec, tunnel: None }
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
