mod asset;
pub mod cgact_filter;
pub mod command;
pub mod composite;
pub mod engine_row;
mod frozen;
pub mod glyph;
pub mod kernels;
pub mod merge;
pub mod noise;
pub mod pixels;
pub mod rotation;
pub mod scale;
pub mod session;
pub mod store;
pub mod transition;
pub mod version;

use std::rc::Rc;
use std::rc::Weak;

pub use asset::FrozenAsset;
pub use asset::ResidentAssets;
pub use command::SurfaceCommand;
pub use command::SurfaceCommandKind;
pub use command::SurfaceOpClass;
pub use frozen::FrozenSurface;
pub use pixels::HandleLedger;
pub use pixels::HoldKind;
pub use pixels::Holder;
pub use pixels::HolderKey;
pub use pixels::KindCount;
pub use pixels::PixelHolder;
pub use pixels::PixelRegistry;
pub use pixels::Pixels;
pub use pixels::Site;
pub use pixels::SiteCount;
pub use pixels::SiteCounts;
pub use pixels::Tracked;
pub use pixels::WeakPixels;
#[cfg(debug_assertions)]
pub use pixels::assert_transient_released;
pub use pixels::held_in;
pub use pixels::pixel_bytes_in;
pub use pixels::pixel_holders_of;
pub use pixels::pixel_registry;
pub use pixels::pixel_textures_held_as;
pub use pixels::pixel_textures_in;
pub use pixels::site;
pub use pixels::site_label;
pub use pixels::summarize;
pub use session::SurfaceSession;
pub use session::SurfaceSink;
pub use store::CopySource;
pub use store::FreezeRefusal;
pub use store::SurfaceAuthority;
pub use store::SurfaceEntry;
pub use store::SurfaceStats;
pub use store::SurfaceStore;
pub use version::SurfaceKey;
pub use version::SurfaceSource;
pub use version::SurfaceVersion;
pub use version::SurfaceVersionId;
use yu_diag::Diag;

use crate::SizeU32;

pub trait RgbaView {
    fn rgba_width(&self) -> u32;
    fn rgba_height(&self) -> u32;
    fn rgba_bytes(&self) -> &[u8];
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl<T: RgbaView + ToOwned> RgbaView for std::borrow::Cow<'_, T> {
    #[inline]
    fn rgba_width(&self) -> u32 {
        (**self).rgba_width()
    }

    #[inline]
    fn rgba_height(&self) -> u32 {
        (**self).rgba_height()
    }

    #[inline]
    fn rgba_bytes(&self) -> &[u8] {
        (**self).rgba_bytes()
    }
}

impl<T: RgbaView + ?Sized> RgbaView for Rc<T> {
    #[inline]
    fn rgba_width(&self) -> u32 {
        (**self).rgba_width()
    }

    #[inline]
    fn rgba_height(&self) -> u32 {
        (**self).rgba_height()
    }

    #[inline]
    fn rgba_bytes(&self) -> &[u8] {
        (**self).rgba_bytes()
    }
}

impl<T: RgbaView + ?Sized> RgbaView for std::sync::Arc<T> {
    #[inline]
    fn rgba_width(&self) -> u32 {
        (**self).rgba_width()
    }

    #[inline]
    fn rgba_height(&self) -> u32 {
        (**self).rgba_height()
    }

    #[inline]
    fn rgba_bytes(&self) -> &[u8] {
        (**self).rgba_bytes()
    }
}

impl RgbaView for Texture {
    #[inline]
    fn rgba_width(&self) -> u32 {
        self.width
    }

    #[inline]
    fn rgba_height(&self) -> u32 {
        self.height
    }

    #[inline]
    fn rgba_bytes(&self) -> &[u8] {
        &self.rgba
    }
}

impl Texture {
    pub fn solid_black_1x1() -> Self {
        Self {
            width: 1,
            height: 1,
            rgba: vec![0, 0, 0, 255],
        }
    }

    pub fn transparent(size: SizeU32) -> Self {
        Self {
            width: size.width,
            height: size.height,
            rgba: vec![0; size.width as usize * size.height as usize * 4],
        }
    }

