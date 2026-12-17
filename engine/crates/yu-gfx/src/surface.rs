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
enum PixelStorage {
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

#[derive(Clone, Debug, PartialEq)]
pub enum FrozenSurface {
    Fill(FrozenFill),
    Asset(FrozenAsset),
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

impl FrozenSurface {
    pub fn pending_depth(&self) -> u8 {
        match self {
            Self::Asset(FrozenAsset {
                storage: PixelStorage::Composite(op),
                ..
            }) => op.depth(),
            _ => 0,
        }
    }

    pub(crate) fn source_file(&self) -> Option<&Rc<[u8]>> {
        match self {
            Self::Asset(asset) => asset.source_file.as_ref(),
            Self::Fill(fill) => fill.source_file.as_ref(),
        }
    }

    pub(crate) fn set_source_file(&mut self, file: Option<Rc<[u8]>>) {
        match self {
            Self::Asset(asset) => asset.source_file = file,
            Self::Fill(fill) => fill.source_file = file,
        }
    }

    pub fn canvas(&self) -> SizeU32 {
        match self {
            Self::Fill(fill) => fill.canvas,
            Self::Asset(asset) => asset.canvas,
        }
    }

    pub fn to_texture(&self) -> Texture {
        let SizeU32 { width, height } = self.canvas();
        let stride = width as usize * 4;
        let mut rgba = vec![0; stride * height as usize];
        match self {
            Self::Asset(asset) => {
                let (x, y) = asset.origin;
                let len = asset.covered.width as usize * 4;
                for row in 0..asset.covered.height as usize {
                    let start =
                        ((y as usize + row) * asset.pixels().width as usize + x as usize) * 4;
                    rgba[row * stride..row * stride + len]
                        .copy_from_slice(&asset.pixels().rgba[start..start + len]);
                }
            }
            Self::Fill(fill) => {
                if fill.padding != [0; 4] {
                    for pixel in rgba.chunks_exact_mut(4) {
                        pixel.copy_from_slice(&fill.padding);
                    }
                }
                let row = fill.rgba.repeat(fill.covered.width as usize);
                for dst in rgba
                    .chunks_exact_mut(stride)
                    .take(fill.covered.height as usize)
                {
                    dst[..row.len()].copy_from_slice(&row);
                }
            }
        }
        Texture {
            width,
            height,
            rgba,
        }
    }

    pub(crate) fn repaint(self, paint: Paint, region: Option<(i64, i64, i64, i64)>) -> Self {
        let canvas = self.canvas();
        let display = self.size();
        let (x, y, x2, y2) = region.unwrap_or((0, 0, i64::MAX, i64::MAX));
        let (_, w) = clip_axis(x, x2, canvas.width);
        let (_, h) = clip_axis(y, y2, canvas.height);
        if w == 0 || h == 0 {
            return self;
        }
        if (w, h) == (canvas.width, canvas.height) {
            let source_file = self.source_file().cloned();
            let color = match (&self, paint) {
                (_, Paint::Color(rgba)) => Some(rgba),
                (Self::Fill(fill), Paint::Alpha(_)) if fill.covered == canvas => {
                    Some(paint.color(fill.rgba))
                }
                _ => None,
            };
            if let Some(rgba) = color {
                return Self::Fill(FrozenFill {
                    canvas,
                    covered: canvas,
                    display,
                    source_file,
                    rgba,
                    padding: [0; 4],
                });
            }
        }
        self.edit_pixels(|texture| paint.apply(texture, region))
    }

    pub(crate) fn scaled(
        mut self,
        size: SizeU32,
        linear: bool,
        region: Option<[i32; 4]>,
        profile: scale::ScaleProfile,
    ) -> Self {
        let src = self.canvas();
        if let Self::Fill(fill) = &mut self {
            if !linear && fill.covered == src && region.is_none() {
                fill.canvas = size;
                fill.covered = size;
                fill.display = size;
                return self;
            }
        }
        let full = [0, 0, i64::from(src.width) - 1, i64::from(src.height) - 1];
        let rect = region.map(|r| r.map(i64::from)).unwrap_or(full);
        if src == size && rect == full {
            match &mut self {
                Self::Fill(fill) => fill.display = size,
                Self::Asset(asset) => asset.display = size,
            }
            return self;
        }
        let source = self.to_texture();
        let rgba = if linear {
            scale::bilinear(&source, size, rect, profile)
        } else {
            scale::nearest(&source, size, rect)
        };
        self.scaled_asset(rgba, size)
    }

