use crate::surface::FrozenAsset;

mod blend;
mod execute;

use std::cell::OnceCell;
use std::cell::RefCell;
use std::rc::Rc;
use std::rc::Weak;

pub use blend::blend_channel_shader;
pub use blend::blend_normal_integer;
pub use blend::blend_pixel;
pub use blend::blend_pixel_shader;
pub use blend::layer_alpha;
pub use blend::mul255;

use super::PixelStorage;
use super::Texture;
use crate::BlendMode;
use crate::FilterMode;
use crate::FrozenFill;
use crate::Layer;
use crate::SizeU32;
use crate::TextureFilter;
use crate::surface::PaintPatch;
use crate::surface::frozen::FrozenSurface;

const MAX_PENDING_DEPTH: u8 = 16;

#[derive(Default)]
pub struct PendingCache(RefCell<Weak<Deferred>>);

pub struct Deferred {
    depth: u8,
    kind: DeferredKind,
    pub(super) result: OnceCell<Rc<Texture>>,
}

enum DeferredKind {
    Composite(RefCell<Option<Box<Composite>>>),
    Patched {
        base: Rc<Deferred>,
        paints: Vec<PaintPatch>,
    },
}

impl Deferred {
    pub(super) fn depth(&self) -> u8 {
        if self.result.get().is_some() { 0 } else { self.depth }
    }

    pub(crate) fn with_paints(self: &Rc<Self>, paints: &[PaintPatch]) -> Rc<Self> {
        let (base, prior): (Rc<Deferred>, &[PaintPatch]) = match &self.kind {
            DeferredKind::Composite(_) => (Rc::clone(self), &[]),
            DeferredKind::Patched { base, paints: prior } => (Rc::clone(base), prior.as_slice()),
        };
        let mut merged = Vec::with_capacity(prior.len() + paints.len());
        merged.extend_from_slice(prior);
        merged.extend_from_slice(paints);
        Rc::new(Self {
            depth: base.depth,
            kind: DeferredKind::Patched { base, paints: merged },
            result: OnceCell::new(),
        })
    }

    pub(super) fn pixels(&self) -> &Rc<Texture> {
        self.result.get_or_init(|| match &self.kind {
            DeferredKind::Composite(op) => {
                let op = op.borrow_mut().take().expect("acyclic composite");
                Rc::new(op.execute())
            }
            DeferredKind::Patched { base, paints } => {
                let mut texture = (**base.pixels()).clone();
                for &(paint, region) in paints {
                    paint.apply(&mut texture, region);
                }
                Rc::new(texture)
            }
        })
    }

    pub(super) fn size(&self) -> SizeU32 {
        if let Some(pixels) = self.result.get() {
            return SizeU32 {
                width: pixels.width,
                height: pixels.height,
            };
        }
        match &self.kind {
            DeferredKind::Composite(op) => op.borrow().as_ref().map(|op| op.size).expect("acyclic composite"),
            DeferredKind::Patched { base, .. } => base.size(),
        }
    }
}

#[derive(Debug)]
pub struct CompositeLayerInput<'a> {
    pub surface: FrozenSurface,
    pub extent: SizeU32,
    pub x: i64,
    pub y: i64,
    pub layer: &'a Layer,
    pub pixel_alpha: bool,
    pub filters: TextureFilter,
    pub transition: Option<TransitionInput>,
}

#[derive(PartialEq)]
pub struct Composite {
    pub(crate) size: SizeU32,
    pub(crate) clear: [u8; 4],
    pub(crate) inputs: smallvec::SmallVec<[Input; 4]>,
}

impl Composite {
    pub fn new(size: SizeU32, clear: [u8; 4]) -> Self {
        Self {
            size,
            clear,
            inputs: Default::default(),
        }
    }

