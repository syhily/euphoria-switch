mod budget;
mod replay;

use std::collections::VecDeque;
use std::rc::Rc;

pub use budget::CatchUpBudget;
pub(crate) use budget::CatchUpCounters;
pub use budget::CatchUpStats;
pub use budget::FallbackReason;
use rustc_hash::FxHashMap;
use yu_diag::Diag;

use crate::FrozenSurface;
use crate::error;
use crate::layer::LayerId;
use crate::layer::TextureRef;
use crate::state::GfxState;
use crate::state::TextPaintRequest;
use crate::state::TextRasterizer;
use crate::surface::Texture;
use crate::text::TextDraw;

const MAX_ENTRIES: usize = 16;

const MAX_BYTES: usize = 32 * 1024 * 1024;

const MAX_REPORTED: usize = 64;

#[derive(Clone, PartialEq)]
struct ImageKey {
    texture: TextureRef,

    seq: u64,
}

struct ImageEntry {
    key: ImageKey,
    surface: Rc<FrozenSurface>,
    texture: Option<Rc<Texture>>,
    bytes: usize,
    stamp: u64,
}

struct TextEntry {
    image_stamp: u64,
    text_rev: u64,
    auto_rev: u64,
    surface: Rc<Texture>,
    bytes: usize,
}

#[derive(Default)]
pub(crate) struct CatchUpCache {
    images: FxHashMap<LayerId, ImageEntry>,
    texts: FxHashMap<LayerId, TextEntry>,
    image_bytes: usize,
    text_bytes: usize,
    stamp: u64,
}

impl CatchUpCache {
    fn next_stamp(&mut self) -> u64 {
        self.stamp = self.stamp.wrapping_add(1);
        self.stamp
    }

    pub(crate) fn forget_layer(&mut self, id: &LayerId) {
        if let Some(old) = self.images.remove(id) {
            self.image_bytes = self.image_bytes.saturating_sub(old.bytes);
        }
        if let Some(old) = self.texts.remove(id) {
            self.text_bytes = self.text_bytes.saturating_sub(old.bytes);
        }
    }

    fn image(&mut self, id: &LayerId, key: &ImageKey) -> Option<(Rc<FrozenSurface>, u64)> {
        let stamp = self.stamp;
        let entry = self.images.get_mut(id)?;
        if entry.key != *key {
            return None;
        }
        entry.stamp = stamp;
        Some((Rc::clone(&entry.surface), stamp))
    }

    fn insert_image(&mut self, id: &LayerId, key: ImageKey, surface: Rc<FrozenSurface>) -> u64 {
        self.forget_layer(id);
        let canvas = surface.canvas();
        let bytes = canvas.width as usize * canvas.height as usize * 4;
        self.image_bytes += bytes;
        let stamp = self.next_stamp();
        self.images.insert(
            id.clone(),
            ImageEntry {
                key,
                surface,
                texture: None,
                bytes,
                stamp,
            },
        );
        while self.images.len() > MAX_ENTRIES || self.image_bytes > MAX_BYTES {
            let victim = self
                .images
                .iter()
                .filter(|(other, _)| **other != *id)
                .min_by_key(|(_, entry)| entry.stamp)
                .map(|(other, _)| other.clone());
            let Some(victim) = victim else {
                break;
            };
            self.forget_layer(&victim);
        }
        stamp
    }

    fn materialize(&mut self, id: &LayerId, surface: &Rc<FrozenSurface>, texture: Rc<Texture>) {
        if let Some(entry) = self.images.get_mut(id)
            && Rc::ptr_eq(&entry.surface, surface)
        {
            entry.texture = Some(texture);
        }
    }

    fn text(&mut self, id: &LayerId, image_stamp: u64, text_rev: u64, auto_rev: u64) -> Option<Rc<Texture>> {
        let entry = self.texts.get(id)?;
        (entry.image_stamp == image_stamp && entry.text_rev == text_rev && entry.auto_rev == auto_rev)
            .then(|| Rc::clone(&entry.surface))
    }