    pub(crate) fn scaled_hundredths(
        self,
        size: SizeU32,
        region: [i64; 4],
        profile: scale::ScaleProfile,
    ) -> Self {
        let src = self.canvas();
        let full = [
            0,
            0,
            i64::from(src.width) * 100 - 100,
            i64::from(src.height) * 100 - 100,
        ];
        if src == size && region == full {
            return match self {
                Self::Fill(mut fill) => {
                    fill.display = size;
                    Self::Fill(fill)
                }
                Self::Asset(mut asset) => {
                    asset.display = size;
                    Self::Asset(asset)
                }
            };
        }
        let source = self.to_texture();
        let rgba = scale::bilinear_hundredths(&source, size, region, profile);
        self.scaled_asset(rgba, size)
    }

    fn scaled_asset(self, rgba: Vec<u8>, size: SizeU32) -> Self {
        let (key, source_file) = match self {
            Self::Asset(asset) => (asset.key, asset.source_file),
            Self::Fill(fill) => (Rc::default(), fill.source_file),
        };
        Self::Asset(FrozenAsset {
            key,
            source_file,
            storage: PixelStorage::Ready(Rc::new(Texture {
                width: size.width,
                height: size.height,
                rgba,
            })),
            canvas: size,
            origin: (0, 0),
            covered: size,
            display: size,
        })
    }

    pub(crate) fn size4(
        self,
        size: SizeU32,
        region: Option<[i32; 4]>,
        profile: scale::ScaleProfile,
    ) -> Option<Self> {
        let full = [
            0,
            0,
            i64::from(self.canvas().width) - 1,
            i64::from(self.canvas().height) - 1,
        ];
        let rect = region.map(|r| r.map(i64::from)).unwrap_or(full);
        let source = self.to_texture();
        let rgba = if rect == full && source.width == size.width && source.height == size.height {
            source.rgba.clone()
        } else {
            scale::size4(&source, size, rect, profile)?
        };
        Some(self.scaled_asset(rgba, size))
    }

    /// `SIZE4=1` (§7.8b1): `None` when the output does not fit the region, so the target keeps
    /// its pixels as the engine leaves an unwritten destination.
    pub(crate) fn size4_supersample(
        &self,
        size: SizeU32,
        region: Option<[i32; 4]>,
    ) -> Option<Self> {
        let full = [
            0,
            0,
            i64::from(self.canvas().width) - 1,
            i64::from(self.canvas().height) - 1,
        ];
        let rect = region.map(|r| r.map(i64::from)).unwrap_or(full);
        let rgba = scale::size4_supersample(&self.to_texture(), size, rect)?;
        Some(self.clone().scaled_asset(rgba, size))
    }

    pub(crate) fn rotated(self, source: &Self, degrees: i64, reuse: bool) -> Self {
        if degrees % 360 < 0 && !reuse {
            return self.edit_pixels(|target| target.rgba.fill(0xcc));
        }
        self.edit_pixels(|target| {
            let source = source.to_texture();
            rotation::apply(&source, target, degrees);
        })
    }

