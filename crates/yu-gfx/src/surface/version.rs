use std::cell::RefCell;
use std::rc::Rc;

use smallvec::SmallVec;
use yu_diag::Diag;

use crate::HoldKind;
use crate::layer::CopyId;
use crate::layer::LayerId;
use crate::layer::SizeU32;
use crate::layer::TextureRef;
use crate::surface::FrozenAsset;
use crate::surface::FrozenSurface;
use crate::surface::PixelStorage;
use crate::surface::Pixels;
use crate::surface::Texture;
use crate::surface::command::SurfaceCommandKind;
use crate::surface::composite::Deferred;
use crate::surface::composite::GpuReadback;

pub fn gpu_surface(canvas: SizeU32, display: SizeU32, read: GpuReadback) -> FrozenSurface {
    gpu_surface_with_region(canvas, display, read, None)
}

pub fn gpu_surface_with_region(
    canvas: SizeU32,
    display: SizeU32,
    read: GpuReadback,
    region: Option<crate::surface::composite::GpuRegionRead>,
) -> FrozenSurface {
    FrozenSurface::Asset(FrozenAsset {
        key: Rc::default(),
        source_file: None,
        read_at: std::cell::Cell::new(0),
        storage: PixelStorage::Composite(Deferred::lazy(canvas, read, region)),
        decoded: false,
        canvas,
        origin: (0, 0),
        covered: canvas,
        display,
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SurfaceKey {
    pub layer: LayerId,

    pub epoch: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SurfaceVersionId(u64);

impl SurfaceVersionId {
    pub(crate) const fn new(raw: u64) -> Self {
        Self(raw)
    }

    pub const fn as_u64(self) -> u64 {
        self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SurfaceSource {
    Version(SurfaceVersionId),

    Texture(TextureRef),
}

#[derive(Debug)]
pub struct SurfaceVersion {
    pub id: SurfaceVersionId,

    pub key: SurfaceKey,

    pub seq: u64,

    pub kind: SurfaceCommandKind,

    pub sources: SmallVec<[SurfaceSource; 2]>,

    pub snapshot: Option<CopyId>,

    pub content: Rc<FrozenSurface>,

    pixels: RefCell<Option<Pixels>>,

    pixels_read_at: std::cell::Cell<u64>,
}

impl PartialEq for SurfaceVersion {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl SurfaceVersion {
    pub(crate) fn new(
        id: SurfaceVersionId,
        key: SurfaceKey,
        seq: u64,
        kind: SurfaceCommandKind,
        sources: SmallVec<[SurfaceSource; 2]>,
        snapshot: Option<CopyId>,
        content: Rc<FrozenSurface>,
    ) -> Self {
        Self {
            id,
            key,
            seq,
            kind,
            sources,
            snapshot,
            content,
            pixels: RefCell::new(None),
            pixels_read_at: std::cell::Cell::new(0),
        }
    }

    pub fn canvas(&self) -> SizeU32 {
        self.content.canvas()
    }

    pub fn size(&self) -> SizeU32 {
        self.content.size()
    }

    pub fn pixel(&self, x: i64, y: i64) -> Option<[u8; 4]> {
        self.content.pixel(x, y)
    }

    #[track_caller]
    pub fn read_pixels(&self, kind: HoldKind) -> Result<Pixels, Diag> {
        let clock = crate::surface::composite::pixel_clock();
        if let Some(hit) = self.pixels.borrow().as_ref() {
            self.pixels_read_at.set(clock);
            crate::surface::composite::note_pixel_read(hit.as_ptr() as usize, hit.bytes());
            return Ok(hit.share_as(kind));
        }
        let texture = self.content.read_pixels(kind)?;
        *self.pixels.borrow_mut() = Some(self.memo(&texture));
        self.pixels_read_at.set(clock);
        Ok(texture)
    }

    fn memo(&self, texture: &Pixels) -> Pixels {
        texture.share_as(HoldKind::LiveSurface)
    }

    pub fn pixels(&self, kind: HoldKind) -> Pixels {
        self.read_pixels(kind).unwrap_or_else(|diag| {
            crate::surface::composite::note_readback_failure(diag);
            Pixels::new_as(Texture::transparent(self.content.canvas()), kind)
        })
    }

    pub(crate) fn visit_cpu_leaves(&self, visit: &mut impl FnMut(usize, usize, u64, bool)) {
        self.content.visit_cpu_leaves(visit);
        if let Some(memo) = self.pixels.borrow().as_ref() {
            visit(memo.as_ptr() as usize, memo.bytes(), self.pixels_read_at.get(), true);
        }
    }

    pub(crate) fn evicted(
        &self,
        reload: &crate::state::AssetLoader,
        store_held: &std::collections::BTreeSet<usize>,
    ) -> Option<Rc<Self>> {
        let content = self.content.evicted(reload, store_held);
        let memo_cold =
            self.pixels.borrow().is_some() && !crate::surface::composite::pixel_leaf_is_hot(self.pixels_read_at.get());
        if content.is_none() && !memo_cold {
            return None;
        }
        let content = content.map_or_else(|| Rc::clone(&self.content), Rc::new);
        let pixels = if memo_cold {
            None
        } else {
            self.pixels
                .borrow()
                .as_ref()
                .map(|memo| memo.share_as(HoldKind::LiveSurface))
        };
        let pixels_read_at = if memo_cold { 0 } else { self.pixels_read_at.get() };
        Some(Rc::new(Self {
            id: self.id,
            key: self.key.clone(),
            seq: self.seq,
            kind: self.kind,
            sources: self.sources.clone(),
            snapshot: self.snapshot,
            content,
            pixels: RefCell::new(pixels),
            pixels_read_at: std::cell::Cell::new(pixels_read_at),
        }))
    }

    pub(crate) fn pixel_bytes(&self) -> usize {
        match &*self.content {
            FrozenSurface::Asset(asset) => asset.canvas.width as usize * asset.canvas.height as usize * 4,
            FrozenSurface::Fill(_) => 0,
        }
    }

    pub(crate) fn shared_pixel_bytes(&self) -> usize {
        match &*self.content {
            FrozenSurface::Asset(asset) if asset.storage.is_pinned() => self.pixel_bytes(),
            _ => 0,
        }
    }
}
