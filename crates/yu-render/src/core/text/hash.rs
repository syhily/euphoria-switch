use std::hash::Hash;
use std::hash::Hasher;

use yu_gfx::TextLayoutFrame;
use yu_gfx::TextureRef;

use crate::core::texture::Texture;

pub(super) fn decode_fingerprint(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

#[must_use]
pub fn content_hash_rgba(width: u32, height: u32, rgba: &[u8]) -> u64 {
    const PRIME: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut h = 0xcbf2_9ce4_8422_2325_u64 ^ (u64::from(width) << 32) ^ u64::from(height);
    let mut chunks = rgba.chunks_exact(8);
    for chunk in &mut chunks {
        let word = u64::from_le_bytes(chunk.try_into().expect("chunks_exact(8) yields length 8"));
        h = (h ^ word).wrapping_mul(PRIME);
        h ^= h >> 32;
    }
    let rest = chunks.remainder();
    if !rest.is_empty() {
        let mut tail = [0u8; 8];
        tail[..rest.len()].copy_from_slice(rest);
        h = (h ^ u64::from_le_bytes(tail)).wrapping_mul(PRIME);
        h ^= h >> 32;
    }

    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    h = h.wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    h ^= h >> 33;
    h
}

pub fn texture_content_hash(texture: &Texture) -> u64 {
    content_hash_rgba(texture.width, texture.height, &texture.rgba)
}

pub fn text_base_key(texture: &TextureRef, override_hash: Option<u64>) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325_u64;

    let mut feed = |bytes: &[u8]| {
        for &b in bytes {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    };
    match texture {
        TextureRef::Asset(key) => {
            feed(b"A");
            feed(key);
        }
        TextureRef::SolidBlack1x1 => feed(b"B"),
        TextureRef::Movie { asset, frame } => {
            feed(b"Y");
            feed(asset);
            feed(&frame.to_le_bytes());
        }
        TextureRef::Snapshot(id) => {
            feed(b"S");
            feed(&id.0.to_le_bytes());
        }
        TextureRef::Offscreen(id) => {
            feed(b"O");
            feed(id.as_bytes());
        }
        TextureRef::None => feed(b"E"),
    }
    if let Some(hash) = override_hash {
        feed(b"X");
        feed(&hash.to_le_bytes());
    }
    h
}

pub(super) fn layout_header(layout: &TextLayoutFrame) -> u64 {
    let mut hasher = rustc_hash::FxHasher::default();
    layout.origin.hash(&mut hasher);
    layout.style.hash(&mut hasher);
    layout.line_height.hash(&mut hasher);
    hasher.finish()
}

pub(super) fn layout_prefix(layout: &TextLayoutFrame, len: usize) -> u64 {
    let mut hasher = rustc_hash::FxHasher::default();
    len.hash(&mut hasher);
    for glyph in layout.glyphs.iter().take(len) {
        glyph.bytes.hash(&mut hasher);
        glyph.codec.hash(&mut hasher);
        glyph.x.hash(&mut hasher);
        glyph.y.hash(&mut hasher);
        glyph.width.hash(&mut hasher);
        glyph.height.hash(&mut hasher);
        glyph.style.hash(&mut hasher);
        glyph.draw_mode.hash(&mut hasher);
        glyph.bno.hash(&mut hasher);
    }
    hasher.finish()
}

pub(super) fn incremental_identity(prev: u64, revision: u64, visible: u64, base_key: u64) -> u64 {
    let mut h = prev ^ 0x9e37_79b9_7f4a_7c15;
    h = (h ^ revision).wrapping_mul(0x100_0000_01b3);
    h = (h ^ visible).wrapping_mul(0x100_0000_01b3);
    (h ^ base_key).wrapping_mul(0x100_0000_01b3)
}
