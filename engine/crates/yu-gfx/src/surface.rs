use std::cell::RefCell;
use std::rc::{Rc, Weak};

use rustc_hash::FxHashMap;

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

#[derive(Clone)]
pub struct FrozenAsset {
    pub key: Rc<[u8]>,
    pub pixels: Rc<Texture>,
    origin: (u32, u32),
    covered: SizeU32,
    display: SizeU32,
}

impl FrozenAsset {
    pub fn region(&self) -> ((u32, u32), SizeU32) {
        (self.origin, self.covered)
    }

    pub fn is_full(&self) -> bool {
        self.covered.width == self.pixels.width && self.covered.height == self.pixels.height
    }
}

impl std::fmt::Debug for FrozenAsset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FrozenAsset")
            .field("width", &self.pixels.width)
            .field("height", &self.pixels.height)
            .finish_non_exhaustive()
    }
}

impl PartialEq for FrozenAsset {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.pixels, &other.pixels)
            && self.key == other.key
            && self.origin == other.origin
            && self.covered == other.covered
            && self.display == other.display
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum FrozenSurface {
    Fill(FrozenFill),
    Asset(FrozenAsset),
}

pub(crate) fn clip_axis(start: i64, end: i64, limit: u32) -> (u32, u32) {
    let left = start.clamp(0, i64::from(limit));
    let right = end.saturating_add(1).clamp(0, i64::from(limit));
    (left as u32, (right - left).max(0) as u32)
}

impl FrozenSurface {
    pub(crate) fn repaint(&self, rgba: [u8; 4]) -> Option<Self> {
        let (canvas, source_file) = match self {
            Self::Fill(fill) => (fill.canvas, fill.source_file.clone()),
            Self::Asset(asset) => (
                SizeU32 {
                    width: asset.pixels.width,
                    height: asset.pixels.height,
                },
                Some(Rc::clone(&asset.key)),
            ),
        };
        let mut fill = FrozenFill::new(canvas, rgba)?;
        fill.display = self.size();
        fill.source_file = source_file;
        Some(Self::Fill(fill))
    }

    pub(crate) fn copy_region(self, region: crate::CopyRegion, display: SizeU32) -> Self {
        match self {
            Self::Fill(fill) => Self::Fill(fill.crop(region, display)),
            Self::Asset(mut asset) => {
                let (x, y, x2, y2) = region.resolve(asset.pixels.width, asset.pixels.height);
                let (dx, width) = clip_axis(x, x2, asset.covered.width);
                let (dy, height) = clip_axis(y, y2, asset.covered.height);
                asset.origin.0 += dx;
                asset.origin.1 += dy;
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
                asset.pixels.pixel(asset.origin.0 + x, asset.origin.1 + y)
            }
            Self::Asset(asset) if x < asset.pixels.width && y < asset.pixels.height => Some([0; 4]),
            Self::Asset(_) => None,
            Self::Fill(fill) if x < fill.covered.width && y < fill.covered.height => Some(fill.rgba),
            Self::Fill(fill) if x < fill.canvas.width && y < fill.canvas.height => Some([0; 4]),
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
pub struct ResidentAssets(Rc<RefCell<FxHashMap<Rc<[u8]>, Weak<Texture>>>>);

impl ResidentAssets {
    pub fn publish(&self, key: Rc<[u8]>, pixels: &Rc<Texture>) {
        self.0.borrow_mut().insert(key, Rc::downgrade(pixels));
    }

    pub fn forget(&self, key: &[u8]) {
        self.0.borrow_mut().remove(key);
    }

    pub(crate) fn freeze(&self, key: &[u8]) -> Option<FrozenAsset> {
        let entries = self.0.borrow();
        let (key, weak) = entries.get_key_value(key)?;
        let pixels = weak.upgrade()?;
        let len = u64::from(pixels.width) * u64::from(pixels.height);
        if len == 0 || len.checked_mul(4)? != pixels.rgba.len() as u64 {
            return None;
        }
        let size = SizeU32 {
            width: pixels.width,
            height: pixels.height,
        };
        Some(FrozenAsset {
            key: Rc::clone(key),
            origin: (0, 0),
            covered: size,
            display: size,
            pixels,
        })
    }
}
