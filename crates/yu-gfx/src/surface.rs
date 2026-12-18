mod frozen_surface;
pub use frozen_surface::FrozenSurface;

pub mod composite;
pub mod glyph;
pub mod kernels;
pub mod merge;
pub mod rotation;
pub mod scale;

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use rustc_hash::{FxHashMap, FxHashSet};

use crate::{FrozenFill, SizeU32};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Texture {
    pub fn solid_black_1x1() -> Self {
        Self {
            width: 1,
            height: 1,
            rgba: vec![0, 0, 0, 255],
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

#[derive(Clone, Copy)]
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
                    for (a, b) in left.chunks_exact_mut(4).zip(right.rchunks_exact_mut(4)) {
                        a.swap_with_slice(b);
                    }
                }
            }
            Self::Vertical => {
                let (top, bottom) = texture
                    .rgba
                    .split_at_mut(texture.height as usize / 2 * stride);
                for (a, b) in top
                    .chunks_exact_mut(stride)
                    .zip(bottom.rchunks_exact_mut(stride))
                {
                    a.swap_with_slice(b);
                }
            }
            Self::Reverse => {
                for px in texture.rgba.chunks_exact_mut(4) {
                    for channel in &mut px[..3] {
                        *channel = !*channel;
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
pub enum Paint {
    Color([u8; 4]),
    Alpha(u8),
}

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
        for row in texture
            .rgba
            .chunks_exact_mut(stride)
            .skip(y as usize)
            .take(h as usize)
        {
            let span = &mut row[x as usize * 4..(x + w) as usize * 4];
            match self {
                Self::Color(px) => span
                    .chunks_exact_mut(4)
                    .for_each(|dst| dst.copy_from_slice(&px)),
                Self::Alpha(a) => span.chunks_exact_mut(4).for_each(|dst| dst[3] = a),
            }
        }
    }
}

#[derive(Clone)]
pub enum PixelStorage {
    Ready(Rc<Texture>),
    Composite(Rc<composite::Deferred>),
}

impl PixelStorage {
    fn same_version(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Ready(a), Self::Ready(b)) => Rc::ptr_eq(a, b),
            (Self::Composite(a), Self::Composite(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }

    fn make_mut(&mut self) -> &mut Texture {
        if let Self::Composite(op) = self {
            *self = Self::Ready(op.pixels().clone());
        }
        let Self::Ready(pixels) = self else {
            unreachable!()
        };
        Rc::make_mut(pixels)
    }
}

#[derive(Clone)]
pub struct FrozenAsset {
    pub key: Rc<[u8]>,
    source_file: Option<Rc<[u8]>>,
    storage: PixelStorage,
    canvas: SizeU32,
    origin: (u32, u32),
    covered: SizeU32,
    display: SizeU32,
}

impl FrozenAsset {
    pub fn region(&self) -> ((u32, u32), SizeU32) {
        (self.origin, self.covered)
    }

    pub fn canvas(&self) -> SizeU32 {
        self.canvas
    }

    pub fn is_full(&self) -> bool {
        self.origin == (0, 0)
            && self.covered == self.canvas
            && match &self.storage {
                PixelStorage::Ready(pixels) => {
                    (pixels.width, pixels.height) == (self.canvas.width, self.canvas.height)
                }
                PixelStorage::Composite(op) => op.size() == self.canvas,
            }
    }

    pub fn pixels(&self) -> &Rc<Texture> {
        match &self.storage {
            PixelStorage::Ready(pixels) => pixels,
            PixelStorage::Composite(op) => op.pixels(),
        }
    }
}

impl std::fmt::Debug for FrozenAsset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrozenAsset")
            .field("canvas", &self.canvas)
            .field("covered", &self.covered)
            .finish_non_exhaustive()
    }
}

impl PartialEq for FrozenAsset {
    fn eq(&self, other: &Self) -> bool {
        self.storage.same_version(&other.storage)
            && self.key == other.key
            && self.source_file == other.source_file
            && self.origin == other.origin
            && self.canvas == other.canvas
            && self.covered == other.covered
            && self.display == other.display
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

#[derive(Clone, Default)]
pub struct ResidentAssets {
    pixels: Rc<RefCell<FxHashMap<Rc<[u8]>, Weak<Texture>>>>,
    alpha_channels: Rc<RefCell<FxHashSet<Rc<[u8]>>>>,
    missing: Rc<RefCell<FxHashSet<Rc<[u8]>>>>,
}

impl ResidentAssets {
    pub fn publish(&self, key: Rc<[u8]>, pixels: &Rc<Texture>) {
        self.missing.borrow_mut().remove(&key);
        self.pixels.borrow_mut().insert(key, Rc::downgrade(pixels));
    }

    pub fn set_alpha_channel(&self, key: Rc<[u8]>, present: bool) {
        if present {
            self.missing.borrow_mut().remove(&key);
            self.alpha_channels.borrow_mut().insert(key);
        } else {
            self.alpha_channels.borrow_mut().remove(&key);
        }
    }

    pub fn has_alpha_channel(&self, key: &[u8]) -> bool {
        self.alpha_channels.borrow().contains(key)
    }

    pub fn forget(&self, key: &[u8]) {
        self.pixels.borrow_mut().remove(key);
        self.alpha_channels.borrow_mut().remove(key);
    }

    pub fn mark_missing(&self, key: &[u8]) {
        self.missing.borrow_mut().insert(Rc::from(key));
    }

    pub(crate) fn is_missing(&self, key: &[u8]) -> bool {
        self.missing.borrow().contains(key)
    }

    pub fn shared(&self, key: &[u8]) -> Option<Rc<Texture>> {
        self.pixels.borrow().get(key)?.upgrade()
    }

    pub(crate) fn freeze(&self, key: &[u8]) -> Option<FrozenAsset> {
        let entries = self.pixels.borrow();
        let (key, weak) = entries.get_key_value(key)?;
        FrozenAsset::from_pixels(Rc::clone(key), weak.upgrade()?)
    }
}

impl FrozenAsset {
    pub fn from_pixels(key: Rc<[u8]>, pixels: Rc<Texture>) -> Option<Self> {
        let len = u64::from(pixels.width) * u64::from(pixels.height);
        if len == 0 || len.checked_mul(4)? != pixels.rgba.len() as u64 {
            return None;
        }
        let size = SizeU32 {
            width: pixels.width,
            height: pixels.height,
        };
        Some(FrozenAsset {
            source_file: Some(Rc::clone(&key)),
            key,
            canvas: size,
            origin: (0, 0),
            covered: size,
            display: size,
            storage: PixelStorage::Ready(pixels),
        })
    }
}