    pub fn pixel(&self, x: u32, y: u32) -> Option<[u8; 4]> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let i = ((y as usize) * (self.width as usize) + x as usize) * 4;
        self.rgba.get(i..i + 4)?.try_into().ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelTransform {
    Horizontal,
    Vertical,
    Reverse,
}

impl PixelTransform {
    pub(crate) fn from_action(action: &crate::ImageAction) -> Option<Self> {
        match action {
            crate::ImageAction::Horizontal => Some(Self::Horizontal),
            crate::ImageAction::Vertical => Some(Self::Vertical),
            crate::ImageAction::Reverse => Some(Self::Reverse),
            _ => None,
        }
    }

    pub fn apply(self, texture: &mut Texture) {
        let stride = texture.width as usize * 4;
        if stride == 0 {
            return;
        }
        match self {
            Self::Horizontal => {
                for row in texture.rgba.chunks_exact_mut(stride) {
                    let (left, right) = row.split_at_mut(texture.width as usize / 2 * 4);
                    for (a, b) in left.as_chunks_mut::<4>().0.iter_mut().zip(right.rchunks_exact_mut(4)) {
                        a.swap_with_slice(b);
                    }
                }
            }
            Self::Vertical => {
                let (top, bottom) = texture.rgba.split_at_mut(texture.height as usize / 2 * stride);
                for (a, b) in top.chunks_exact_mut(stride).zip(bottom.rchunks_exact_mut(stride)) {
                    a.swap_with_slice(b);
                }
            }
            Self::Reverse => {
                for px in texture.rgba.as_chunks_mut::<4>().0 {
                    for channel in &mut px[..3] {
                        *channel = !*channel;
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paint {
    Color([u8; 4]),
    Alpha(u8),
}

pub(crate) type PaintPatch = (Paint, Option<(i64, i64, i64, i64)>);

impl Paint {
    pub fn new(action: &crate::ImageAction, set: i64) -> Option<Self> {
        let [b, g, r, a] = (set as u32).to_le_bytes();
        match action {
            crate::ImageAction::RectPaint => Some(Self::Color([r, g, b, 255])),
            crate::ImageAction::RectPaint2 => Some(Self::Alpha(b)),
            crate::ImageAction::RectPaint3 => Some(Self::Color([r, g, b, a])),
            _ => None,
        }
    }

    pub fn color(self, current: [u8; 4]) -> [u8; 4] {
        match self {
            Self::Color(px) => px,
            Self::Alpha(a) => [current[0], current[1], current[2], a],
        }
    }

    pub fn apply(self, texture: &mut Texture, region: Option<(i64, i64, i64, i64)>) {
        let (x, y, x2, y2) = region.unwrap_or((0, 0, i64::MAX, i64::MAX));
        let (x, w) = paint_axis(x, x2, texture.width);
        let (y, h) = paint_axis(y, y2, texture.height);
        if w == 0 || h == 0 {
            return;
        }
        let stride = texture.width as usize * 4;
        for row in texture.rgba.chunks_exact_mut(stride).skip(y as usize).take(h as usize) {
            let span = &mut row[x as usize * 4..(x + w) as usize * 4];
            match self {
                Self::Color(px) => span
                    .as_chunks_mut::<4>()
                    .0
                    .iter_mut()
                    .for_each(|dst| dst.copy_from_slice(&px)),
                Self::Alpha(a) => span.as_chunks_mut::<4>().0.iter_mut().for_each(|dst| dst[3] = a),
            }
        }
    }
}

pub enum PixelStorage {
    Ready(Pixels),
    Composite(Rc<composite::Deferred>),
}

#[derive(Clone)]
pub struct WeakStorageHandle {
    inner: WeakStorageInner,
    identity: usize,
}

#[derive(Clone)]
enum WeakStorageInner {
    Ready(WeakPixels),
    Composite(Weak<composite::Deferred>),
}

impl WeakStorageHandle {
    pub fn matches(&self, asset: &FrozenAsset) -> bool {
        asset.storage.storage_identity() == self.identity && self.is_alive_for(&asset.storage)
    }

    pub fn is_alive(&self) -> bool {
        match &self.inner {
            WeakStorageInner::Ready(w) => w.strong_count() > 0,
            WeakStorageInner::Composite(w) => w.strong_count() > 0,
        }
    }

    fn is_alive_for(&self, storage: &PixelStorage) -> bool {
        match (&self.inner, storage) {
            (WeakStorageInner::Ready(w), PixelStorage::Ready(r)) => w.is_same(r),
            (WeakStorageInner::Composite(w), PixelStorage::Composite(op)) => {
                w.upgrade().is_some_and(|p| Rc::ptr_eq(&p, op))
            }
            _ => false,
        }
    }
}

impl PixelStorage {
    pub(crate) fn shared(&self, kind: pixels::HoldKind) -> Self {
        match self {
            Self::Ready(pixels) => Self::Ready(pixels.share_as(kind)),
            Self::Composite(op) => Self::Composite(Rc::clone(op)),
        }
    }
}

impl Clone for PixelStorage {
    #[track_caller]
    fn clone(&self) -> Self {
        match self {
            Self::Ready(pixels) => Self::Ready(pixels.share()),
            Self::Composite(op) => Self::Composite(Rc::clone(op)),
        }
    }
}

impl PixelStorage {
    pub(crate) fn weak_handle(&self) -> WeakStorageHandle {
        let inner = match self {
            Self::Ready(r) => WeakStorageInner::Ready(r.weak()),
            Self::Composite(op) => WeakStorageInner::Composite(Rc::downgrade(op)),
        };
        WeakStorageHandle {
            inner,
            identity: self.storage_identity(),
        }
    }

    pub(crate) fn storage_identity(&self) -> usize {
        match self {
            Self::Ready(r) => r.as_ptr() as usize,
            Self::Composite(op) => Rc::as_ptr(op) as usize,
        }
    }

    pub(super) fn is_pinned(&self) -> bool {
        match self {
            Self::Ready(r) => !r.is_evictable(),
            Self::Composite(op) => Rc::strong_count(op) > 1,
        }
    }

    fn same_version(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Ready(a), Self::Ready(b)) => a.ptr_eq(b),
            (Self::Composite(a), Self::Composite(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }

    pub(crate) fn with_paints(&self, paints: &[PaintPatch]) -> Option<PixelStorage> {
        match self {
            Self::Composite(op) if !op.is_materialized() => Some(Self::Composite(op.with_paints(paints))),
            _ => None,
        }
    }

    pub(crate) fn visit_cpu_leaves(&self, visit: &mut impl FnMut(usize, usize)) {
        match self {
            Self::Ready(pixels) => visit(pixels.as_ptr() as usize, pixels.bytes()),
            Self::Composite(op) => op.visit_cpu_leaves(visit),
        }
    }

    pub(crate) fn gpu_resident_bytes(&self) -> usize {
        match self {
            Self::Ready(_) => 0,
            Self::Composite(op) => op.gpu_resident_bytes(),
        }
    }

    pub(crate) fn visit_gpu_leaves(&self, visit: &mut impl FnMut(usize, usize)) {
        if let Self::Composite(op) = self {
            op.visit_gpu_leaves(visit);
        }
    }

    pub(crate) fn release_gpu(&self) {
        if let Self::Composite(op) = self {
            op.release_gpu();
        }
    }

    #[track_caller]
    pub(crate) fn read_region(&self, region: composite::PixelRegion) -> Option<Result<Pixels, Diag>> {
        match self {
            Self::Composite(op) => op.read_region(region),
            Self::Ready(_) => None,
        }
    }

    fn make_mut(&mut self) -> &mut Texture {
        if matches!(self, Self::Composite(_)) {
            let Self::Composite(op) = std::mem::replace(
                self,
                Self::Ready(Pixels::new_as(
                    Texture {
                        width: 0,
                        height: 0,
                        rgba: Vec::new(),
                    },
                    HoldKind::LiveSurface,
                )),
            ) else {
                unreachable!()
            };
            let pixels = Pixels::new_as(op.pixels().get().clone(), HoldKind::LiveSurface);
            *self = Self::Ready(pixels);
        }
        let Self::Ready(pixels) = self else { unreachable!() };
        pixels.make_mut()
    }
}

fn paint_axis(start: i64, end: i64, limit: u32) -> (u32, u32) {
    if limit == 0 {
        return (0, 0);
    }
    let last = i64::from(limit - 1);
    let left = start.clamp(0, last);
    let right = end.clamp(0, last) + 1;
    (left as u32, (right - left).max(0) as u32)
}

pub(crate) fn clip_axis(start: i64, end: i64, limit: u32) -> (u32, u32) {
    let left = start.clamp(0, i64::from(limit));
    let right = end.saturating_add(1).clamp(0, i64::from(limit));
    (left as u32, (right - left).max(0) as u32)
}