    /// `CGACT RESIZE` (RE-EUPHORIA.md §7.7b): the deltas are left, right, top and bottom
    /// border amounts. The new canvas `(w + x + x2) × (h + y + y2)` is filled transparent grey,
    /// the retained source rectangle lands at `(max(x, 0), max(y, 0))` from source
    /// `(max(-x, 0), max(-y, 0))`, cropped by `x2`/`y2` on the right/bottom. `None` when a
    /// resulting dimension is below 1 or above `0x2000`.
    pub(crate) fn resized(&self, x: i64, y: i64, x2: i64, y2: i64) -> Option<Self> {
        let (w, h) = (
            i64::from(self.canvas().width),
            i64::from(self.canvas().height),
        );
        let (new_w, new_h) = (w + x + x2, h + y + y2);
        if new_w < 1 || new_h < 1 || new_w > 0x2000 || new_h > 0x2000 {
            return None;
        }
        let source = self.to_texture();
        let mut out = Texture {
            width: new_w as u32,
            height: new_h as u32,
            rgba: vec![128, 128, 128, 0].repeat(new_w as usize * new_h as usize),
        };
        let (sx0, sy0) = ((-x).max(0), (-y).max(0));
        let (dx0, dy0) = (x.max(0), y.max(0));
        let copy_w = (w - sx0).min(new_w - dx0);
        let copy_h = (h - sy0).min(new_h - dy0);
        for row in 0..copy_h.max(0) {
            let si = ((sy0 + row) as usize * w as usize + sx0 as usize) * 4;
            let di = ((dy0 + row) as usize * new_w as usize + dx0 as usize) * 4;
            let count = copy_w.max(0) as usize * 4;
            out.rgba[di..di + count].copy_from_slice(&source.rgba[si..si + count]);
        }
        Some(Self::Asset(FrozenAsset {
            key: Rc::default(),
            source_file: self.source_file().cloned(),
            storage: PixelStorage::Ready(Rc::new(out)),
            canvas: SizeU32 {
                width: new_w as u32,
                height: new_h as u32,
            },
            origin: (0, 0),
            covered: SizeU32 {
                width: new_w as u32,
                height: new_h as u32,
            },
            display: SizeU32 {
                width: new_w as u32,
                height: new_h as u32,
            },
        }))
    }

    pub(crate) fn masked(self, mask: &Self) -> Self {
        debug_assert_eq!(self.canvas(), mask.canvas());
        if let Self::Fill(fill) = mask {
            if fill.covered == fill.canvas {
                return self.repaint(Paint::Alpha(fill.rgba[2]), None);
            }
        }
        self.edit_pixels(|target| {
            let stride = target.width as usize * 4;
            for (y, row) in target.rgba.chunks_exact_mut(stride).enumerate() {
                let mut alphas = row.iter_mut().skip(3).step_by(4);
                match mask {
                    Self::Asset(asset)
                        if asset.covered.width > 0 && y < asset.covered.height as usize =>
                    {
                        let start = ((y + asset.origin.1 as usize) * asset.pixels().width as usize
                            + asset.origin.0 as usize)
                            * 4;
                        let end = start + asset.covered.width as usize * 4;
                        for (blue, alpha) in asset.pixels().rgba[start..end]
                            .iter()
                            .skip(2)
                            .step_by(4)
                            .zip(&mut alphas)
                        {
                            *alpha = *blue;
                        }
                    }
                    Self::Fill(fill) if y < fill.covered.height as usize => {
                        for alpha in alphas.by_ref().take(fill.covered.width as usize) {
                            *alpha = fill.rgba[2];
                        }
                    }
                    _ => {}
                }
                for alpha in alphas {
                    *alpha = match mask {
                        Self::Fill(fill) => fill.padding[2],
                        Self::Asset(_) => 0,
                    };
                }
            }
        })
    }

    pub(crate) fn transform(self, transform: PixelTransform) -> Self {
        match self {
            Self::Fill(mut fill) if fill.covered == fill.canvas => {
                if matches!(transform, PixelTransform::Reverse) {
                    for channel in &mut fill.rgba[..3] {
                        *channel = !*channel;
                    }
                }
                Self::Fill(fill)
            }
            other => other.edit_pixels(|texture| transform.apply(texture)),
        }
    }

