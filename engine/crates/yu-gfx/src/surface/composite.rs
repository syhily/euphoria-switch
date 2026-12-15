use std::cell::{OnceCell, RefCell};
use std::rc::{Rc, Weak};

use super::kernels::RowKernel;
use super::{FrozenAsset, FrozenFill, FrozenSurface, PixelStorage, SizeU32, Texture};
use crate::{BlendMode, FilterMode, Layer, TextureFilter};

const MAX_PENDING_DEPTH: u8 = 16;

#[derive(Default)]
pub(crate) struct PendingCache(RefCell<Weak<Deferred>>);

pub(super) struct Deferred {
    depth: u8,
    operation: RefCell<Option<Box<Composite>>>,
    result: OnceCell<Rc<Texture>>,
}

impl Deferred {
    pub(super) fn depth(&self) -> u8 {
        if self.result.get().is_some() {
            0
        } else {
            self.depth
        }
    }

    pub(super) fn pixels(&self) -> &Rc<Texture> {
        self.result.get_or_init(|| {
            let op = self.operation.take().expect("acyclic composite");
            Rc::new(op.execute())
        })
    }

    pub(super) fn size(&self) -> SizeU32 {
        if let Some(pixels) = self.result.get() {
            return SizeU32 {
                width: pixels.width,
                height: pixels.height,
            };
        }
        self.operation
            .borrow()
            .as_ref()
            .map(|op| op.size)
            .expect("acyclic composite")
    }
}

#[inline]
pub fn layer_alpha(alpha: i16) -> u8 {
    alpha.clamp(0, 255) as u8
}

#[inline]
pub fn mul255(value: u8, alpha: u8) -> u8 {
    ((u32::from(value) * u32::from(alpha) + 127) / 255) as u8
}

#[inline]
pub fn blend_normal_integer(dst: [u8; 4], src: [u8; 4], src_alpha: u8) -> [u8; 4] {
    if src_alpha == 0 {
        return dst;
    }
    if src_alpha == 255 {
        return src;
    }
    let a = u32::from(src_alpha);
    let inv = 255 - a;
    let channel = |s: u8, d: u8| ((u32::from(s) * a + u32::from(d) * inv + 127) / 255) as u8;
    [
        channel(src[0], dst[0]),
        channel(src[1], dst[1]),
        channel(src[2], dst[2]),
        channel(src_alpha, dst[3]),
    ]
}

#[inline]
pub fn blend_pixel(
    dst: [u8; 4],
    mut src: [u8; 4],
    _alpha: u8,
    coverage: u8,
    mode: BlendMode,
) -> [u8; 4] {
    let mode = mode.engine_effective();
    match mode {
        BlendMode::Normal => return blend_normal_integer(dst, src, coverage),
        BlendMode::Add => {}
        BlendMode::Multiply | BlendMode::Darken => {
            let base = 255 - coverage;
            for c in &mut src[..3] {
                *c = base + mul255(*c, coverage);
            }
        }
        _ => {
            for c in &mut src[..3] {
                *c = mul255(*c, coverage);
            }
        }
    }
    blend_pixel_shader(dst, src, coverage, mode)
}

#[inline]
pub fn blend_pixel_shader(
    dst: [u8; 4],
    mut src: [u8; 4],
    coverage: u8,
    mode: BlendMode,
) -> [u8; 4] {
    src[3] = coverage;
    let combine = |f: fn(u8, u8, u8) -> u8| std::array::from_fn(|i| f(dst[i], src[i], coverage));
    match mode.engine_effective() {
        BlendMode::Add => combine(|d, s, a| d.saturating_add(mul255(s, a))),
        BlendMode::Subtract => combine(|d, s, _| mul255(d, 255 - s)),
        BlendMode::Multiply => combine(|d, s, _| mul255(d, s)),
        BlendMode::Screen => combine(|d, s, _| d + mul255(255 - d, s)),
        BlendMode::Lighten => combine(|d, s, _| d.max(s)),
        BlendMode::Darken => combine(|d, s, _| d.min(s)),
        BlendMode::Exclusion => combine(|d, s, _| {
            let num = u32::from(255 - d) * u32::from(s) + u32::from(255 - s) * u32::from(d);
            ((num + 127) / 255) as u8
        }),
        _ => blend_normal_integer(dst, src, coverage),
    }
}

