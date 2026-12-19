mod gfx_capture;
mod layer_capture;

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

pub use gfx_capture::GfxCapture;
use yu_diag::Diag;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::CopySource;
use yu_gfx::GfxState;
use yu_gfx::Layer;
use yu_gfx::LayerCapture;
use yu_gfx::Op;
use yu_gfx::SizeU32;
use yu_gfx::TextureRef;
use yu_render::soft::SoftRenderer;
use yu_render::soft::Surface;
use yu_render::soft::Texture;
use yu_render::soft::TextureStore;
use yu_render::soft::png;
use yu_render::soft::scale_region_display;
use yu_vfs::SharedMem;
use yu_vm::event::CapturedImage;

#[derive(Clone)]
pub enum MirrorPixels {
    Surface(Arc<Surface>),
    Texture(Rc<Texture>),
}

impl MirrorPixels {
    pub fn width(&self) -> u32 {
        match self {
            Self::Surface(surface) => surface.width,
            Self::Texture(texture) => texture.width,
        }
    }

    pub fn height(&self) -> u32 {
        match self {
            Self::Surface(surface) => surface.height,
            Self::Texture(texture) => texture.height,
        }
    }

    pub fn rgba(&self) -> &[u8] {
        match self {
            Self::Surface(surface) => &surface.rgba,
            Self::Texture(texture) => &texture.rgba,
        }
    }

    fn to_surface(&self) -> Surface {
        Surface {
            width: self.width(),
            height: self.height(),
            rgba: self.rgba().to_vec(),
        }
    }

    pub fn ptr_eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Surface(a), Self::Surface(b)) => Arc::ptr_eq(a, b),
            (Self::Texture(a), Self::Texture(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

#[derive(Clone)]
pub struct SharedCapture(pub Rc<std::cell::RefCell<GfxCapture>>);

impl SharedCapture {
    pub fn connect_glyph_loader(&self, state: &mut GfxState) {
        let capture = self.clone();
        state.set_glyph_loader(move |key| {
            let mut capture = capture.0.try_borrow_mut().ok()?;
            let store = capture.soft.textures_mut();
            if !store.cached(key) {
                store.begin_frame();
            }
            store.resolve_shared(key).ok()
        });
    }

    pub fn set_source(&mut self, source: Box<dyn yu_render::core::SnapshotSource>) {
        self.0.borrow_mut().set_source(source);
    }

    pub fn set_eager(&mut self, eager: bool) {
        self.0.borrow_mut().set_eager(eager);
    }

    pub fn set_last_screen(&self, screen: Option<Arc<Surface>>) {
        self.0.borrow_mut().set_last_screen(screen);
    }
}

impl LayerCapture for SharedCapture {
    fn capture(&mut self, state: &GfxState, id: &[u8]) -> Result<Option<CapturedImage>, Diag> {
        self.0.borrow_mut().capture(state, id)
    }

    fn restore(&mut self, state: &mut GfxState, id: &[u8], image: &CapturedImage) -> Result<bool, Diag> {
        self.0.borrow_mut().restore(state, id, image)
    }
}

pub fn crop_mirror_region(base: MirrorPixels, copy: &yu_gfx::CopyOp) -> Option<MirrorPixels> {
    let (sw, sh) = (base.width(), base.height());
    let (x0, y0, x1, y1) = copy.region.resolve(sw, sh);
    let (width, height) = copy.output_size(sw, sh)?;
    if (width, height) == (sw, sh) && x0 <= 0 && y0 <= 0 && x1 >= i64::from(sw) - 1 && y1 >= i64::from(sh) - 1 {
        return Some(base);
    }
    let mut surface = Surface::new(width, height, [0; 4]);
    yu_render::core::blit_rgba(sw, sh, base.rgba(), &mut surface, x0, y0, x1, y1);
    Some(MirrorPixels::Surface(Arc::new(surface)))
}

fn synthetic_key(png: &[u8]) -> Vec<u8> {
    use sha2::Digest;
    use sha2::Sha256;
    let digest = Sha256::digest(png);
    let mut key = b"__synth/thumb-".to_vec();
    for byte in &digest[..8] {
        key.extend_from_slice(format!("{byte:02x}").as_bytes());
    }
    key.extend_from_slice(b".png");
    key
}

fn intended_size(state: &GfxState, layer: &Layer) -> Option<(u32, u32)> {
    fn usable(size: SizeU32) -> Option<(u32, u32)> {
        (size.width > 1 || size.height > 1).then_some((size.width, size.height))
    }
    if let Some(size) = layer.image_size().and_then(usable) {
        return Some(size);
    }
    let mut texture = layer.texture.clone();
    for _ in 0..8 {
        let TextureRef::Snapshot(copy_id) = texture else {
            break;
        };
        let Some(copy) = state.copies().iter().rev().find(|copy| copy.id == copy_id) else {
            break;
        };
        if copy.region != yu_gfx::CopyRegion::Full {
            return None;
        }
        let CopySource::Layer(source) = &copy.source else {
            break;
        };
        let Some(source_layer) = state.layer(source) else {
            break;
        };
        if let Some(size) = source_layer.image_size().and_then(usable) {
            return Some(size);
        }
        texture = source_layer.texture.clone();
    }
    None
}
