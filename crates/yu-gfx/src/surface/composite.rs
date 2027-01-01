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
use yu_diag::Diag;

use crate::BlendMode;
use crate::FilterMode;
use crate::FrozenFill;
use crate::Layer;
use crate::SizeU32;
use crate::TextureFilter;
use crate::surface::FrozenAsset;
use crate::surface::Paint;
use crate::surface::PaintPatch;
use crate::surface::PixelStorage;
use crate::surface::Texture;
use crate::surface::frozen::FrozenSurface;

const MAX_PENDING_DEPTH: u8 = 16;
const REGION_MEMO: usize = 4;

#[derive(Default)]
pub struct PendingCache(RefCell<Weak<Deferred>>);

pub type GpuReadback = Rc<dyn Fn() -> Result<Rc<Texture>, Diag>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelRegion {
    pub x: u32,

    pub y: u32,

    pub width: u32,

    pub height: u32,
}

pub type GpuRegionRead = Rc<dyn Fn(PixelRegion) -> Result<Rc<Texture>, Diag>>;

thread_local! {
    static READBACK_FAILURE: RefCell<Option<Diag>> = const { RefCell::new(None) };
}

pub(crate) fn note_readback_failure(diag: Diag) {
    READBACK_FAILURE.with(|slot| *slot.borrow_mut() = Some(diag));
}

pub(crate) fn take_readback_failure() -> Option<Diag> {
    READBACK_FAILURE.with(|slot| slot.borrow_mut().take())
}

pub struct Deferred {
    depth: u8,
    kind: DeferredKind,
    pub(super) result: OnceCell<Rc<Texture>>,
    fallback: OnceCell<Rc<Texture>>,
}

enum DeferredKind {
    Composite(RefCell<Option<Box<Composite>>>),
    Patched {
        base: Rc<Deferred>,
        paints: Vec<PaintPatch>,
    },
    Lazy {
        size: SizeU32,
        read: GpuReadback,
        region: Option<GpuRegionRead>,
        region_result: RefCell<Vec<(PixelRegion, Rc<Texture>)>>,
    },
}

impl Deferred {
    pub(super) fn cpu_pixels_bytes(&self) -> usize {
        let memo = self.result.get().map_or(0, |pixels| pixels.rgba.len());
        match &self.kind {
            DeferredKind::Lazy { region_result, .. } => {
                memo + region_result
                    .borrow()
                    .iter()
                    .map(|(_, pixels)| pixels.rgba.len())
                    .sum::<usize>()
            }
            _ => memo,
        }
    }

    pub(super) fn depth(&self) -> u8 {
        if self.result.get().is_some() { 0 } else { self.depth }
    }

    pub(super) fn lazy(size: SizeU32, read: GpuReadback, region: Option<GpuRegionRead>) -> Rc<Self> {
        Rc::new(Self {
            depth: 0,
            kind: DeferredKind::Lazy {
                size,
                read,
                region,
                region_result: RefCell::new(Vec::new()),
            },
            result: OnceCell::new(),
            fallback: OnceCell::new(),
        })
    }

    pub(super) fn read_region(&self, region: PixelRegion) -> Option<Result<Rc<Texture>, Diag>> {
        if self.result.get().is_some() || region.width == 0 || region.height == 0 {
            return None;
        }
        let DeferredKind::Lazy {
            region: Some(read),
            region_result,
            ..
        } = &self.kind
        else {
            return None;
        };
        if let Some((_, pixels)) = region_result.borrow().iter().find(|(cached, _)| *cached == region) {
            return Some(Ok(Rc::clone(pixels)));
        }
        let pixels = read(region);
        if let Ok(pixels) = &pixels {
            let mut memo = region_result.borrow_mut();
            if memo.len() >= REGION_MEMO {
                memo.remove(0);
            }
            memo.push((region, Rc::clone(pixels)));
        }
        Some(pixels)
    }

    pub(crate) fn with_paints(self: &Rc<Self>, paints: &[PaintPatch]) -> Rc<Self> {
        let (base, prior): (Rc<Deferred>, &[PaintPatch]) = match &self.kind {
            DeferredKind::Composite(_) | DeferredKind::Lazy { .. } => (Rc::clone(self), &[]),
            DeferredKind::Patched { base, paints: prior } => (Rc::clone(base), prior.as_slice()),
        };
        let mut merged = Vec::with_capacity(prior.len() + paints.len());
        merged.extend_from_slice(prior);
        merged.extend_from_slice(paints);
        Rc::new(Self {
            depth: base.depth,
            kind: DeferredKind::Patched { base, paints: merged },
            result: OnceCell::new(),
            fallback: OnceCell::new(),
        })
    }

    fn materialize(&self) -> Result<Rc<Texture>, Diag> {
        match &self.kind {
            DeferredKind::Composite(op) => {
                let op = op.borrow_mut().take().expect("acyclic composite");
                Ok(Rc::new(op.execute()))
            }
            DeferredKind::Patched { base, paints } => {
                let mut texture = (*base.read_pixels()?).clone();
                for &(paint, region) in paints {
                    paint.apply(&mut texture, region);
                }
                Ok(Rc::new(texture))
            }
            DeferredKind::Lazy { read, .. } => read(),
        }
    }

    pub(super) fn read_pixels(&self) -> Result<Rc<Texture>, Diag> {
        if let Some(hit) = self.result.get() {
            return Ok(Rc::clone(hit));
        }
        let pixels = self.materialize()?;
        let _ = self.result.set(Rc::clone(&pixels));
        Ok(pixels)
    }

