mod edit;
mod scale;

use std::rc::Rc;

use yu_diag::Diag;

use crate::FrozenFill;
use crate::HoldKind;
use crate::SizeU32;
use crate::surface::FrozenAsset;
use crate::surface::Paint;
use crate::surface::PixelStorage;
use crate::surface::Pixels;
use crate::surface::Texture;
use crate::surface::clip_axis;
use crate::surface::composite::Deferred;
use crate::surface::composite::pixel_leaf_is_hot;

const PIXEL_BLOCK: u32 = 32;

const PIXEL_BLOCK_FULL: u32 = 32 * 1024;

#[derive(Debug, PartialEq)]
pub enum FrozenSurface {
    Fill(FrozenFill),
    Asset(FrozenAsset),
}

impl Clone for FrozenSurface {
    #[track_caller]
    fn clone(&self) -> Self {
        match self {
            Self::Fill(fill) => Self::Fill(fill.clone()),
            Self::Asset(asset) => Self::Asset(asset.clone()),
        }
    }
}

impl FrozenSurface {
    pub fn shared(&self, kind: HoldKind) -> Self {
        match self {
            Self::Fill(fill) => Self::Fill(fill.clone()),
            Self::Asset(asset) => Self::Asset(asset.shared(kind)),
        }
    }
}

