mod image;
mod layer;
mod op;

use std::sync::Arc;

pub use image::DirectNormalDraw;
pub use image::DrawImageStyle;
pub use image::FlipMode;
pub use image::draw_direct_normal;
pub use image::draw_image;
pub(super) use op::draw_op;

use crate::core::Surface;
use crate::soft::render::ImageRef;

pub enum Snapshot {
    Ready(Arc<Surface>),
    Pending {
        canvas: yu_gfx::SizeU32,
        pixels: std::cell::LazyCell<Arc<Surface>, Box<dyn FnOnce() -> Arc<Surface>>>,
    },
}

impl Snapshot {
    pub(super) fn frozen(surface: &yu_gfx::FrozenSurface) -> Self {
        if surface.pending_depth() == 0 {
            return Self::Ready(Arc::new(Surface::from_frozen(surface)));
        }
        let input = surface.clone();
        Self::Pending {
            canvas: input.canvas(),
            pixels: std::cell::LazyCell::new(Box::new(move || Arc::new(Surface::from_frozen(&input)))),
        }
    }

    pub(crate) fn dimensions(&self) -> (u32, u32) {
        match self {
            Self::Ready(surface) => (surface.width, surface.height),
            Self::Pending { canvas, .. } => (canvas.width, canvas.height),
        }
    }

    pub(super) fn resolve(&self) -> &Arc<Surface> {
        match self {
            Self::Ready(surface) => surface,
            Self::Pending { pixels, .. } => pixels,
        }
    }
}

pub(super) struct OwnedImage {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) rgba: Vec<u8>,
}

impl OwnedImage {
    pub(super) fn as_image(&self) -> ImageRef<'_> {
        ImageRef {
            width: self.width,
            height: self.height,
            rgba: &self.rgba,
        }
    }
}

pub(super) fn axis_sample(d: u32, dest_len: u32, source_len: u32) -> (u32, u32) {
    let t16 = (i64::from(d) * 2 + 1)
        .saturating_mul(i64::from(source_len))
        .saturating_mul(32768)
        / i64::from(dest_len)
        - 32768;
    let t16 = t16.max(0);
    let index = (t16 >> 16) as u32;
    if index >= source_len {
        (source_len - 1, 0)
    } else {
        (index, (t16 & 0xffff) as u32)
    }
}
