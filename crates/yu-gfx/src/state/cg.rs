mod apply;
mod assets;
mod fast;
mod frozen;
mod group;
mod image;
mod layers;
mod record;

use crate::layer::CopyId;
use crate::layer::EngineValue;
use crate::layer::LayerId;
use crate::layer::LayerStatus;
use crate::layer::SizeU32;
use crate::layer::TextureRef;
use crate::op::CopyRegion;
use crate::op::ImageAction;
use crate::state::Node;
use crate::state::PixelPaint;
use crate::state::query::active_params;

pub fn buffer_sha256_hex(bytes: &[u8]) -> String {
    use sha2::Digest;
    use sha2::Sha256;
    format!("{:x}", Sha256::digest(bytes))
}

pub fn snapshot_region_display(size: SizeU32, region: CopyRegion) -> Option<(SizeU32, Option<(i64, i64)>)> {
    if matches!(region, CopyRegion::Full) {
        return Some((size, None));
    }
    if size.width == 0 || size.height == 0 {
        return Some((SizeU32 { width: 0, height: 0 }, None));
    }
    let max_x = i64::from(size.width - 1);
    let max_y = i64::from(size.height - 1);
    let (x0, y0, x1, y1) = region.resolve(size.width, size.height);
    let x0 = x0.clamp(0, max_x);
    let y0 = y0.clamp(0, max_y);
    let x1 = x1.clamp(x0, max_x);
    let y1 = y1.clamp(y0, max_y);
    let width = u32::try_from(x1 - x0 + 1).ok()?;
    let height = u32::try_from(y1 - y0 + 1).ok()?;
    (width > 0 && height > 0).then_some((SizeU32 { width, height }, Some((x0, y0))))
}

#[derive(Clone, PartialEq)]
pub struct ImageResult {
    pub(super) edit: ScaleEdit,
    pub(super) source: TextureRef,
    pub(super) result: CopyId,
}

#[derive(Clone, Copy, PartialEq)]
pub enum ScaleEdit {
    Scale {
        size: SizeU32,
        linear: bool,
        region: Option<[i32; 4]>,
    },
    Hundredths {
        size: SizeU32,
        region: [i64; 4],
    },
    Size4 {
        size: SizeU32,
        region: Option<[i32; 4]>,
        supersample: bool,
    },
}

