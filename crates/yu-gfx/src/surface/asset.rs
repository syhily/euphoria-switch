use std::cell::RefCell;
use std::rc::Rc;
use std::rc::Weak;

use rustc_hash::FxHashMap;
use rustc_hash::FxHashSet;
use yu_diag::Diag;

use crate::SizeU32;
use crate::surface::PixelStorage;
use crate::surface::Texture;

type SharedPixels = Rc<RefCell<FxHashMap<Rc<[u8]>, Weak<Texture>>>>;

#[derive(Clone)]
pub struct FrozenAsset {
    pub key: Rc<[u8]>,
    pub(super) source_file: Option<Rc<[u8]>>,
    pub(super) storage: PixelStorage,
    pub(super) decoded: bool,

    pub(super) read_at: std::cell::Cell<u64>,
    pub(super) canvas: SizeU32,
    pub(super) origin: (u32, u32),
    pub(super) covered: SizeU32,
    pub(super) display: SizeU32,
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
                PixelStorage::Ready(pixels) => (pixels.width, pixels.height) == (self.canvas.width, self.canvas.height),
                PixelStorage::Composite(op) => op.size() == self.canvas,
            }
    }

    pub fn unmaterialized_composite_plan(&self) -> Option<crate::surface::composite::GpuCompositePlan> {
        match &self.storage {
            PixelStorage::Composite(op) if op.depth() > 0 => op.gpu_plan(),
            _ => None,
        }
    }

    pub fn pixels(&self) -> &Rc<Texture> {
        match &self.storage {
            PixelStorage::Ready(pixels) => {
                self.read_at.set(crate::surface::composite::pixel_clock());
                pixels
            }
            PixelStorage::Composite(op) => op.pixels(),
        }
    }

    pub fn read_pixels(&self) -> Result<Rc<Texture>, Diag> {
        match &self.storage {
            PixelStorage::Ready(pixels) => {
                self.read_at.set(crate::surface::composite::pixel_clock());
                Ok(Rc::clone(pixels))
            }
            PixelStorage::Composite(op) => op.read_pixels(),
        }
    }

    pub fn weak_storage_handle(&self) -> crate::surface::WeakStorageHandle {
        self.storage.weak_handle()
    }

    #[must_use]
    pub fn storage_identity(&self) -> usize {
        self.storage.storage_identity()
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

#[derive(Clone, Default)]
pub struct ResidentAssets {
    pub(super) pixels: SharedPixels,
    alpha_channels: Rc<RefCell<FxHashSet<Rc<[u8]>>>>,
    missing: Rc<RefCell<FxHashSet<Rc<[u8]>>>>,
}

fn alpha_key_stem(key: &[u8]) -> &[u8] {
    for ext in [
        b".png".as_slice(),
        b".bmp".as_slice(),
        b".jpg".as_slice(),
        b".jpeg".as_slice(),
        b".gif".as_slice(),
    ] {
        if key.len() > ext.len() && key[key.len() - ext.len()..].eq_ignore_ascii_case(ext) {
            return &key[..key.len() - ext.len()];
        }
    }
    key
}

impl ResidentAssets {
    pub fn publish(&self, key: Rc<[u8]>, pixels: &Rc<Texture>) {
        self.missing.borrow_mut().remove(&key);
        self.pixels.borrow_mut().insert(key, Rc::downgrade(pixels));
    }

    pub fn set_alpha_channel(&self, key: Rc<[u8]>, present: bool) {
        let stem = alpha_key_stem(&key);
        let key: Rc<[u8]> = if stem.len() == key.len() { key } else { Rc::from(stem) };
        if present {
            self.missing.borrow_mut().remove(&key);
            self.alpha_channels.borrow_mut().insert(key);
        } else {
            self.alpha_channels.borrow_mut().remove(&key);
        }
    }

    pub fn has_alpha_channel(&self, key: &[u8]) -> bool {
        self.alpha_channels.borrow().contains(alpha_key_stem(key))
    }

    pub fn release_pixels(&self, key: &[u8], pixels: &Rc<Texture>) {
        let mut entries = self.pixels.borrow_mut();
        if entries
            .get(key)
            .is_some_and(|current| std::ptr::eq(current.as_ptr(), Rc::as_ptr(pixels)))
        {
            entries.remove(key);
        }
    }

    pub fn forget(&self, key: &[u8]) {
        self.pixels.borrow_mut().remove(key);
        self.alpha_channels.borrow_mut().remove(alpha_key_stem(key));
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
        let mut asset = FrozenAsset::from_pixels(Rc::clone(key), weak.upgrade()?)?;
        asset.decoded = true;
        Some(asset)
    }
}

impl FrozenAsset {
    pub(crate) fn from_full_pixels(key: Rc<[u8]>, source_file: Option<Rc<[u8]>>, pixels: Rc<Texture>) -> Self {
        let size = SizeU32 {
            width: pixels.width,
            height: pixels.height,
        };
        Self {
            key,
            source_file,
            storage: PixelStorage::Ready(pixels),
            decoded: false,
            read_at: std::cell::Cell::new(0),
            canvas: size,
            origin: (0, 0),
            covered: size,
            display: size,
        }
    }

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
            decoded: false,
            read_at: std::cell::Cell::new(0),
        })
    }
}
