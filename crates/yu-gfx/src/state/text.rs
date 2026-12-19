mod clear;
mod derive;
mod font;
mod frame;
mod freeze;
mod lower;
mod paint;

pub(crate) use lower::GlyphChainOffsets;

use crate::layer::CopyId;
use crate::layer::LayerId;
use crate::text::MAX_TEXT_DRAWS_PER_LAYER;
use crate::text::TextDraw;
use crate::text::TextDrawKey;
use crate::text::TextGlyph;
use crate::text::TextGlyphStyle;
use crate::text::TextStyle;

#[derive(Clone, Debug, Default)]
pub struct LayerTexts {
    pub draws: std::collections::VecDeque<TextDraw>,

    pub(super) seen: rustc_hash::FxHashMap<u64, Vec<TextDrawKey>>,
    pub(super) dropped: u64,

    pub(super) revision: u64,
}

impl LayerTexts {
    pub(super) fn push(&mut self, draw: TextDraw) -> bool {
        let fp = draw.fingerprint();
        if self
            .seen
            .get(&fp)
            .is_some_and(|bucket| bucket.iter().any(|key| key.matches_draw(&draw)))
        {
            return false;
        }
        if self.draws.len() >= MAX_TEXT_DRAWS_PER_LAYER {
            let oldest = self.draws.pop_front().expect("len >= cap");
            let ofp = oldest.fingerprint();
            if let Some(bucket) = self.seen.get_mut(&ofp) {
                if let Some(pos) = bucket.iter().position(|key| key.matches_draw(&oldest)) {
                    bucket.remove(pos);
                }
                if bucket.is_empty() {
                    self.seen.remove(&ofp);
                }
            }
            self.dropped += 1;
        }
        self.seen.entry(fp).or_default().push(draw.dedup_key());
        self.draws.push_back(draw);
        true
    }
}

#[derive(Clone, Debug)]
pub struct GlyphChain {
    pub(super) asset: Vec<u8>,

    pub(super) cell: Option<(u32, u32, u32, u32)>,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) tint: Option<u32>,

    pub(super) copy_id: Option<CopyId>,

    pub(super) meido_seq: Option<u64>,

    pub(super) merged: bool,
}

#[derive(Clone, Debug, Default)]
pub struct TextPending {
    pub(super) bytes: Vec<u8>,

    pub(super) flags: Option<Vec<u8>>,
    pub(super) style: TextStyle,
    pub(super) frame: u64,
}

#[derive(Clone, Debug, Default)]
pub struct TextSurface {
    pub(super) layer: Option<LayerId>,
    pub(super) page_seq: u64,

    pub(super) applied: usize,
    pub(super) glyphs: Vec<TextGlyph>,

    pub(super) rev: u64,
}

pub(super) fn text_glyph_from_draw(draw: &yu_model::text::TextGlyphDraw) -> TextGlyph {
    let mut bytes = smallvec::SmallVec::new();
    bytes.extend_from_slice(&draw.bytes);
    TextGlyph {
        bytes,
        codec: draw.codec,
        full: draw.full,
        x: draw.x,
        y: draw.y,
        width: draw.width,
        height: draw.height,
        style: TextGlyphStyle {
            fg: draw.style.fg,
            bg: draw.style.bg,
            antialias: draw.style.antialias,
            gradation: draw.style.gradation,
            bold: draw.style.bold,
        },
        draw_mode: draw.draw_mode,
        bno: draw.bno,
    }
}

pub fn text_layer_path(raw: &[u8]) -> LayerId {
    if raw.is_empty() {
        return LayerId::new(Vec::new());
    }
    crate::path::normalize(raw, None, raw.ends_with(b"/")).path
}