impl FrozenSurface {
    pub fn pending_depth(&self) -> u8 {
        match self {
            Self::Asset(FrozenAsset {
                storage: PixelStorage::Composite(op),
                decoded: false,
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

    pub fn storage_identity(&self) -> usize {
        match self {
            Self::Asset(asset) => asset.storage_identity(),
            Self::Fill(fill) => std::ptr::from_ref(fill) as usize,
        }
    }

    pub fn canvas(&self) -> SizeU32 {
        match self {
            Self::Fill(fill) => fill.canvas,
            Self::Asset(asset) => asset.canvas,
        }
    }

    pub(crate) fn as_texture_cow(&self) -> std::borrow::Cow<'_, Texture> {
        match self {
            Self::Asset(asset) if asset.is_full() => std::borrow::Cow::Borrowed(asset.pixels()),
            _ => std::borrow::Cow::Owned(self.to_texture()),
        }
    }

    pub fn to_texture(&self) -> Texture {
        match self {
            Self::Asset(asset) => Self::expand(asset, asset.pixels()),
            Self::Fill(fill) => Self::fill_texture(fill),
        }
    }

    #[track_caller]
    pub fn read_pixels(&self, kind: HoldKind) -> Result<Pixels, Diag> {
        match self {
            Self::Asset(asset) if asset.is_full() => asset.read_pixels(kind),
            Self::Asset(asset) => asset
                .read_pixels(kind)
                .map(|pixels| Pixels::new_as(Self::expand(asset, pixels.get()), kind)),
            Self::Fill(fill) => Ok(Pixels::new_as(Self::fill_texture(fill), kind)),
        }
    }

    fn fill_texture(fill: &FrozenFill) -> Texture {
        let SizeU32 { width, height } = fill.canvas;
        let stride = width as usize * 4;
        let mut rgba = vec![0; stride * height as usize];
        if fill.padding != [0; 4] {
            for pixel in rgba.as_chunks_mut::<4>().0 {
                pixel.copy_from_slice(&fill.padding);
            }
        }
        let row = fill.rgba.repeat(fill.covered.width as usize);
        for dst in rgba.chunks_exact_mut(stride).take(fill.covered.height as usize) {
            dst[..row.len()].copy_from_slice(&row);
        }
        Texture { width, height, rgba }
    }

    fn expand(asset: &FrozenAsset, pixels: &Texture) -> Texture {
        let SizeU32 { width, height } = asset.canvas;
        let stride = width as usize * 4;
        let mut rgba = vec![0; stride * height as usize];
        let (x, y) = asset.origin;
        let len = asset.covered.width as usize * 4;
        for row in 0..asset.covered.height as usize {
            let start = ((y as usize + row) * pixels.width as usize + x as usize) * 4;
            rgba[row * stride..row * stride + len].copy_from_slice(&pixels.rgba[start..start + len]);
        }
        Texture { width, height, rgba }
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
                (Self::Fill(fill), Paint::Alpha(_)) if fill.covered == canvas => Some(paint.color(fill.rgba)),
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
        if let Self::Asset(asset) = &self
            && asset.is_full()
            && let Some(storage) = asset.storage.with_paints(&[(paint, region)])
        {
            return Self::Asset(FrozenAsset {
                source_file: asset.source_file.clone(),
                key: asset.key.clone(),
                storage,
                decoded: false,
                read_at: std::cell::Cell::new(0),
                canvas,
                origin: asset.origin,
                covered: asset.covered,
                display,
            });
        }
        self.edit_pixels(|texture| paint.apply(texture, region))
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
                read_at: std::cell::Cell::new(0),
                canvas,
                storage: PixelStorage::Ready(Pixels::new_as(other.to_texture(), HoldKind::Snapshot)),
                decoded: false,
                origin: (0, 0),
                covered: canvas,
                display,
            },
        };
        edit(asset.storage.make_mut());
        asset.decoded = false;
        Self::Asset(asset)
    }

    pub fn copy_region(self, region: crate::CopyRegion, display: SizeU32) -> Self {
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
                let pixels = asset
                    .read_pixels(HoldKind::Readback)
                    .inspect_err(|diag| crate::surface::composite::note_readback_failure(diag.clone()))
                    .ok()?;
                pixels.get().pixel(asset.origin.0 + x, asset.origin.1 + y)
            }
            Self::Asset(asset) if x < asset.canvas.width && y < asset.canvas.height => Some([0; 4]),
            Self::Asset(_) => None,
            Self::Fill(fill) if x < fill.covered.width && y < fill.covered.height => Some(fill.rgba),
            Self::Fill(fill) if x < fill.canvas.width && y < fill.canvas.height => Some(fill.padding),
            Self::Fill(_) => None,
        }
    }

    pub fn read_pixel(&self, x: i64, y: i64) -> Option<Result<[u8; 4], Diag>> {
        let Self::Asset(asset) = self else {
            return None;
        };
        let (x, y) = (u32::try_from(x).ok()?, u32::try_from(y).ok()?);
        if x >= asset.covered.width || y >= asset.covered.height {
            return None;
        }
        let (sx, sy) = (asset.origin.0 + x, asset.origin.1 + y);
        let SizeU32 { width, height } = match &asset.storage {
            PixelStorage::Composite(op) => op.size(),
            PixelStorage::Ready(_) => return None,
        };
        if u64::from(width) * u64::from(height) * 4 <= PIXEL_BLOCK_FULL.into() {
            return None;
        }
        let (block_x, block_y) = (sx / PIXEL_BLOCK * PIXEL_BLOCK, sy / PIXEL_BLOCK * PIXEL_BLOCK);
        let region = crate::surface::composite::PixelRegion {
            x: block_x,
            y: block_y,
            width: PIXEL_BLOCK.min(width - block_x),
            height: PIXEL_BLOCK.min(height - block_y),
        };
        asset
            .storage
            .read_region(region)
            .map(|result| result.map(|pixels| pixels.get().pixel(sx - block_x, sy - block_y).unwrap_or([0; 4])))
    }

    pub fn gpu_resident_bytes(&self) -> usize {
        match self {
            Self::Asset(asset) => asset.storage.gpu_resident_bytes(),
            Self::Fill(_) => 0,
        }
    }

    pub(crate) fn visit_gpu_leaves(&self, visit: &mut impl FnMut(usize, usize)) {
        if let Self::Asset(asset) = self {
            asset.storage.visit_gpu_leaves(visit);
        }
    }

    pub fn release_gpu(&self) {
        if let Self::Asset(asset) = self {
            asset.storage.release_gpu();
        }
    }

    pub fn cpu_pixels_bytes(&self) -> usize {
        let mut total = 0usize;
        self.visit_cpu_leaves(&mut |_, bytes, _, _| total = total.saturating_add(bytes));
        total
    }

    pub(crate) fn visit_cpu_leaves(&self, visit: &mut impl FnMut(usize, usize, u64, bool)) {
        if let Self::Asset(asset) = self {
            asset.visit_cpu_leaves(visit);
        }
    }

    pub fn note_read(&self) {
        if let Self::Asset(asset) = self {
            asset.note_read();
        }
    }

    pub(crate) fn evicted(
        &self,
        reload: &crate::state::AssetLoader,
        store_held: &std::collections::BTreeSet<usize>,
    ) -> Option<Self> {
        let Self::Asset(asset) = self else {
            return None;
        };
        let storage = match &asset.storage {
            PixelStorage::Ready(pixels)
                if asset.decoded
                    && !store_held.contains(&(pixels.as_ptr() as usize))
                    && !pixel_leaf_is_hot(asset.read_at.get()) =>
            {
                let loader = std::rc::Rc::clone(reload);
                let key = Rc::clone(&asset.key);
                let evicted_at = std::time::Instant::now();
                PixelStorage::Composite(Deferred::lazy(
                    asset.canvas,
                    Rc::new(move || {
                        crate::surface::composite::note_pixel_reload(evicted_at);
                        loader(&key, HoldKind::Snapshot).ok_or_else(|| {
                            Diag::recoverable("surface.pixels.released", yu_diag::Boundary::Platform)
                                .with_detail("the decoded pixels were evicted and the asset is gone")
                        })
                    }),
                    None,
                ))
            }
            PixelStorage::Composite(op) => PixelStorage::Composite(op.evicted(reload, store_held)?),
            PixelStorage::Ready(_) => return None,
        };
        Some(Self::Asset(crate::surface::FrozenAsset {
            storage,
            decoded: false,
            read_at: std::cell::Cell::new(0),
            key: Rc::clone(&asset.key),
            source_file: asset.source_file.clone(),
            canvas: asset.canvas,
            origin: asset.origin,
            covered: asset.covered,
            display: asset.display,
        }))
    }

    pub fn size(&self) -> SizeU32 {
        match self {
            Self::Fill(fill) => fill.display,
            Self::Asset(asset) => asset.display,
        }
    }

    pub(crate) fn with_display(mut self, display: SizeU32) -> Self {
        match &mut self {
            Self::Fill(fill) => fill.display = display,
            Self::Asset(asset) => asset.display = display,
        }
        self
    }
}