    pub(crate) fn edit_pixels(self, edit: impl FnOnce(&mut Texture)) -> Self {
        let canvas = self.canvas();
        let display = self.size();
        let mut asset = match self {
            Self::Asset(asset) if asset.is_full() => asset,
            other => FrozenAsset {
                source_file: other.source_file().cloned(),
                key: match &other {
                    Self::Asset(asset) => Rc::clone(&asset.key),
                    Self::Fill(_) => Rc::default(),
                },
                canvas,
                storage: PixelStorage::Ready(Rc::new(other.to_texture())),
                origin: (0, 0),
                covered: canvas,
                display,
            },
        };
        edit(asset.storage.make_mut());
        Self::Asset(asset)
    }

    pub(crate) fn copy_region(self, region: crate::CopyRegion, display: SizeU32) -> Self {
        match self {
            Self::Fill(fill) => Self::Fill(fill.crop(region, display)),
            Self::Asset(mut asset) => {
                let (x, y, x2, y2) = region.resolve(asset.canvas.width, asset.canvas.height);
                let (dx, width) = clip_axis(x, x2, asset.covered.width);
                let (dy, height) = clip_axis(y, y2, asset.covered.height);
                asset.origin.0 += dx;
                asset.origin.1 += dy;
                asset.canvas = display;
                asset.covered = SizeU32 { width, height };
                asset.display = display;
                Self::Asset(asset)
            }
        }
    }

    pub fn pixel(&self, x: i64, y: i64) -> Option<[u8; 4]> {
        let (x, y) = (u32::try_from(x).ok()?, u32::try_from(y).ok()?);
        match self {
            Self::Asset(asset) if x < asset.covered.width && y < asset.covered.height => {
                asset.pixels().pixel(asset.origin.0 + x, asset.origin.1 + y)
            }
            Self::Asset(asset) if x < asset.canvas.width && y < asset.canvas.height => Some([0; 4]),
            Self::Asset(_) => None,
            Self::Fill(fill) if x < fill.covered.width && y < fill.covered.height => {
                Some(fill.rgba)
            }
            Self::Fill(fill) if x < fill.canvas.width && y < fill.canvas.height => {
                Some(fill.padding)
            }
            Self::Fill(_) => None,
        }
    }

    pub fn size(&self) -> SizeU32 {
        match self {
            Self::Fill(fill) => fill.display,
            Self::Asset(asset) => asset.display,
        }
    }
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

    /// The live decoded pixels for `key`, when any store still holds them.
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
    pub(crate) fn from_pixels(key: Rc<[u8]>, pixels: Rc<Texture>) -> Option<Self> {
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

#[cfg(test)]
mod size4_tests {
    use super::*;
    use crate::surface::scale::{self, ScaleProfile};

    /// A `SIZE4` whose region is the whole canvas at the canvas size copies the source pixels;
    /// the box filter only resamples other requests (§7.8b).
    #[test]
    fn size4_identity_copies_the_source_pixels() {
        let size = SizeU32 {
            width: 5,
            height: 4,
        };
        let pixels = Rc::new(Texture {
            width: size.width,
            height: size.height,
            rgba: (0..80).map(|i| (i * 7) as u8).collect(),
        });
        let surface = FrozenSurface::Asset(
            FrozenAsset::from_pixels(Rc::from(b"img/a.png".as_slice()), Rc::clone(&pixels))
                .unwrap(),
        );
        let full = [0, 0, 4, 3];
        let rect = full.map(i64::from);
        let identity = surface
            .clone()
            .size4(size, Some(full), ScaleProfile::default())
            .unwrap();
        assert_eq!(identity.to_texture().rgba, pixels.rgba);
        assert_eq!(
            identity.to_texture().rgba,
            scale::size4(&pixels, size, rect, ScaleProfile::default()).unwrap()
        );
        let half = SizeU32 {
            width: 2,
            height: 2,
        };
        let resampled = surface
            .size4(half, Some(full), ScaleProfile::default())
            .unwrap();
        assert_eq!(
            resampled.to_texture().rgba,
            scale::size4(&pixels, half, rect, ScaleProfile::default()).unwrap()
        );
        assert_ne!(resampled.to_texture().rgba, pixels.rgba);
    }
}