    pub fn push(&mut self, input: CompositeLayerInput<'_>) -> Option<()> {
        let CompositeLayerInput {
            surface,
            extent,
            x,
            y,
            layer,
            pixel_alpha,
            filters,
            transition,
        } = input;
        let raw_alpha = layer.alpha;
        let mode = layer.blend;
        let ((sx, sy), covered) = match &surface {
            FrozenSurface::Fill(fill) if fill.covered == fill.canvas => ((0, 0), extent),
            FrozenSurface::Fill(fill) if fill.padding != [0; 4] && extent == fill.canvas => ((0, 0), extent),
            FrozenSurface::Fill(fill)
                if fill.padding == [0; 4] && (extent == fill.covered || extent == fill.canvas) =>
            {
                ((0, 0), fill.covered)
            }
            FrozenSurface::Asset(asset) if mode == BlendMode::Normal || extent == asset.canvas() => asset.region(),
            _ => return None,
        };
        let (scale_x, scale_y) = layer.affine_scale();
        let scaled = |value: u32, factor: f64| -> Option<u32> {
            u32::try_from(u64::from(value).checked_mul(factor.abs() as u64)?).ok()
        };
        let extent = SizeU32 {
            width: scaled(extent.width, scale_x)?,
            height: scaled(extent.height, scale_y)?,
        };
        let filter = if extent.width > covered.width || extent.height > covered.height {
            filters.mag
        } else {
            filters.min
        };
        let flip = (scale_x < 0.0, scale_y < 0.0);
        let x = if flip.0 { x - extent.width as i64 } else { x };
        let y = if flip.1 { y - extent.height as i64 } else { y };
        let left = x.max(0);
        let top = y.max(0);
        let right = x.saturating_add(extent.width.into()).min(self.size.width.into());
        let bottom = y.saturating_add(extent.height.into()).min(self.size.height.into());
        if left >= right || top >= bottom {
            return Some(());
        }
        let size = SizeU32 {
            width: (right - left) as u32,
            height: (bottom - top) as u32,
        };

        if transition.is_none()
            && size == self.size
            && mode == BlendMode::Normal
            && raw_alpha >= 256
            && !pixel_alpha
            && let FrozenSurface::Fill(fill) = &surface
            && fill.covered == fill.canvas
            && fill.rgba[3] == 255
        {
            self.inputs.clear();
            self.clear = fill.rgba;
            return Some(());
        }
        self.inputs.push(Input {
            surface,
            mode,
            raw_alpha,
            pixel_alpha,
            flip,
            filter,
            src: (sx, sy),
            covered,
            origin: (x, y),
            extent,
            transition,
            dst: (left as u32, top as u32),
            size,
        });
        Some(())
    }

    pub fn finish(self, cache: &PendingCache) -> Option<FrozenSurface> {
        let base = FrozenSurface::Fill(FrozenFill::new(self.size, self.clear)?);
        if self.inputs.is_empty() {
            return Some(base);
        }
        let size = self.size;
        let depth = self
            .inputs
            .iter()
            .map(|input| {
                input
                    .surface
                    .pending_depth()
                    .max(input.transition.as_ref().map_or(0, |t| t.mask.pending_depth()))
            })
            .max()
            .unwrap_or(0);
        let storage = if depth >= MAX_PENDING_DEPTH {
            PixelStorage::Ready(Rc::new(self.execute()))
        } else {
            let hit = cache.0.borrow().upgrade().filter(
                |op| matches!(&op.kind, DeferredKind::Composite(slot) if slot.borrow().as_deref() == Some(&self)),
            );
            PixelStorage::Composite(hit.unwrap_or_else(|| {
                let op = Rc::new(Deferred {
                    depth: depth + 1,
                    kind: DeferredKind::Composite(RefCell::new(Some(Box::new(self)))),
                    result: OnceCell::new(),
                });
                cache.0.replace(Rc::downgrade(&op));
                op
            }))
        };
        Some(FrozenSurface::Asset(FrozenAsset {
            key: Rc::default(),
            source_file: None,
            storage,
            canvas: size,
            origin: (0, 0),
            covered: size,
            display: size,
        }))
    }
}

#[derive(Debug, PartialEq)]
pub struct TransitionInput {
    pub(crate) mask: FrozenSurface,
    pub(crate) t: i16,
    pub(crate) ta: i16,
    pub(crate) layer_a: i16,
}

#[derive(PartialEq)]
pub struct Input {
    surface: FrozenSurface,
    mode: BlendMode,
    raw_alpha: i16,
    pixel_alpha: bool,
    flip: (bool, bool),
    filter: FilterMode,
    src: (u32, u32),
    covered: SizeU32,
    origin: (i64, i64),
    extent: SizeU32,
    transition: Option<TransitionInput>,
    dst: (u32, u32),
    size: SizeU32,
}

enum Source<'a> {
    Rows(&'a Rc<Texture>),
    Uniform([u8; 4]),
    Canvas(&'a FrozenFill),
    Sampled,
}

fn row_slice_start(pixels: &Texture, sx: u32, sy: u32, x: u32, y: u32, row: u32, origin: (i64, i64)) -> usize {
    let source_x = sx + (i64::from(x) - origin.0) as u32;
    let source_y = sy + (i64::from(y + row) - origin.1) as u32;
    (source_y as usize * pixels.width as usize + source_x as usize) * 4
}
