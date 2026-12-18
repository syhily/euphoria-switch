mod composite_group;
pub use composite_group::Composite;

use std::cell::{OnceCell, RefCell};
use std::rc::{Rc, Weak};

use super::kernels::RowKernel;
use super::{FrozenAsset, FrozenFill, FrozenSurface, PixelStorage, SizeU32, Texture};
use crate::{BlendMode, FilterMode, Layer, TextureFilter};

const MAX_PENDING_DEPTH: u8 = 16;

#[derive(Default)]
pub struct PendingCache(RefCell<Weak<Deferred>>);

pub struct Deferred {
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
