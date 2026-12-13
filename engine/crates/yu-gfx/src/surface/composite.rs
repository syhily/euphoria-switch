use std::cell::{OnceCell, RefCell};
use std::rc::{Rc, Weak};

use super::{FrozenAsset, FrozenFill, FrozenSurface, PixelStorage, SizeU32, Texture};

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

#[derive(PartialEq)]
struct Input {
    surface: FrozenSurface,
    alpha: u8,
    src: (u32, u32),
    dst: (u32, u32),
    size: SizeU32,
}

#[derive(PartialEq)]
pub(crate) struct Composite {
    size: SizeU32,
    clear: [u8; 4],
    inputs: smallvec::SmallVec<[Input; 4]>,
}

impl Composite {
    pub(crate) fn new(size: SizeU32, clear: [u8; 4]) -> Self {
        Self {
            size,
            clear,
            inputs: Default::default(),
        }
    }

    pub(crate) fn push(
        &mut self,
        surface: FrozenSurface,
        extent: SizeU32,
        x: i64,
        y: i64,
        opacity: i16,
    ) -> Option<()> {
        let alpha = layer_alpha(opacity);
        let ((sx, sy), covered) = match &surface {
            FrozenSurface::Fill(fill) if mul255(fill.rgba[3], alpha) == 0 => return Some(()),
            FrozenSurface::Fill(fill) if fill.covered == fill.canvas => ((0, 0), extent),
            FrozenSurface::Fill(fill) if extent == fill.canvas => ((0, 0), fill.covered),
            FrozenSurface::Asset(asset) if extent == asset.canvas() => asset.region(),
            _ => return None,
        };
        let left = x.max(0);
        let top = y.max(0);
        let right = x
            .saturating_add(covered.width.into())
            .min(self.size.width.into());
        let bottom = y
            .saturating_add(covered.height.into())
            .min(self.size.height.into());
        if left >= right || top >= bottom {
            return Some(());
        }
        let size = SizeU32 {
            width: (right - left) as u32,
            height: (bottom - top) as u32,
        };
        if size == self.size {
            if let FrozenSurface::Fill(fill) = &surface {
                let coverage = mul255(fill.rgba[3], alpha);
                if coverage == 255 || self.inputs.is_empty() {
                    self.inputs.clear();
                    self.clear = blend_normal_integer(self.clear, fill.rgba, coverage);
                    return Some(());
                }
            }
        }
        self.inputs.push(Input {
            surface,
            alpha,
            src: (sx + (left - x) as u32, sy + (top - y) as u32),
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
            .map(|input| input.surface.pending_depth())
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
            alpha,
        } in self.inputs
        {
            let count = size.width as usize * 4;
            for row in 0..size.height {
                let offset = ((y + row) as usize * dst.width as usize + x as usize) * 4;
                let line = &mut dst.rgba[offset..offset + count];
                match &surface {
                    FrozenSurface::Fill(fill) => {
                        let coverage = mul255(fill.rgba[3], alpha);
                        for px in line.chunks_exact_mut(4) {
                            let result = blend_normal_integer(
                                (*px).try_into().unwrap(),
                                fill.rgba,
                                coverage,
                            );
                            px.copy_from_slice(&result);
                        }
                    }
                    FrozenSurface::Asset(asset) => {
                        let pixels = asset.pixels();
                        let start = ((sy + row) as usize * pixels.width as usize + sx as usize) * 4;
                        let src = &pixels.rgba[start..start + count];
                        for (d, s) in line.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                            let result = blend_normal_integer(
                                (*d).try_into().unwrap(),
                                s.try_into().unwrap(),
                                mul255(s[3], alpha),
                            );
                            d.copy_from_slice(&result);
                        }
                    }
                }
            }
        }
        dst
    }
}
