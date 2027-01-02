mod apply;
mod kernels;

pub use apply::apply_cgact_filter_rgba;

use crate::HoldKind;
use crate::SizeU32;
use crate::surface::FrozenSurface;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CgactBlurKind {
    Box,
    HorizontalSliding,
    VerticalSliding,
    MultiScale,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CgactFilterOp {
    Saido(i64),
    Meido(i64),
    Sepia,
    Akarusa(i64),
    Mono(i64),
    Mosaic(i64),
    Horizontal,
    Vertical,
    Reverse,
    Raster {
        sin_amp: i64,
        cos_amp: i64,
        phase: i64,
    },
    RectPaint(i64),
    RectPaint2(i64),
    RectPaint3(i64),
    Trim(i64),
    Blur {
        kind: CgactBlurKind,
        set: i64,
        alpha_aware: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CgactFilterOutput {
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub flag7e: Option<bool>,
}

impl FrozenSurface {
    pub(crate) fn apply_cgact_filter(
        self,
        region: Option<(i64, i64, i64, i64)>,
        op: CgactFilterOp,
    ) -> (Self, SizeU32, Option<bool>) {
        let key = match &self {
            FrozenSurface::Asset(asset) => asset.key.clone(),
            FrozenSurface::Fill(_) => Default::default(),
        };
        let source_file = self.source_file().cloned();
        let tex = self.as_texture_cow();
        let out = apply_cgact_filter_rgba(&tex.rgba, i64::from(tex.width), i64::from(tex.height), region, op);
        let new_size = SizeU32 {
            width: out.width,
            height: out.height,
        };
        let flag = out.flag7e;
        let result = FrozenSurface::Asset(crate::surface::FrozenAsset::from_full_pixels(
            key,
            source_file,
            crate::surface::Pixels::new_as(
                crate::surface::Texture {
                    width: out.width,
                    height: out.height,
                    rgba: out.rgba,
                },
                HoldKind::LiveSurface,
            ),
        ));
        (result, new_size, flag)
    }
}

pub fn resize_rgba(src: &[u8], w: i64, h: i64, dx: i64, dy: i64, dx2: i64, dy2: i64) -> Option<(Vec<u8>, u32, u32)> {
    let (nw, nh) = (w + dx + dx2, h + dy + dy2);
    if w <= 0 || h <= 0 || nw < 1 || nh < 1 || nw > 0x2000 || nh > 0x2000 {
        return None;
    }
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for chunk in out.chunks_exact_mut(4) {
        chunk.copy_from_slice(&[128, 128, 128, 0]);
    }
    let sx0 = (-dx).max(0);
    let sy0 = (-dy).max(0);
    let ddx0 = dx.max(0);
    let ddy0 = dy.max(0);
    let copy_w = (w - sx0).min(nw - ddx0);
    let copy_h = (h - sy0).min(nh - ddy0);
    if copy_w > 0 && copy_h > 0 {
        for row in 0..copy_h {
            let si = (((sy0 + row) * w + sx0) as usize) * 4;
            let di = (((ddy0 + row) * nw + ddx0) as usize) * 4;
            let count = (copy_w as usize) * 4;
            out[di..di + count].copy_from_slice(&src[si..si + count]);
        }
    }
    Some((out, nw as u32, nh as u32))
}
