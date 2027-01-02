mod blend;
mod deferred;
mod execute;
mod plan;

use std::rc::Rc;

pub use blend::blend_channel_shader;
pub use blend::blend_normal_integer;
pub use blend::blend_pixel;
pub use blend::blend_pixel_shader;
pub use blend::layer_alpha;
pub use blend::mul255;
pub(crate) use deferred::DEFAULT_PIXEL_WARM_TICKS;
pub use deferred::Deferred;
pub use deferred::GpuReadback;
pub use deferred::GpuRegionRead;
pub use deferred::PendingCache;
pub use deferred::PixelRegion;
pub use deferred::RELOAD_GAP_BUCKETS;
pub use deferred::RELOAD_GAP_EDGES_SECS;
pub use deferred::ReloadGaps;
pub use deferred::composite_execute_ns;
pub(crate) use deferred::note_pixel_read;
pub(crate) use deferred::note_pixel_reload;
pub(crate) use deferred::note_readback_failure;
pub(crate) use deferred::pixel_clock;
pub(crate) use deferred::pixel_leaf_is_hot;
pub use deferred::pixel_reload_gaps;
pub use deferred::reload_gap_bucket;
pub(crate) use deferred::set_pixel_clock;
pub(crate) use deferred::set_pixel_warm_ticks;
pub(crate) use deferred::take_pixel_read_bytes;
pub(crate) use deferred::take_readback_failure;
pub use plan::GpuCanvasFill;
pub use plan::GpuCompositeLayer;
pub use plan::GpuCompositePlan;
pub use plan::GpuPaintPatch;

use crate::BlendMode;
use crate::FilterMode;
use crate::FrozenFill;
use crate::Layer;
use crate::SizeU32;
use crate::TextureFilter;
use crate::surface::FrozenAsset;
use crate::surface::FrozenSurface;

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

#[derive(Clone, PartialEq)]
pub struct Composite {
    pub(crate) size: SizeU32,
    pub(crate) clear: [u8; 4],
    pub(crate) inputs: smallvec::SmallVec<[Input; 4]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TransitionInput {
    pub(crate) mask: FrozenSurface,
    pub(crate) t: i16,
    pub(crate) ta: i16,
    pub(crate) layer_a: i16,
}

#[derive(PartialEq)]
pub struct Input {
    pub(crate) surface: FrozenSurface,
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

impl Clone for Input {
    fn clone(&self) -> Self {
        Self {
            surface: self.surface.shared(crate::HoldKind::Snapshot),
            mode: self.mode,
            raw_alpha: self.raw_alpha,
            pixel_alpha: self.pixel_alpha,
            flip: self.flip,
            filter: self.filter,
            src: self.src,
            covered: self.covered,
            origin: self.origin,
            extent: self.extent,
            transition: self.transition.clone(),
            dst: self.dst,
            size: self.size,
        }
    }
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
        let depth = self.pending_depth();
        let storage = cache.composite_storage(self, depth);
        Some(FrozenSurface::Asset(FrozenAsset {
            key: Rc::default(),
            source_file: None,
            storage,
            decoded: false,
            read_at: std::cell::Cell::new(0),
            canvas: size,
            origin: (0, 0),
            covered: size,
            display: size,
        }))
    }

    fn pending_depth(&self) -> u8 {
        self.inputs
            .iter()
            .map(|input| {
                input
                    .surface
                    .pending_depth()
                    .max(input.transition.as_ref().map_or(0, |t| t.mask.pending_depth()))
            })
            .max()
            .unwrap_or(0)
    }
}