    pub(super) fn pixels(&self) -> &Rc<Texture> {
        if let Some(hit) = self.result.get() {
            return hit;
        }
        let size = self.size();
        match self.materialize() {
            Ok(pixels) => self.result.get_or_init(|| pixels),
            Err(diag) => {
                note_readback_failure(diag);
                self.fallback.get_or_init(|| Rc::new(Texture::transparent(size)))
            }
        }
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
            DeferredKind::Lazy { size, .. } => *size,
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct GpuCompositeLayer {
    pub solid: Option<[u8; 4]>,
    pub fill_canvas: Option<GpuCanvasFill>,
    pub source: FrozenSurface,
    pub src_x: u32,
    pub src_y: u32,
    pub dst_x: u32,
    pub dst_y: u32,
    pub width: u32,
    pub height: u32,
    pub layer_a: i16,
    pub pixel_alpha: bool,
    pub mode_code: u8,
}

pub type GpuPaintPatch = (bool, [u8; 4], Option<(i64, i64, i64, i64)>);

#[derive(Debug, PartialEq)]
pub struct GpuCanvasFill {
    pub rgba: [u8; 4],
    pub padding: [u8; 4],
    pub covered: SizeU32,
}

#[derive(Debug, PartialEq)]
pub struct GpuCompositePlan {
    pub size: SizeU32,
    pub clear: [u8; 4],
    pub layers: Vec<GpuCompositeLayer>,
    pub paints: Vec<GpuPaintPatch>,
}

impl Deferred {
    pub(crate) fn gpu_plan(&self) -> Option<GpuCompositePlan> {
        if self.result.get().is_some() {
            return None;
        }
        let (root_op, patch_paints) = match &self.kind {
            DeferredKind::Composite(op) => (op, &[][..]),
            DeferredKind::Patched { base, paints } => match &base.kind {
                DeferredKind::Composite(op) => (op, paints.as_slice()),
                DeferredKind::Patched { .. } | DeferredKind::Lazy { .. } => return None,
            },
            DeferredKind::Lazy { .. } => return None,
        };
        let borrowed = root_op.borrow();
        let op = borrowed.as_deref()?;
        let mut layers = Vec::with_capacity(op.inputs.len());
        for input in &op.inputs {
            if input.transition.is_some()
                || input.flip != (false, false)
                || input.extent != input.covered
                || input.filter == crate::FilterMode::Anisotropic
                || input.raw_alpha <= 0
            {
                return None;
            }
            let local_x = i64::from(input.dst.0) - input.origin.0;
            let local_y = i64::from(input.dst.1) - input.origin.1;
            if local_x < 0 || local_y < 0 {
                return None;
            }
            let local_x = u32::try_from(local_x).ok()?;
            let local_y = u32::try_from(local_y).ok()?;
            match &input.surface {
                FrozenSurface::Asset(asset) => {
                    let end_x = local_x.checked_add(input.size.width)?;
                    let end_y = local_y.checked_add(input.size.height)?;
                    if end_x > asset.covered.width || end_y > asset.covered.height {
                        return None;
                    }
                    let src_x = asset.origin.0.checked_add(local_x)?;
                    let src_y = asset.origin.1.checked_add(local_y)?;
                    layers.push(GpuCompositeLayer {
                        solid: None,
                        fill_canvas: None,
                        source: input.surface.clone(),
                        src_x,
                        src_y,
                        dst_x: input.dst.0,
                        dst_y: input.dst.1,
                        width: input.size.width,
                        height: input.size.height,
                        layer_a: input.raw_alpha,
                        pixel_alpha: input.pixel_alpha,
                        mode_code: input.mode.code(),
                    });
                }
                FrozenSurface::Fill(fill) => {
                    let uniform = fill.padding == [0; 4]
                        && fill.covered.width == input.covered.width
                        && fill.covered.height == input.covered.height;
                    if uniform {
                        layers.push(GpuCompositeLayer {
                            solid: Some(fill.rgba),
                            fill_canvas: None,
                            source: input.surface.clone(),
                            src_x: 0,
                            src_y: 0,
                            dst_x: input.dst.0,
                            dst_y: input.dst.1,
                            width: input.size.width,
                            height: input.size.height,
                            layer_a: input.raw_alpha,
                            pixel_alpha: input.pixel_alpha,
                            mode_code: input.mode.code(),
                        });
                    } else if local_x == 0 && local_y == 0 {
                        layers.push(GpuCompositeLayer {
                            solid: None,
                            fill_canvas: Some(GpuCanvasFill {
                                rgba: fill.rgba,
                                padding: fill.padding,
                                covered: fill.covered,
                            }),
                            source: input.surface.clone(),
                            src_x: 0,
                            src_y: 0,
                            dst_x: input.dst.0,
                            dst_y: input.dst.1,
                            width: input.size.width,
                            height: input.size.height,
                            layer_a: input.raw_alpha,
                            pixel_alpha: input.pixel_alpha,
                            mode_code: input.mode.code(),
                        });
                    } else {
                        return None;
                    }
                }
            }
        }
        let mut paints_out = Vec::with_capacity(patch_paints.len());
        for &(paint, region) in patch_paints {
            let entry = match paint {
                Paint::Alpha(a) => (true, [0, 0, 0, a], region),
                Paint::Color(rgba) => (false, rgba, region),
            };
            paints_out.push(entry);
        }
        Some(GpuCompositePlan {
            size: op.size,
            clear: op.clear,
            layers,
            paints: paints_out,
        })
    }
}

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
                    fallback: OnceCell::new(),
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
