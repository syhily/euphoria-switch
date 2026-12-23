mod apply;
mod kernels;
mod resize;

pub use apply::apply_cgact_filter_rgba;
pub use resize::resize_rgba;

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
            std::rc::Rc::new(crate::surface::Texture {
                width: out.width,
                height: out.height,
                rgba: out.rgba,
            }),
        ));
        (result, new_size, flag)
    }
}
