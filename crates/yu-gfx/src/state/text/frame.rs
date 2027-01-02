use std::collections::BTreeMap;

use crate::error;
use crate::layer::LayerId;
use crate::state::GfxState;
use crate::state::TextView;
use crate::state::cg::SurfaceEdit;
use crate::state::text::TextPending;
use crate::state::text::TextSurface;
use crate::state::text::text_glyph_from_draw;
use crate::state::text::text_layer_path;
use crate::text::TextFlagsSource;
use crate::text::TextLayoutFrame;

impl GfxState {
    pub fn apply_text_frame(&mut self, frame: &yu_model::text::TextFrame) {
        let id = text_layer_path(&frame.layer_id);
        let changed = self.text.text_surface.layer.as_ref() != Some(&id)
            || self.text.text_surface.page_seq != frame.page_clear_seq;
        let pending_style = self.text.style.clone();
        let pending_changed = self.text.text_pending.as_ref().is_none_or(|p| {
            p.bytes != frame.bytes || p.flags.as_deref() != Some(frame.flags.as_slice()) || p.style != pending_style
        });
        if !changed && !pending_changed && frame.steps.is_empty() && self.text.current_text == id {
            return;
        }
        self.windows_state.invalidate_frame();
        if changed {
            let rev = self.text.text_surface.rev.wrapping_add(1);
            self.text.text_surface = TextSurface {
                layer: Some(id.clone()),
                page_seq: frame.page_clear_seq,
                rev,
                ..TextSurface::default()
            };
        }
        self.text.current_text = id;

        if pending_changed {
            self.text.text_pending = Some(TextPending {
                bytes: frame.bytes.clone(),
                flags: Some(frame.flags.clone()),
                style: pending_style,
                frame: self.frame,
            });
        }

        let mut skip = 0usize;
        if frame.first_step < self.text.text_surface.applied {
            skip = self.text.text_surface.applied - frame.first_step;
        }
        for step in frame.steps.iter().skip(skip) {
            match step {
                yu_model::text::TextStep::Glyph(g) => {
                    self.text.text_surface.glyphs.push(text_glyph_from_draw(g));
                }
                yu_model::text::TextStep::PageClear => {
                    self.text.text_surface.glyphs.clear();
                    let layer = self.text.text_surface.layer.clone();
                    if let Some(layer) = layer {
                        self.clear_layer_texts(&layer);
                        if !self.update_surface(&layer, None, SurfaceEdit::PageClear) {
                            self.push_diag(
                                "TEXT",
                                error::recoverable(
                                    error::code::TEXTURE_MISSING,
                                    format!("PageClear could not publish a zero surface for `{}`", layer.display()),
                                ),
                            );
                        }
                    }
                }
            }
        }
        self.text.text_surface.applied = frame.first_step + frame.steps.len();

        if changed || !frame.steps.is_empty() {
            self.text.text_surface.rev = self.text.text_surface.rev.wrapping_add(1);
        }
    }

    pub fn text_layer_surface(&self, raw_id: &[u8]) -> Option<(i64, i64)> {
        if raw_id.is_empty() {
            return None;
        }
        let id = text_layer_path(raw_id);
        let node = self.tree.nodes.get(&id)?;
        let size = node.layer.image_size()?;
        if size.width == 0 || size.height == 0 {
            return None;
        }
        Some((i64::from(size.width), i64::from(size.height)))
    }

    pub fn text_state(&self) -> TextView<'_> {
        match &self.text.text_pending {
            Some(b) => (&b.bytes, b.flags.as_deref(), &b.style, (0, 0)),
            None => (&[], None, &self.text.style, (0, 0)),
        }
    }

    pub(crate) fn text_layout_now(&self) -> Option<TextLayoutFrame> {
        let layer = self.text.text_surface.layer.as_ref()?;
        if self.text.text_surface.glyphs.is_empty() {
            return None;
        }

        if !self.tree.nodes.contains_key(layer) {
            return None;
        }
        let rev = self.text.text_surface.rev;
        if let Some((cached_rev, cached)) = self.text.text_layout_cache.borrow().as_ref()
            && *cached_rev == rev
        {
            return Some(cached.clone());
        }
        let frame = TextLayoutFrame {
            target: Some(layer.clone()),
            origin: (0, 0),
            style: self.text.style.clone(),
            glyphs: self.text.text_surface.glyphs.clone(),
            line_height: self.text.style.line_height(),
            chars: self.text.text_surface.glyphs.len(),
            flags_source: TextFlagsSource::TextFlag,
        };
        *self.text.text_layout_cache.borrow_mut() = Some((rev, frame.clone()));
        Some(frame)
    }

    pub(crate) fn text_draws_now(&self) -> std::sync::Arc<[crate::text::TextDraw]> {
        if let Some((rev, cached)) = self.text.text_draws_cache.borrow().as_ref()
            && *rev == self.text.text_draws_rev
        {
            return std::sync::Arc::clone(cached);
        }
        let draws: std::sync::Arc<[crate::text::TextDraw]> = self
            .text
            .text_draws
            .values()
            .flat_map(|t| t.draws.iter().cloned())
            .collect::<Vec<_>>()
            .into();
        *self.text.text_draws_cache.borrow_mut() = Some((self.text.text_draws_rev, std::sync::Arc::clone(&draws)));
        draws
    }

    pub(crate) fn text_revisions_now(&self) -> BTreeMap<LayerId, u64> {
        self.text
            .text_draws
            .iter()
            .map(|(id, t)| (id.clone(), t.revision))
            .collect()
    }
}
