use std::cell::{Cell, OnceCell};
use std::rc::Rc;

use super::{FrozenAsset, FrozenFill, FrozenSurface, PixelStorage, SizeU32, Texture};

const MAX_PENDING_DEPTH: u8 = 16;

pub(super) struct Deferred {
    depth: u8,
    operation: Cell<Option<Box<Composite>>>,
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

pub(crate) struct Composite {
    size: SizeU32,
    clear: [u8; 4],
    inputs: smallvec::SmallVec<[(FrozenSurface, i64, i64); 4]>,
}

impl Composite {
    pub(crate) fn new(size: SizeU32, clear: [u8; 4]) -> Self {
        Self {
            size,
            clear,
            inputs: Default::default(),
        }
    }

    pub(crate) fn push(&mut self, surface: FrozenSurface, extent: SizeU32, x: i64, y: i64) -> Option<()> {
        match surface {
            FrozenSurface::Fill(mut fill) if fill.covered == fill.canvas && fill.rgba[3] == 255 => {
                if x <= 0
                    && y <= 0
                    && x.saturating_add(extent.width.into()) >= self.size.width.into()
                    && y.saturating_add(extent.height.into()) >= self.size.height.into()
                {
                    self.inputs.clear();
                    self.clear = fill.rgba;
                    return Some(());
                }
                fill.display = extent;
                self.inputs.push((FrozenSurface::Fill(fill), x, y));
            }
            FrozenSurface::Asset(asset) if asset.is_full() && extent == asset.canvas() && extent == asset.display => {
                self.inputs.push((FrozenSurface::Asset(asset), x, y));
            }
            _ => return None,
        }
        Some(())
    }

    pub(crate) fn finish(self) -> Option<FrozenSurface> {
        let base = FrozenSurface::Fill(FrozenFill::new(self.size, self.clear)?);
        if self.inputs.is_empty() {
            return Some(base);
        }
        let size = self.size;
        let depth = self.inputs.iter().map(|(s, _, _)| s.pending_depth()).max().unwrap_or(0);
        let storage = if depth >= MAX_PENDING_DEPTH {
            PixelStorage::Ready(Rc::new(self.execute()))
        } else {
            PixelStorage::Composite(Rc::new(Deferred {
                depth: depth + 1,
                operation: Cell::new(Some(Box::new(self))),
                result: OnceCell::new(),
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
            rgba: self.clear.repeat(self.size.width as usize * self.size.height as usize),
        };
        for (surface, x, y) in self.inputs {
            let size = surface.size();
            let left = x.max(0);
            let top = y.max(0);
            let right = x.saturating_add(size.width.into()).min(dst.width.into());
            let bottom = y.saturating_add(size.height.into()).min(dst.height.into());
            if left >= right || top >= bottom {
                continue;
            }
            let count = (right - left) as usize * 4;
            for row in top..bottom {
                let offset = (row as usize * dst.width as usize + left as usize) * 4;
                let line = &mut dst.rgba[offset..offset + count];
                match &surface {
                    FrozenSurface::Fill(fill) => {
                        for px in line.chunks_exact_mut(4) {
                            px.copy_from_slice(&fill.rgba);
                        }
                    }
                    FrozenSurface::Asset(asset) => {
                        let start = ((row - y) as usize * size.width as usize + (left - x) as usize) * 4;
                        let src = &asset.pixels().rgba[start..start + count];
                        for (d, s) in line.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                            let result = blend_normal_integer((*d).try_into().unwrap(), s.try_into().unwrap(), s[3]);
                            d.copy_from_slice(&result);
                        }
                    }
                }
            }
        }
        dst
    }
}