/// One colour channel of [`blend_pixel_shader`]: the masked compositor jobs weight each channel
/// with its own mask byte (opaque job `0x66`, softness 1..255), so the transition path blends per
/// channel instead of per pixel.
#[inline]
pub fn blend_channel_shader(dst: u8, src: u8, coverage: u8, mode: BlendMode) -> u8 {
    match mode.engine_effective() {
        BlendMode::Normal => {
            if coverage == 0 {
                return dst;
            }
            if coverage == 255 {
                return src;
            }
            let (a, inv) = (u32::from(coverage), u32::from(255 - coverage));
            ((u32::from(src) * a + u32::from(dst) * inv + 127) / 255) as u8
        }
        BlendMode::Add => dst.saturating_add(mul255(src, coverage)),
        BlendMode::Subtract => mul255(dst, 255 - src),
        BlendMode::Multiply => mul255(dst, src),
        BlendMode::Screen => dst + mul255(255 - dst, src),
        BlendMode::Lighten => dst.max(src),
        BlendMode::Darken => dst.min(src),
        BlendMode::Exclusion => {
            let num = u32::from(255 - dst) * u32::from(src) + u32::from(255 - src) * u32::from(dst);
            ((num + 127) / 255) as u8
        }
        _ => blend_channel_shader(dst, src, coverage, BlendMode::Normal),
    }
}

#[derive(PartialEq)]
pub(crate) struct TransitionInput {
    pub(crate) mask: FrozenSurface,
    pub(crate) t: i16,
    pub(crate) ta: i16,
    pub(crate) layer_a: i16,
}

