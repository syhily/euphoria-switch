use std::rc::Rc;

use yu_format::Codec;
use yu_format::text::TextCodec;

use crate::core::text::DECODE_CACHE_MAX_ENTRIES;
use crate::core::text::DecodedDisplay;
use crate::core::text::composer::TextComposer;
use crate::core::text::hash::decode_fingerprint;

impl TextComposer {
    pub fn decode_display(&self, codec: Codec, bytes: &[u8]) -> (Vec<char>, usize) {
        let (chars, invalid) = match &self.tunnel {
            Some(tunnel) => TextCodec::with_tunnel(codec, tunnel).decode_lossy(bytes),
            None => TextCodec::new(codec).decode_lossy(bytes),
        };
        match &self.transform {
            Some(transform) => (transform.apply_chars(chars), invalid),
            None => (chars, invalid),
        }
    }

    pub(crate) fn decode_display_char(&self, codec: Codec, bytes: &[u8]) -> Option<char> {
        let ch = match &self.tunnel {
            Some(tunnel) => TextCodec::with_tunnel(codec, tunnel).decode_char(bytes),
            None => TextCodec::new(codec).decode_char(bytes),
        }?;
        Some(match &self.transform {
            Some(transform) => transform.map_char(ch),
            None => ch,
        })
    }

    pub(crate) fn decode_display_cached(&mut self, codec: Codec, bytes: &[u8]) -> Rc<DecodedDisplay> {
        let key = (codec, decode_fingerprint(bytes));
        if let Some(hit) = self.decode_cache.get(&key)
            && hit.source == bytes
        {
            return Rc::clone(hit);
        }
        let (chars, invalid) = self.decode_display(codec, bytes);
        let decoded = Rc::new(DecodedDisplay {
            source: bytes.to_vec(),
            chars,
            invalid,
        });
        if self.decode_cache.len() >= DECODE_CACHE_MAX_ENTRIES {
            let ranked: Vec<_> = self
                .decode_cache
                .keys()
                .copied()
                .take(DECODE_CACHE_MAX_ENTRIES / 2)
                .collect();
            for key in ranked {
                self.decode_cache.remove(&key);
            }
        }
        self.decode_cache.insert(key, Rc::clone(&decoded));
        decoded
    }

    pub(crate) fn ascent_px(&mut self, face: yu_font::FaceId, sy: u16) -> Option<i32> {
        if let Some(hit) = self.ascent_cache.get(&(face, sy)) {
            return *hit;
        }
        let value = {
            let renderer = self.renderer.as_ref().expect("ensured above");
            match renderer.source().ascent_px(face, sy) {
                Ok(a) => Some(a.round() as i32),
                Err(_) => None,
            }
        };
        self.ascent_cache.insert((face, sy), value);
        value
    }
}