pub enum SurfaceEdit<'a> {
    PageClear,
    Meido(i64),
    Draw(&'a PixelPaint<'a>),
    Mask(&'a crate::FrozenSurface),
    Merge(&'a crate::FrozenSurface, crate::surface::merge::Blend),
    Scale(&'a LayerId, SizeU32, bool, Option<[i32; 4]>),

    ScaleHundredths(&'a LayerId, SizeU32, [i64; 4]),
    Size4(&'a LayerId, SizeU32, Option<[i32; 4]>, bool),
    Rotation(&'a LayerId, i64, bool),
    Resize(&'a LayerId, i64, i64, i64, i64),
    Transform(crate::surface::PixelTransform),
    Repaint(crate::surface::Paint, Option<(i64, i64, i64, i64)>),
}

#[allow(clippy::too_many_arguments)]
pub fn rect_paint_precheck(
    node: Option<&Node>,
    set: &Option<EngineValue>,
    set2: &Option<EngineValue>,
    set_str: &Option<Vec<u8>>,
    sx: Option<f64>,
    sy: Option<f64>,
) -> Result<(), &'static str> {
    if set.as_ref().and_then(EngineValue::as_int).is_none() {
        return Err("gfx.imageop.set.missing");
    }
    if set2.is_some() {
        return Err("gfx.imageop.set2.unsupported");
    }
    if set_str.is_some() {
        return Err("gfx.imageop.setstr.unsupported");
    }
    if sx.is_some() || sy.is_some() {
        return Err("gfx.imageop.sx.unsupported");
    }

    let node = node.ok_or("gfx.imageop.target.unsupported")?;
    match &node.layer.texture {
        TextureRef::Asset(_) | TextureRef::SolidBlack1x1 | TextureRef::Snapshot(_) | TextureRef::Movie { .. } => {}
        TextureRef::Offscreen(_) => return Err("gfx.imageop.target.group"),
        TextureRef::None => return Err("gfx.imageop.texture.none"),
    }

    if node.layer.texture_status != LayerStatus::Executable {
        return Err("gfx.imageop.target.unsupported");
    }
    Ok(())
}

pub(super) static IMAGE_ACTIONS: &[(&str, ImageAction)] = &[
    ("RECTPAINT", ImageAction::RectPaint),
    ("RECTPAINT2", ImageAction::RectPaint2),
    ("RECTPAINT3", ImageAction::RectPaint3),
    ("TEXT", ImageAction::Text),
    ("SIZE", ImageAction::SizeNearest),
    ("SIZE2", ImageAction::SizeBilinear),
    ("SIZE3", ImageAction::Other("size3")),
    ("SIZE4", ImageAction::Other("size4")),
    ("SIZE4SS", ImageAction::Other("size4ss")),
    ("SIZE5", ImageAction::Other("size5")),
    ("ROTATION", ImageAction::Rotation),
    ("ROTATION2", ImageAction::Other("rotation2")),
    ("RESIZE", ImageAction::Resize),
    ("TRIM", ImageAction::Trim),
    ("MERGE", ImageAction::Merge),
    ("MERGE2", ImageAction::Merge2),
    ("TRANSITION", ImageAction::Other("transition")),
    ("TRANSITION2", ImageAction::Other("transition2")),
    ("XOR", ImageAction::Other("xor")),
    ("AND", ImageAction::Other("and")),
    ("SAIDO", ImageAction::Other("saido")),
    ("MEIDO", ImageAction::Other("meido")),
    ("SEPIA", ImageAction::Other("sepia")),
    ("AKARUSA", ImageAction::Other("akarusa")),
    ("MONO", ImageAction::Other("mono")),
    ("VERTICAL", ImageAction::Vertical),
    ("HORIZONTAL", ImageAction::Horizontal),
    ("MOSAIC", ImageAction::Other("mosaic")),
    ("BLUR", ImageAction::Other("blur")),
    ("BLUR2", ImageAction::Other("blur2")),
    ("BLUR3", ImageAction::Other("blur3")),
    ("BLUR4", ImageAction::Other("blur4")),
    ("BLUR5", ImageAction::Other("blur5")),
    ("BLUR6", ImageAction::Other("blur6")),
    ("DIFFUSION", ImageAction::Other("diffusion")),
    ("REVERSE", ImageAction::Reverse),
    ("WHIRLPOOL", ImageAction::Other("whirlpool")),
    ("RASTER", ImageAction::Other("raster")),
    ("RASTER2", ImageAction::Other("raster2")),
    ("RASTER3", ImageAction::Other("raster3")),
];

pub fn region_covers_whole(
    size: Option<SizeU32>,
    x: Option<f64>,
    y: Option<f64>,
    x2: Option<f64>,
    y2: Option<f64>,
) -> bool {
    match size {
        None => [x, y, x2, y2].iter().all(Option::is_none),
        Some(size) => {
            let last = |v: u32| f64::from(v.saturating_sub(1));
            x.map_or(true, |v| v.round() <= 0.0)
                && y.map_or(true, |v| v.round() <= 0.0)
                && x2.map_or(true, |v| v.round() >= last(size.width))
                && y2.map_or(true, |v| v.round() >= last(size.height))
        }
    }
}

pub fn paint_flag(action: &ImageAction, set: Option<&EngineValue>, whole_layer: bool) -> Option<bool> {
    let alpha = set.and_then(EngineValue::as_int);
    match action {
        ImageAction::RectPaint3 => Some(alpha.map_or(true, |value| ((value as u32 >> 24) & 0xff) != 0xff)),
        ImageAction::RectPaint2 if alpha == Some(255) => Some(!whole_layer),
        ImageAction::RectPaint2 => Some(true),

        ImageAction::Other("transition" | "transition2") => Some(true),
        _ if action.is_resize() => Some(true),
        _ => None,
    }
}

pub(super) static CGACT_PRIORITY: &[&str] = &[
    "SIZE",
    "SIZE2",
    "SIZE3",
    "SIZE4",
    "SIZE5",
    "ROTATION",
    "ROTATION2",
    "SAIDO",
    "MEIDO",
    "SEPIA",
    "AKARUSA",
    "MONO",
    "VERTICAL",
    "HORIZONTAL",
    "MOSAIC",
    "BLUR",
    "BLUR2",
    "BLUR3",
    "BLUR4",
    "BLUR5",
    "BLUR6",
    "DIFFUSION",
    "RASTER",
    "RASTER2",
    "RASTER3",
    "WHIRLPOOL",
    "REVERSE",
    "RECTPAINT",
    "RECTPAINT2",
    "RECTPAINT3",
    "TEXT",
    "MERGE",
    "MERGE2",
    "TRANSITION",
    "TRANSITION2",
    "XOR",
    "AND",
    "TRIM",
    "RESIZE",
    "COPY",
    "COPY2",
    "SWAP",
    "SWAP2",
    "TEXCOPY",
    "TEXSSCOPY",
];

pub(super) fn selected_cgact_action(params: &[(std::rc::Rc<str>, EngineValue, bool)]) -> Option<&'static str> {
    let active = active_params(params);
    CGACT_PRIORITY.iter().find(|name| active.contains(**name)).copied()
}

pub(super) fn image_action(name: &str) -> Option<ImageAction> {
    IMAGE_ACTIONS
        .iter()
        .find(|(candidate, _)| *candidate == name)
        .map(|(_, action)| action.clone())
}

pub fn affine_slot<'a>(a: &'a mut crate::layer::Affine, name: &str) -> Option<&'a mut f64> {
    Some(match name {
        "FBX" => &mut a.bx,
        "FBY" => &mut a.by,
        "FCX" => &mut a.cx,
        "FCY" => &mut a.cy,
        "FEX" => &mut a.ex,
        "FEY" => &mut a.ey,
        "FEZ" => &mut a.ez,
        "FRX" => &mut a.rx,
        "FRY" => &mut a.ry,
        "FRZ" => &mut a.rz,
        _ => return None,
    })
}
