mod layer_capture;
mod soft_capture;

use std::rc::Rc;

pub use soft_capture::GfxCapture;
use yu_diag::Diag;
use yu_gfx::GfxState;
use yu_gfx::Layer;
use yu_gfx::LayerCapture;
use yu_gfx::SizeU32;
use yu_gfx::TextureRef;
use yu_model::event::CapturedImage;

#[derive(Clone)]
pub struct SharedCapture(pub Rc<std::cell::RefCell<GfxCapture>>);

impl SharedCapture {
    pub fn connect_glyph_loader(&self, state: &mut GfxState) {
        let capture = self.clone();
        state.text.set_glyph_loader(move |key| {
            let capture = capture.0.try_borrow_mut().ok()?;
            let mut store = capture.textures_mut();
            if !store.cached(key) {
                store.begin_frame();
            }
            store.resolve_shared(key, yu_gfx::HoldKind::Readback).ok()
        });
        let capture = self.clone();
        state.assets.set_movie_loader(move |asset, frame| {
            let capture = capture.0.try_borrow_mut().ok()?;
            capture
                .textures_mut()
                .resolve_movie_shared(asset, frame, yu_gfx::HoldKind::LiveSurface)
                .ok()
        });
    }
}

impl LayerCapture for SharedCapture {
    fn capture(&mut self, state: &mut GfxState, id: &[u8]) -> Result<Option<CapturedImage>, Diag> {
        self.0.borrow_mut().capture(state, id)
    }

    fn restore(&mut self, state: &mut GfxState, id: &[u8], image: &CapturedImage) -> Result<bool, Diag> {
        self.0.borrow_mut().restore(state, id, image)
    }
}

fn intended_size(state: &GfxState, layer: &Layer) -> Option<(u32, u32)> {
    fn usable(size: SizeU32) -> Option<(u32, u32)> {
        (size.width > 1 || size.height > 1).then_some((size.width, size.height))
    }
    if let Some(size) = layer.image_size().and_then(usable) {
        return Some(size);
    }
    let TextureRef::Snapshot(copy_id) = &layer.texture else {
        return None;
    };
    state
        .surfaces
        .frozen_surface(*copy_id)
        .map(yu_gfx::FrozenSurface::size)
        .and_then(usable)
}
