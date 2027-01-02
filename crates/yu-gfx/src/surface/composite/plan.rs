use crate::FilterMode;
use crate::SizeU32;
use crate::surface::FrozenSurface;
use crate::surface::Paint;
use crate::surface::PaintPatch;
use crate::surface::composite::Composite;
use crate::surface::composite::Input;

#[derive(Debug, PartialEq)]
pub struct GpuCompositeLayer {
    pub solid: Option<[u8; 4]>,
    pub fill_canvas: Option<GpuCanvasFill>,
    pub source: FrozenSurface,
    pub src_x: u32,
    pub src_y: u32,
    pub dst_x: u32,
    pub dst_y: u32,
    pub width: u32,
    pub height: u32,
    pub layer_a: i16,
    pub pixel_alpha: bool,
    pub mode_code: u8,
}

pub type GpuPaintPatch = (bool, [u8; 4], Option<(i64, i64, i64, i64)>);

#[derive(Debug, PartialEq)]
pub struct GpuCanvasFill {
    pub rgba: [u8; 4],
    pub padding: [u8; 4],
    pub covered: SizeU32,
}

#[derive(Debug, PartialEq)]
pub struct GpuCompositePlan {
    pub size: SizeU32,
    pub clear: [u8; 4],
    pub layers: Vec<GpuCompositeLayer>,
    pub paints: Vec<GpuPaintPatch>,
}

impl Composite {
    pub(super) fn gpu_plan(&self, patch_paints: &[PaintPatch]) -> Option<GpuCompositePlan> {
        let mut layers = Vec::with_capacity(self.inputs.len());
        for input in &self.inputs {
            layers.push(gpu_layer(input)?);
        }
        let mut paints = Vec::with_capacity(patch_paints.len());
        for &(paint, region) in patch_paints {
            paints.push(match paint {
                Paint::Alpha(a) => (true, [0, 0, 0, a], region),
                Paint::Color(rgba) => (false, rgba, region),
            });
        }
        Some(GpuCompositePlan {
            size: self.size,
            clear: self.clear,
            layers,
            paints,
        })
    }
}

fn gpu_layer(input: &Input) -> Option<GpuCompositeLayer> {
    if input.transition.is_some()
        || input.flip != (false, false)
        || input.extent != input.covered
        || input.filter == FilterMode::Anisotropic
        || input.raw_alpha <= 0
    {
        return None;
    }
    let local_x = u32::try_from(i64::from(input.dst.0) - input.origin.0).ok()?;
    let local_y = u32::try_from(i64::from(input.dst.1) - input.origin.1).ok()?;
    let (solid, fill_canvas, src) = match &input.surface {
        FrozenSurface::Asset(asset) => {
            let end_x = local_x.checked_add(input.size.width)?;
            let end_y = local_y.checked_add(input.size.height)?;
            if end_x > asset.covered.width || end_y > asset.covered.height {
                return None;
            }
            let src = (
                asset.origin.0.checked_add(local_x)?,
                asset.origin.1.checked_add(local_y)?,
            );
            (None, None, src)
        }
        FrozenSurface::Fill(fill) => {
            let uniform = fill.padding == [0; 4]
                && fill.covered.width == input.covered.width
                && fill.covered.height == input.covered.height;
            if uniform {
                (Some(fill.rgba), None, (0, 0))
            } else if local_x == 0 && local_y == 0 {
                (
                    None,
                    Some(GpuCanvasFill {
                        rgba: fill.rgba,
                        padding: fill.padding,
                        covered: fill.covered,
                    }),
                    (0, 0),
                )
            } else {
                return None;
            }
        }
    };
    Some(GpuCompositeLayer {
        solid,
        fill_canvas,
        source: input.surface.shared(crate::HoldKind::LiveSurface),
        src_x: src.0,
        src_y: src.1,
        dst_x: input.dst.0,
        dst_y: input.dst.1,
        width: input.size.width,
        height: input.size.height,
        layer_a: input.raw_alpha,
        pixel_alpha: input.pixel_alpha,
        mode_code: input.mode.code(),
    })
}
