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
use crate::state::GfxState;
use crate::state::TextPaintRequest;
use crate::state::TextRasterizer;
use crate::surface::Texture;
use crate::text::TextDraw;

const MAX_ENTRIES: usize = 16;

const MAX_BYTES: usize = 32 * 1024 * 1024;

const MAX_REPORTED: usize = 64;

struct TextEntry {
    version: u64,

    text_rev: u64,

    auto_rev: u64,

    surface: Rc<Texture>,

    bytes: usize,
}

#[derive(Default)]
pub(crate) struct CatchUpCache {
    texts: FxHashMap<LayerId, TextEntry>,
    text_bytes: usize,
}

impl CatchUpCache {
    pub(crate) fn forget_layer(&mut self, id: &LayerId) {
        if let Some(old) = self.texts.remove(id) {
            self.text_bytes = self.text_bytes.saturating_sub(old.bytes);
        }
    }

    fn text(&mut self, id: &LayerId, version: u64, text_rev: u64, auto_rev: u64) -> Option<Rc<Texture>> {
        let entry = self.texts.get(id)?;
        (entry.version == version && entry.text_rev == text_rev && entry.auto_rev == auto_rev)
            .then(|| Rc::clone(&entry.surface))
    }

    fn insert_text(&mut self, id: &LayerId, version: u64, text_rev: u64, auto_rev: u64, surface: Rc<Texture>) {
        let bytes = surface.rgba.len();
        if let Some(old) = self.texts.remove(id) {
            self.text_bytes = self.text_bytes.saturating_sub(old.bytes);
        }
        self.text_bytes += bytes;
        self.texts.insert(
            id.clone(),
            TextEntry {
                version,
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
                .min_by_key(|(_, entry)| entry.version)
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

    pub(crate) fn materialize_leaf(&self, id: &LayerId) -> Option<FrozenSurface> {
        self.catch_up_counters.bump_attempt();
        let pixels = self.catch_up_pixels(id).ok()?;
        Some(FrozenSurface::Asset(crate::surface::FrozenAsset::from_full_pixels(
            Rc::default(),
            None,
            pixels,
        )))
    }

    pub(crate) fn materialize_resident(&self, id: &LayerId) -> bool {
        if !self.image_pending(id) {
            return true;
        }
        self.catch_up_counters.bump_attempt();
        match self.catch_up_pixels(id) {
            Ok(_) => true,
            Err(reason) => {
                self.note_catch_up_fallback(id, reason);
                false
            }
        }
    }

    fn catch_up_pixels(&self, id: &LayerId) -> Result<Rc<Texture>, FallbackReason> {
        if self.layer(id).is_none() {
            return Err(FallbackReason::MissingField);
        }
        let version = match self.resident_version(id) {
            Some(hit) => {
                self.catch_up_counters.bump_image_hit();
                self.surfaces.borrow_mut().touch(id);
                hit
            }
            None => {
                let mut replay = replay::Replay::new(self, self.config.catch_up);
                let surface = replay.pixels(id, 0, None)?;
                self.catch_up_counters.add_pixel_ops(replay.pixel_ops());
                self.install_resident(id, surface)
            }
        };
        let text_rev = self.text_draws.get(id).map_or(0, |texts| texts.revision);
        let auto_rev = match self.text_surface.layer.as_ref() {
            Some(target) if target == id => self.text_surface.rev,
            _ => 0,
        };
        if text_rev == 0 && auto_rev == 0 {
            return Ok(version.pixels());
        }
        let stamp = version.id.as_u64();
        let text_hit = self.catch_up_cache.borrow_mut().text(id, stamp, text_rev, auto_rev);
        if let Some(hit) = text_hit {
            self.catch_up_counters.bump_text_hit();
            return Ok(hit);
        }
        let painted = self.paint_layer_text((*version.content).clone(), id)?;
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
        self.surfaces.borrow_mut().reset(id);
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