#[derive(PartialEq)]
struct Input {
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

#[derive(PartialEq)]
pub(crate) struct Composite {
    size: SizeU32,
    clear: [u8; 4],
    inputs: smallvec::SmallVec<[Input; 4]>,
}

/// How one input's pixels are read during [`Composite::execute`].
enum Source<'a> {
    Rows(&'a Rc<Texture>),
    Uniform([u8; 4]),
    Canvas(&'a FrozenFill),
    Sampled,
}

impl Composite {
    pub(crate) fn new(size: SizeU32, clear: [u8; 4]) -> Self {
        Self {
            size,
            clear,
            inputs: Default::default(),
        }
    }

    /// `pixel_alpha` is the layer's `img+0x7e` flag as the compositor reads it: the loader's
    /// transparency flag (or `RECTPAINT`'s) for image layers, clear for child groups.
    pub(crate) fn push(
        &mut self,
        surface: FrozenSurface,
        extent: SizeU32,
        x: i64,
        y: i64,
        layer: &Layer,
        pixel_alpha: bool,
        filters: TextureFilter,
        transition: Option<TransitionInput>,
    ) -> Option<()> {
        let raw_alpha = layer.alpha;
        let mode = layer.blend.engine_effective();
        let ((sx, sy), covered) = match &surface {
            FrozenSurface::Fill(fill) if fill.covered == fill.canvas => ((0, 0), extent),
            FrozenSurface::Fill(fill) if fill.padding != [0; 4] && extent == fill.canvas => {
                ((0, 0), extent)
            }
            FrozenSurface::Fill(fill)
                if fill.padding == [0; 4] && (extent == fill.covered || extent == fill.canvas) =>
            {
                ((0, 0), fill.covered)
            }
            FrozenSurface::Asset(asset)
                if mode == BlendMode::Normal || extent == asset.canvas() =>
            {
                asset.region()
            }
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
        let right = x
            .saturating_add(extent.width.into())
            .min(self.size.width.into());
        let bottom = y
            .saturating_add(extent.height.into())
            .min(self.size.height.into());
        if left >= right || top >= bottom {
            return Some(());
        }
        let size = SizeU32 {
            width: (right - left) as u32,
            height: (bottom - top) as u32,
        };
        // A full-layer opaque fill at full alpha is an exact copy through every Normal kernel
        // (`A >= 256` returns the source on the scalar and the MMX path alike); a per-pixel
        // layer is not: its scalar kernels leave the destination alpha untouched.
        if transition.is_none()
            && size == self.size
            && mode == BlendMode::Normal
            && raw_alpha >= 256
            && !pixel_alpha
        {
            if let FrozenSurface::Fill(fill) = &surface {
                if fill.covered == fill.canvas && fill.rgba[3] == 255 {
                    self.inputs.clear();
                    self.clear = fill.rgba;
                    return Some(());
                }
            }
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

    pub(crate) fn finish(self, cache: &PendingCache) -> Option<FrozenSurface> {
        let base = FrozenSurface::Fill(FrozenFill::new(self.size, self.clear)?);
        if self.inputs.is_empty() {
            return Some(base);
        }
        let size = self.size;
        let depth = self
            .inputs
            .iter()
            .map(|input| {
                input.surface.pending_depth().max(
                    input
                        .transition
                        .as_ref()
                        .map_or(0, |t| t.mask.pending_depth()),
                )
            })
            .max()
            .unwrap_or(0);
        let storage = if depth >= MAX_PENDING_DEPTH {
            PixelStorage::Ready(Rc::new(self.execute()))
        } else {
            let hit = cache
                .0
                .borrow()
                .upgrade()
                .filter(|op| op.operation.borrow().as_deref() == Some(&self));
            PixelStorage::Composite(hit.unwrap_or_else(|| {
                let op = Rc::new(Deferred {
                    depth: depth + 1,
                    operation: RefCell::new(Some(Box::new(self))),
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

    fn execute(self) -> Texture {
        let mut dst = Texture {
            width: self.size.width,
            height: self.size.height,
            rgba: self
                .clear
                .repeat(self.size.width as usize * self.size.height as usize),
        };
        for Input {
            surface,
            src: (sx, sy),
            dst: (x, y),
            size,
            raw_alpha,
            pixel_alpha,
            mode,
            flip,
            filter,
            covered,
            origin,
            extent,
            transition,
        } in self.inputs
        {
            let count = size.width as usize * 4;
            let sample = |column: u32, row: u32| {
                if covered.width == 0
                    || covered.height == 0
                    || extent.width == 0
                    || extent.height == 0
                {
                    return [0; 4];
                }
                let mut px = i64::from(x + column) - origin.0;
                let mut py = i64::from(y + row) - origin.1;
                if flip.0 {
                    px = i64::from(extent.width) - 1 - px;
                }
                if flip.1 {
                    py = i64::from(extent.height) - 1 - py;
                }
                let pixel =
                    |x: u32, y: u32| surface.pixel(i64::from(x), i64::from(y)).unwrap_or([0; 4]);
                if filter == FilterMode::Point {
                    let x = ((2 * px + 1) * i64::from(covered.width)
                        / (2 * i64::from(extent.width))) as u32;
                    let y = ((2 * py + 1) * i64::from(covered.height)
                        / (2 * i64::from(extent.height))) as u32;
                    return pixel(x, y);
                }
                let axis = |d: i64, src: u32, dst: u32| {
                    let t = ((2 * d + 1) * i64::from(src) * 32768 / i64::from(dst) - 32768).max(0);
                    let index = (t >> 16) as u32;
                    if index >= src {
                        (src - 1, 0)
                    } else {
                        (index, (t & 0xffff) as u32)
                    }
                };
                let (x0, fx) = axis(px, covered.width, extent.width);
                let (y0, fy) = axis(py, covered.height, extent.height);
                let x1 = (x0 + 1).min(covered.width - 1);
                let y1 = (y0 + 1).min(covered.height - 1);
                let taps = [pixel(x0, y0), pixel(x1, y0), pixel(x0, y1), pixel(x1, y1)];
                let fx = u64::from(fx);
                let fy = u64::from(fy);
                let weights = [
                    (65536 - fx) * (65536 - fy),
                    fx * (65536 - fy),
                    (65536 - fx) * fy,
                    fx * fy,
                ];
                std::array::from_fn(|c| {
                    let sum = taps
                        .iter()
                        .zip(weights)
                        .map(|(px, w)| u64::from(px[c]) * w)
                        .sum::<u64>()
                        + (1 << 31);
                    (sum >> 32).min(255) as u8
                })
            };
            // How the input's pixels are read: contiguous rows of a whole asset, a constant
            // pixel, a canvas fill (its covered pixels at the origin, padding elsewhere) or
            // the sampler.
            let unscaled = transition.is_none() && flip == (false, false) && extent == covered;
            let source = match &surface {
                FrozenSurface::Asset(asset)
                    if unscaled && asset.origin == (0, 0) && asset.canvas == asset.covered =>
                {
                    Source::Rows(asset.pixels())
                }
                FrozenSurface::Fill(fill)
                    if unscaled
                        && !matches!(filter, FilterMode::Linear | FilterMode::Anisotropic)
                        && fill.padding == [0; 4] =>
                {
                    Source::Uniform(fill.rgba)
                }
                FrozenSurface::Fill(fill)
                    if unscaled
                        && !matches!(filter, FilterMode::Linear | FilterMode::Anisotropic) =>
                {
                    Source::Canvas(fill)
                }
                _ => Source::Sampled,
            };
            // An opaque Normal input at full alpha copies its pixels through every kernel.
            let copy = mode == BlendMode::Normal && !pixel_alpha && raw_alpha >= 256;
            let (source_rgba, source_padding, source_covered) = match &source {
                Source::Canvas(fill) => (fill.rgba, fill.padding, fill.covered),
                Source::Uniform(px) => (*px, [0; 4], covered),
                _ => (
                    [0; 4],
                    [0; 4],
                    SizeU32 {
                        width: 0,
                        height: 0,
                    },
                ),
            };
            let mut mm3 = [0; 4];
            for row in 0..size.height {
                let offset = ((y + row) as usize * dst.width as usize + x as usize) * 4;
                let line = &mut dst.rgba[offset..offset + count];
                if let Some(transition) = &transition {
                    for (column, px) in line.chunks_exact_mut(4).enumerate() {
                        let src = sample(column as u32, row);
                        let mx = i64::from(x + column as u32) - origin.0;
                        let my = i64::from(y + row) - origin.1;
                        let mask = transition.mask.pixel(mx, my).unwrap_or([0; 4]);
                        // Job `0x66` (`0x402f40`) reads every mask channel byte for an
                        // opaque layer; the alpha jobs (`0x68`, `0x4148f8`) and the
                        // threshold / uniform paths read byte 0 (blue) for all channels
                        // (`p0_transition_mask_vectors.json` `t128_ta64_a128` vs `_a256`).
                        let per_channel =
                            transition.layer_a >= 256 && transition.ta > 0 && transition.ta < 256;
                        // Neither masked job writes alpha (`render_compositor_vectors`
                        // `r2_mask_kernel_notes` `opaque_dst_alpha_200`): dst alpha is kept.
                        let mut result = [px[0], px[1], px[2], px[3]];
                        for c in 0..3 {
                            // Port pixels are (R, G, B, A): channel c reads its own mask
                            // byte, and the blue-only read is byte 2 (the engine's byte 0).
                            let mask_byte = if per_channel { c } else { 2 };
                            let eff = crate::layer::mask_transition_alpha(
                                mask[mask_byte],
                                transition.t,
                                transition.ta,
                                transition.layer_a,
                            );
                            let coverage = mul255(src[3], eff);
                            result[c] = blend_channel_shader(px[c], src[c], coverage, mode);
                        }
                        px.copy_from_slice(&result);
                    }
                    continue;
                }
                // One 0.474 kernel call per row (RE-EUPHORIA.md §8.2.3): the row's byte offset
                // in the 8-byte aligned buffer picks the scalar head, and the game build's
                // per-pixel Normal kernel at `A >= 256` threads `mm3` across the job's rows.
                let canvas_pixel = |column: usize| {
                    if row < source_covered.height && (column as u32) < source_covered.width {
                        source_rgba
                    } else {
                        source_padding
                    }
                };
                let mut kernel =
                    RowKernel::new(mode, raw_alpha, pixel_alpha, offset, size.width as usize)
                        .with_mm3(mm3);
                if copy {
                    match &source {
                        Source::Rows(pixels) => {
                            let start = row_slice_start(pixels, sx, sy, x, y, row, origin);
                            line.copy_from_slice(&pixels.rgba[start..start + count]);
                        }
                        Source::Uniform(px) => {
                            for d in line.chunks_exact_mut(4) {
                                d.copy_from_slice(px);
                            }
                        }
                        Source::Canvas(_) => {
                            for (column, d) in line.chunks_exact_mut(4).enumerate() {
                                d.copy_from_slice(&canvas_pixel(column));
                            }
                        }
                        Source::Sampled => {
                            for (column, d) in line.chunks_exact_mut(4).enumerate() {
                                d.copy_from_slice(&sample(column as u32, row));
                            }
                        }
                    }
                    continue;
                }
                match &source {
                    Source::Rows(pixels) => {
                        let start = row_slice_start(pixels, sx, sy, x, y, row, origin);
                        let src = &pixels.rgba[start..start + count];
                        kernel.blend_row(line, src);
                    }
                    Source::Uniform(px) => {
                        for d in line.chunks_exact_mut(4) {
                            let out = kernel.blend((*d).try_into().unwrap(), *px);
                            d.copy_from_slice(&out);
                        }
                    }
                    Source::Canvas(_) => {
                        for (column, d) in line.chunks_exact_mut(4).enumerate() {
                            let out = kernel.blend((*d).try_into().unwrap(), canvas_pixel(column));
                            d.copy_from_slice(&out);
                        }
                    }
                    Source::Sampled => {
                        for (column, px) in line.chunks_exact_mut(4).enumerate() {
                            let src = sample(column as u32, row);
                            let out = kernel.blend((*px).try_into().unwrap(), src);
                            px.copy_from_slice(&out);
                        }
                    }
                }
                mm3 = kernel.mm3();
            }
        }
        dst
    }
}

/// Byte offset of the row `row` of an input read from a whole asset.
#[allow(clippy::too_many_arguments)]
fn row_slice_start(
    pixels: &Texture,
    sx: u32,
    sy: u32,
    x: u32,
    y: u32,
    row: u32,
    origin: (i64, i64),
) -> usize {
    let source_x = sx + (i64::from(x) - origin.0) as u32;
    let source_y = sy + (i64::from(y + row) - origin.1) as u32;
    (source_y as usize * pixels.width as usize + source_x as usize) * 4
}
