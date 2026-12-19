use std::rc::Rc;

use crate::SizeU32;
use crate::surface::FrozenAsset;
use crate::surface::Paint;
use crate::surface::PixelStorage;
use crate::surface::PixelTransform;
use crate::surface::Texture;
use crate::surface::frozen::FrozenSurface;
use crate::surface::rotation;
impl FrozenSurface {
    pub(crate) fn rotated(self, source: &Self, degrees: i64, reuse: bool) -> Self {
        if degrees % 360 < 0 && !reuse {
            return self.edit_pixels(|target| target.rgba.fill(0xcc));
        }
        self.edit_pixels(|target| {
            let source = source.to_texture();
            rotation::apply(&source, target, degrees);
        })
    }

    pub(crate) fn resized(&self, x: i64, y: i64, x2: i64, y2: i64) -> Option<Self> {
        let (w, h) = (i64::from(self.canvas().width), i64::from(self.canvas().height));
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
                    Self::Asset(asset) if asset.covered.width > 0 && y < asset.covered.height as usize => {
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
}