    fn insert_text(&mut self, id: &LayerId, image_stamp: u64, text_rev: u64, auto_rev: u64, surface: Rc<Texture>) {
        let bytes = surface.rgba.len();
        if let Some(old) = self.texts.remove(id) {
            self.text_bytes = self.text_bytes.saturating_sub(old.bytes);
        }
        self.text_bytes += bytes;
        self.texts.insert(
            id.clone(),
            TextEntry {
                image_stamp,
                text_rev,
                auto_rev,
                surface,
                bytes,
            },
        );
        while self.texts.len() > MAX_ENTRIES || self.text_bytes > MAX_BYTES {
            let victim = self
                .texts
                .iter()
                .filter(|(other, _)| **other != *id)
                .min_by_key(|(_, entry)| entry.image_stamp)
                .map(|(other, _)| other.clone());
            let Some(victim) = victim else {
                break;
            };
            if let Some(old) = self.texts.remove(&victim) {
                self.text_bytes = self.text_bytes.saturating_sub(old.bytes);
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct CatchUpReported {
    reasons: FxHashMap<LayerId, Vec<FallbackReason>>,
    order: VecDeque<LayerId>,
}

impl GfxState {
    pub fn set_catch_up_budget(&mut self, budget: CatchUpBudget) {
        self.config.catch_up = budget;
    }

    pub fn catch_up_stats(&self) -> CatchUpStats {
        self.catch_up_counters.snapshot()
    }

    pub fn reset_catch_up_stats(&self) {
        self.catch_up_counters.reset();
    }

    pub fn layer_needs_catch_up(&self, id: &LayerId) -> bool {
        self.surface_has_pending_draws(id)
    }

    pub fn processed_layer_pixels(&self, id: &LayerId) -> Option<Rc<Texture>> {
        if !self.layer_needs_catch_up(id) {
            return None;
        }
        self.catch_up_counters.bump_attempt();
        match self.catch_up_pixels(id) {
            Ok(texture) => Some(texture),
            Err(reason) => {
                self.note_catch_up_fallback(id, reason);
                None
            }
        }
    }

    fn catch_up_pixels(&self, id: &LayerId) -> Result<Rc<Texture>, FallbackReason> {
        let layer = self.layer(id).ok_or(FallbackReason::MissingField)?;
        let key = ImageKey {
            texture: layer.texture.clone(),
            seq: self.pixel_last_seq.get(id).copied().unwrap_or(0),
        };
        let image_hit = self.catch_up_cache.borrow_mut().image(id, &key);
        let (surface, stamp) = match image_hit {
            Some(hit) => {
                self.catch_up_counters.bump_image_hit();
                hit
            }
            None => {
                let mut replay = replay::Replay::new(self, self.config.catch_up);
                let surface = replay.pixels(id, 0, None)?;
                self.catch_up_counters.add_pixel_ops(replay.pixel_ops());
                let stamp = self
                    .catch_up_cache
                    .borrow_mut()
                    .insert_image(id, key, Rc::clone(&surface));
                (surface, stamp)
            }
        };
        let text_rev = self.text_draws.get(id).map_or(0, |texts| texts.revision);
        let auto_rev = match self.text_surface.layer.as_ref() {
            Some(target) if target == id => self.text_surface.rev,
            _ => 0,
        };
        if text_rev == 0 && auto_rev == 0 {
            if let Some(texture) = self
                .catch_up_cache
                .borrow()
                .images
                .get(id)
                .filter(|entry| Rc::ptr_eq(&entry.surface, &surface))
                .and_then(|entry| entry.texture.clone())
            {
                return Ok(texture);
            }
            let texture = Rc::new(surface.to_texture());
            self.catch_up_cache
                .borrow_mut()
                .materialize(id, &surface, Rc::clone(&texture));
            return Ok(texture);
        }
        let text_hit = self.catch_up_cache.borrow_mut().text(id, stamp, text_rev, auto_rev);
        if let Some(hit) = text_hit {
            self.catch_up_counters.bump_text_hit();
            return Ok(hit);
        }
        let painted = self.paint_layer_text((*surface).clone(), id)?;
        let texture = Rc::new(painted.to_texture());
        self.catch_up_cache
            .borrow_mut()
            .insert_text(id, stamp, text_rev, auto_rev, Rc::clone(&texture));
        Ok(texture)
    }

    fn paint_layer_text(&self, surface: FrozenSurface, id: &LayerId) -> Result<FrozenSurface, FallbackReason> {
        let mut rasterizer = self.text_rasterizer.borrow_mut();
        let Some(rasterize) = rasterizer.as_mut() else {
            return Err(FallbackReason::TextUnavailable);
        };
        let mut surface = surface;
        if let Some(texts) = self.text_draws.get(id) {
            for draw in &texts.draws {
                surface = Self::paint_draw(rasterize, surface, draw)?;
            }
        }
        if self.text_surface.layer.as_ref() == Some(id) && !self.text_surface.glyphs.is_empty() {
            let Some(layout) = self.text_layout_now() else {
                return Err(FallbackReason::TextUnavailable);
            };
            let Some(paint) = rasterize(TextPaintRequest::Layout(&layout)) else {
                return Err(FallbackReason::TextUnavailable);
            };
            surface = surface.edit_pixels(|texture| paint(&mut texture.rgba, texture.width, texture.height));
        }
        Ok(surface)
    }

    fn paint_draw(
        rasterize: &mut TextRasterizer,
        surface: FrozenSurface,
        draw: &TextDraw,
    ) -> Result<FrozenSurface, FallbackReason> {
        let Some(paint) = rasterize(TextPaintRequest::Draw(draw)) else {
            return Err(FallbackReason::TextUnavailable);
        };
        Ok(surface.edit_pixels(|texture| paint(&mut texture.rgba, texture.width, texture.height)))
    }

    pub(crate) fn paint_frozen_texts(
        &self,
        surface: FrozenSurface,
        texts: &[TextDraw],
    ) -> Result<FrozenSurface, FallbackReason> {
        if texts.is_empty() {
            return Ok(surface);
        }
        let mut rasterizer = self.text_rasterizer.borrow_mut();
        let Some(rasterize) = rasterizer.as_mut() else {
            return Err(FallbackReason::TextUnavailable);
        };
        let mut painted = surface;
        for draw in texts {
            painted = Self::paint_draw(rasterize, painted, draw)?;
        }
        Ok(painted)
    }

    pub(crate) fn pixel_history_lost(&self, id: &LayerId) -> bool {
        self.pixel_history_lost.contains(id)
    }

    pub(crate) fn mark_pixel_history_lost(&mut self, id: &LayerId) {
        if self.pixel_history_lost.insert(id.clone()) {
            self.catch_up_cache.borrow_mut().forget_layer(id);
        }
    }

    pub(crate) fn note_pixel_seq(&mut self, id: &LayerId, seq: u64) {
        let entry = self.pixel_last_seq.entry(id.clone()).or_insert(0);
        *entry = (*entry).max(seq);
    }

    pub(crate) fn forget_pixels(&mut self, id: &LayerId) {
        self.pixel_last_seq.remove(id);
        self.pixel_history_lost.remove(id);
        self.catch_up_cache.borrow_mut().forget_layer(id);
        let mut reported = self.catch_up_reported.borrow_mut();
        if reported.reasons.remove(id).is_some() {
            reported.order.retain(|other| other != id);
        }
    }

    fn note_catch_up_fallback(&self, id: &LayerId, reason: FallbackReason) {
        self.catch_up_counters.bump_fallback(reason);
        {
            let mut reported = self.catch_up_reported.borrow_mut();
            if reported
                .reasons
                .get(id)
                .is_some_and(|reasons| reasons.contains(&reason))
            {
                return;
            }
            if !reported.reasons.contains_key(id) {
                while reported.reasons.len() >= MAX_REPORTED {
                    let Some(oldest) = reported.order.pop_front() else {
                        break;
                    };
                    reported.reasons.remove(&oldest);
                }
                reported.order.push_back(id.clone());
            }
            reported.reasons.entry(id.clone()).or_default().push(reason);
        }
        self.catch_up_diags.borrow_mut().push_back(
            error::recoverable(
                error::code::CATCH_UP_FALLBACK,
                format!(
                    "command-time pixels of `{}` fall back to the unprocessed texture: {}",
                    id.display(),
                    reason.name()
                ),
            )
            .at_data(id.as_bytes().to_vec(), 0),
        );
    }

    pub(crate) fn flush_catch_up_diags(&mut self) {
        if self.catch_up_diags.borrow().is_empty() {
            return;
        }
        let diags: Vec<Diag> = self.catch_up_diags.borrow_mut().drain(..).collect();
        let command = if self.cur_call_cmd.is_empty() {
            "CGINFO".to_string()
        } else {
            self.cur_call_cmd.clone()
        };
        for diag in diags {
            self.push_diag(&command, diag);
        }
    }
}
