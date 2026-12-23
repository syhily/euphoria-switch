use std::rc::Rc;

use yu_format::text::TextCodec;

use crate::core::text::DECODE_CACHE_MAX_ENTRIES;
use crate::core::text::DecodedDisplay;
use crate::core::text::composer::TextComposer;
use crate::core::text::hash::decode_fingerprint;

impl TextComposer {
    pub(crate) fn decode_display(&self, bytes: &[u8]) -> (Vec<char>, usize) {
        match &self.tunnel {
            Some(tunnel) => TextCodec::with_tunnel(tunnel).decode_lossy(bytes),
            None => TextCodec::new().decode_lossy(bytes),
        }
    }

    pub(crate) fn decode_display_char(&self, bytes: &[u8]) -> Option<char> {
        match &self.tunnel {
            Some(tunnel) => TextCodec::with_tunnel(tunnel).decode_char(bytes),
            None => TextCodec::new().decode_char(bytes),
        }
    }

    pub(crate) fn decode_display_cached(&mut self, bytes: &[u8]) -> Rc<DecodedDisplay> {
        let key = decode_fingerprint(bytes);
        if let Some(hit) = self.decode_cache.get(&key)
            && hit.source == bytes
        {
            return Rc::clone(hit);
        }
        let (chars, invalid) = self.decode_display(bytes);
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
